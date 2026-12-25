//! Shared single-connection `zbus` session bus worker bridged to `calloop`.
//!
//! Hosts `org.freedesktop.Notifications` (T13) and `org.kde.StatusNotifierWatcher` /
//! `StatusNotifierItem` + `com.canonical.dbusmenu` (T15) on the same session D-Bus connection.

use std::collections::{HashMap, VecDeque};
use std::future::poll_fn;
use std::io::{self, Write as _};
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calloop::channel::{self, Channel, Sender};
use zbus::export::futures_core::Stream;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::message::Type as MessageType;
use zbus::names::BusName;
use zbus::proxy::CacheProperties;
use zbus::{
    Connection, MatchRule, MessageStream, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy, Variant,
};

use super::mpris::{
    DBUS_PROPERTIES_IFACE, MPRIS_BUS_PREFIX, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE,
    MPRIS_ROOT_IFACE, MprisCommand, MprisEvent, PlaybackStatus, PlayerCapabilities, PlayerSnapshot,
    parse_metadata_map, parse_player_properties_patch, properties_changed_needs_refresh,
    sanitize_media_text,
};
use super::notifications::{
    NOTIFICATIONS_BUS_NAME, NOTIFICATIONS_OBJECT_PATH, NotificationCommand, NotificationEvent,
    NotificationsServer,
};
use super::tray::{
    DBUSMENU_IFACE, SNI_ITEM_IFACE, SNI_WATCHER_BUS_NAME, SNI_WATCHER_IFACE, SNI_WATCHER_PATH,
    StatusNotifierWatcherServer, TRAY_MAX_ITEMS, TrayCommand, TrayEvent, TrayIconCache, TrayItem,
    TrayStatus, WatcherRegistry, canonical_item_key, fallback_badge, flatten_dbusmenu,
    hash_pixmaps, load_icon_by_name, parse_raw_menu_value, parse_sni_service, pixmaps_to_mask,
    sanitize_tray_text,
};

const DBUS_IFACE: &str = "org.freedesktop.DBus";

/// Bounded timeout for session D-Bus method calls so a hung SNI tray item or MPRIS
/// player can never freeze the `evoker-sessbus` worker.
const SESSION_DBUS_METHOD_TIMEOUT: Duration = Duration::from_millis(1800);

/// Broadcast queue capacity for `MessageStream` on the session D-Bus connection.
/// Well above zbus's default (64) to absorb bursts of signals while handling a command.
const SESSION_DBUS_MAX_QUEUED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(511);

/// Events delivered from the shared session D-Bus worker into the `calloop` event loop.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionBusEvent {
    Notification(NotificationEvent),
    Tray(TrayEvent),
    Mpris(MprisEvent),
}

/// Commands dispatched from `calloop` to the shared session D-Bus worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionBusCommand {
    Notification(NotificationCommand),
    Tray(TrayCommand),
    Mpris(MprisCommand),
}

/// Handle owning the dedicated session-bus worker thread; shuts down without blocking forever.
pub struct SessionBusHandle {
    queue: Arc<CommandQueue>,
    thread: Option<JoinHandle<()>>,
}

impl SessionBusHandle {
    /// Queues a command for execution on the session D-Bus worker thread.
    pub fn send(&self, cmd: SessionBusCommand) {
        self.queue.push(cmd);
    }

    /// Signals the worker thread to exit and joins it cleanly.
    pub fn shutdown(&mut self) {
        self.queue.shutdown();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SessionBusHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct QueueState {
    pending: VecDeque<SessionBusCommand>,
    waker: Option<Waker>,
}

struct CommandQueue {
    stopped: AtomicBool,
    state: Mutex<QueueState>,
    shutdown_waker: Mutex<Option<Waker>>,
}

impl CommandQueue {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            state: Mutex::new(QueueState {
                pending: VecDeque::new(),
                waker: None,
            }),
            shutdown_waker: Mutex::new(None),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn push(&self, cmd: SessionBusCommand) {
        if self.is_stopped() {
            return;
        }
        let waker = self.state.lock().ok().and_then(|mut state| {
            state.pending.push_back(cmd);
            state.waker.take()
        });
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        let waker = self
            .state
            .lock()
            .ok()
            .and_then(|mut state| state.waker.take());
        if let Some(waker) = waker {
            waker.wake();
        }
        let shutdown_waker = self
            .shutdown_waker
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(waker) = shutdown_waker {
            waker.wake();
        }
    }

    fn register_shutdown(&self, waker: &Waker) {
        if let Ok(mut slot) = self.shutdown_waker.lock() {
            match slot.as_mut() {
                Some(existing) => existing.clone_from(waker),
                None => *slot = Some(waker.clone()),
            }
        }
    }

    fn poll_pop(&self, waker: &Waker) -> Poll<Option<SessionBusCommand>> {
        if self.is_stopped() {
            return Poll::Ready(None);
        }
        let Ok(mut state) = self.state.lock() else {
            return Poll::Ready(None);
        };
        if let Some(cmd) = state.pending.pop_front() {
            return Poll::Ready(Some(cmd));
        }
        match state.waker.as_mut() {
            Some(existing) => existing.clone_from(waker),
            None => state.waker = Some(waker.clone()),
        }
        drop(state);
        if self.is_stopped() {
            Poll::Ready(None)
        } else {
            Poll::Pending
        }
    }
}

/// Spawns the lightweight single-connection `zbus` session bus thread.
#[must_use]
pub fn spawn() -> (Channel<SessionBusEvent>, SessionBusHandle) {
    let (tx, rx) = channel::channel();
    let queue = Arc::new(CommandQueue::new());
    let worker_queue = Arc::clone(&queue);

    let thread = match thread::Builder::new()
        .name("evoker-sessbus".to_owned())
        .spawn(move || {
            let shutdown_q = Arc::clone(&worker_queue);
            zbus::block_on(race_shutdown(shutdown_q, run_session_bus(tx, worker_queue)));
        }) {
        Ok(handle) => Some(handle),
        Err(err) => {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed to spawn session D-Bus thread ({err}); notifications and tray disabled",
                evoker_core::APP_ID
            );
            None
        }
    };

    (rx, SessionBusHandle { queue, thread })
}

enum SessionItem {
    Message(zbus::Result<zbus::Message>),
    Command(SessionBusCommand),
    Shutdown,
}

async fn next_event(stream: &mut MessageStream, queue: &CommandQueue) -> SessionItem {
    next_event_from_stream(stream, queue).await
}

async fn next_event_from_stream<S>(stream: &mut S, queue: &CommandQueue) -> SessionItem
where
    S: Stream<Item = zbus::Result<zbus::Message>> + Unpin,
{
    poll_fn(|cx| {
        match queue.poll_pop(cx.waker()) {
            Poll::Ready(Some(cmd)) => return Poll::Ready(SessionItem::Command(cmd)),
            Poll::Ready(None) => return Poll::Ready(SessionItem::Shutdown),
            Poll::Pending => {}
        }
        match Pin::new(&mut *stream).poll_next(cx) {
            Poll::Ready(Some(item)) => Poll::Ready(SessionItem::Message(item)),
            Poll::Ready(None) => Poll::Ready(SessionItem::Shutdown),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

async fn race_shutdown(queue: Arc<CommandQueue>, fut: impl std::future::Future<Output = ()>) {
    let mut fut = std::pin::pin!(fut);
    poll_fn(|cx| {
        if queue.is_stopped() {
            return Poll::Ready(());
        }
        queue.register_shutdown(cx.waker());
        if queue.is_stopped() {
            return Poll::Ready(());
        }
        match std::future::Future::poll(fut.as_mut(), cx) {
            Poll::Ready(()) => Poll::Ready(()),
            Poll::Pending => {
                queue.register_shutdown(cx.waker());
                if queue.is_stopped() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            }
        }
    })
    .await;
}

async fn run_session_bus(tx: Sender<SessionBusEvent>, queue: Arc<CommandQueue>) {
    if queue.is_stopped() {
        return;
    }

    let conn = match zbus::connection::Builder::session()
        .method_timeout(SESSION_DBUS_METHOD_TIMEOUT)
        .max_queued(SESSION_DBUS_MAX_QUEUED)
        .build()
        .await
    {
        Ok(conn) => conn,
        Err(err) => {
            warn_session_bus(&format!(
                "session D-Bus unavailable ({err}); notifications and tray disabled"
            ));
            return;
        }
    };

    if queue.is_stopped() {
        return;
    }

    let dbus_proxy = DBusProxy::new(&conn).await.ok();

    let notifications_active = register_notifications(&conn, tx.clone()).await;

    let registry = Arc::new(Mutex::new(WatcherRegistry::default()));
    let mut tray = TrayRuntime::new(tx.clone(), Arc::clone(&registry));
    let initial_items = init_tray(&conn, dbus_proxy.as_ref(), &queue, &mut tray).await;

    let mut mpris = MprisRuntime::new(tx);
    mpris.init(&conn, dbus_proxy.as_ref(), &queue).await;

    for (bus_name, object_path) in initial_items {
        if queue.is_stopped() {
            break;
        }
        tray.refresh_item(&conn, dbus_proxy.as_ref(), &bus_name, &object_path)
            .await;
    }

    // Create the single message stream right before entering the poll loop: an unpolled
    // `MessageStream` buffers every D-Bus reply/signal up to `max_queued` and stalls
    // zbus's socket reader (self-deadlocking startup method calls once full).
    let mut stream = MessageStream::from(&conn);
    let mut buffered: VecDeque<zbus::Message> = VecDeque::new();

    loop {
        if let Some(msg) = buffered.pop_front() {
            await_draining(
                handle_session_signal(&conn, dbus_proxy.as_ref(), &mut tray, &mut mpris, &msg),
                &mut stream,
                &mut buffered,
            )
            .await;
            continue;
        }
        match next_event(&mut stream, &queue).await {
            SessionItem::Shutdown => break,
            SessionItem::Command(SessionBusCommand::Notification(notif_cmd)) => {
                if notifications_active {
                    await_draining(
                        dispatch_notification_command(&conn, notif_cmd),
                        &mut stream,
                        &mut buffered,
                    )
                    .await;
                }
            }
            SessionItem::Command(SessionBusCommand::Tray(tray_cmd)) => {
                if tray.is_active() {
                    await_draining(
                        tray.dispatch_command(&conn, dbus_proxy.as_ref(), tray_cmd),
                        &mut stream,
                        &mut buffered,
                    )
                    .await;
                }
            }
            SessionItem::Command(SessionBusCommand::Mpris(mpris_cmd)) => {
                await_draining(
                    mpris.dispatch_command(&conn, dbus_proxy.as_ref(), mpris_cmd),
                    &mut stream,
                    &mut buffered,
                )
                .await;
            }
            SessionItem::Message(item) => {
                let Ok(msg) = item else {
                    continue;
                };
                await_draining(
                    handle_session_signal(&conn, dbus_proxy.as_ref(), &mut tray, &mut mpris, &msg),
                    &mut stream,
                    &mut buffered,
                )
                .await;
            }
        }
    }

    if notifications_active {
        let _ = conn.release_name(NOTIFICATIONS_BUS_NAME).await;
    }
    match &tray.role {
        TrayRole::Watcher => {
            let _ = conn.release_name(SNI_WATCHER_BUS_NAME).await;
        }
        TrayRole::Host {
            host_name: Some(name),
        } => {
            let _ = conn.release_name(name.as_str()).await;
        }
        TrayRole::Host { host_name: None } | TrayRole::Disabled => {}
    }
}

async fn register_notifications(conn: &Connection, tx: Sender<SessionBusEvent>) -> bool {
    let server = NotificationsServer::new(tx);
    if let Err(err) = conn
        .object_server()
        .at(NOTIFICATIONS_OBJECT_PATH, server)
        .await
    {
        warn_session_bus(&format!(
            "failed to register `{NOTIFICATIONS_OBJECT_PATH}` on session D-Bus ({err}); notifications disabled"
        ));
        return false;
    }

    match conn
        .request_name_with_flags(NOTIFICATIONS_BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
        .await
    {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => true,
        Ok(RequestNameReply::Exists | RequestNameReply::InQueue) => {
            let _ = conn
                .object_server()
                .remove::<NotificationsServer, _>(NOTIFICATIONS_OBJECT_PATH)
                .await;
            warn_session_bus(&format!(
                "`{NOTIFICATIONS_BUS_NAME}` is already owned by another daemon; notifications disabled"
            ));
            false
        }
        Err(err) => {
            let _ = conn
                .object_server()
                .remove::<NotificationsServer, _>(NOTIFICATIONS_OBJECT_PATH)
                .await;
            warn_session_bus(&format!(
                "failed to claim `{NOTIFICATIONS_BUS_NAME}` on session D-Bus ({err}); notifications disabled"
            ));
            false
        }
    }
}

const SESSION_BUFFERED_SIGNAL_CAP: usize = 256;

/// Polls `fut` to completion while continuously draining `stream` so D-Bus method replies
/// and incoming signals cannot fill `max_queued` and deadlock `zbus`'s socket reader.
async fn await_draining<F, T>(
    fut: F,
    stream: &mut MessageStream,
    buffered: &mut VecDeque<zbus::Message>,
) -> T
where
    F: std::future::Future<Output = T>,
{
    let mut fut = std::pin::pin!(fut);
    poll_fn(|cx| {
        loop {
            match Pin::new(&mut *stream).poll_next(cx) {
                Poll::Ready(Some(Ok(msg))) => {
                    if msg.header().message_type() == MessageType::Signal {
                        if buffered.len() >= SESSION_BUFFERED_SIGNAL_CAP {
                            buffered.pop_front();
                        }
                        buffered.push_back(msg);
                    }
                }
                Poll::Ready(Some(Err(_))) => {}
                Poll::Ready(None) | Poll::Pending => break,
            }
        }
        fut.as_mut().poll(cx)
    })
    .await
}

async fn dispatch_notification_command(conn: &Connection, cmd: NotificationCommand) {
    let Ok(iface_ref) = conn
        .object_server()
        .interface::<_, NotificationsServer>(NOTIFICATIONS_OBJECT_PATH)
        .await
    else {
        return;
    };
    let emitter = iface_ref.signal_emitter();
    match cmd {
        NotificationCommand::EmitClosed { id, reason } => {
            let _ = NotificationsServer::notification_closed(emitter, id, reason.as_u32()).await;
        }
        NotificationCommand::EmitActionInvoked { id, action_key } => {
            let _ = NotificationsServer::action_invoked(emitter, id, &action_key).await;
        }
    }
}

fn warn_session_bus(message: &str) {
    let _ = writeln!(io::stderr(), "{}: warning: {message}", evoker_core::APP_ID);
}

mod mpris_runtime;
mod tray_runtime;
use self::mpris_runtime::*;
use self::tray_runtime::*;

#[cfg(test)]
mod tests;
