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

#[derive(Debug, PartialEq, Eq)]
enum TrayRole {
    Watcher,
    Host { host_name: Option<String> },
    Disabled,
}

#[derive(Debug, Clone)]
struct TrackedItem {
    bus_name: String,
    unique_owner: Option<String>,
    object_path: String,
    menu_path: Option<String>,
}

struct TrayRuntime {
    role: TrayRole,
    registry: Arc<Mutex<WatcherRegistry>>,
    tracked: HashMap<String, TrackedItem>,
    icon_cache: TrayIconCache,
    tx: Sender<SessionBusEvent>,
}

impl TrayRuntime {
    fn new(tx: Sender<SessionBusEvent>, registry: Arc<Mutex<WatcherRegistry>>) -> Self {
        Self {
            role: TrayRole::Disabled,
            registry,
            tracked: HashMap::new(),
            icon_cache: TrayIconCache::default(),
            tx,
        }
    }

    fn is_active(&self) -> bool {
        self.role != TrayRole::Disabled
    }

    async fn refresh_item(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
        object_path: &str,
    ) {
        let key = canonical_item_key(bus_name, object_path);
        if !self.tracked.contains_key(&key) && self.tracked.len() >= TRAY_MAX_ITEMS {
            return;
        }
        let Some(item) = query_sni_item(conn, &mut self.icon_cache, bus_name, object_path).await
        else {
            return;
        };
        let unique_owner = resolve_unique_owner(dbus, bus_name).await;
        self.tracked.insert(
            key,
            TrackedItem {
                bus_name: bus_name.to_owned(),
                unique_owner,
                object_path: object_path.to_owned(),
                menu_path: item.menu_path.clone(),
            },
        );
        let _ = self
            .tx
            .send(SessionBusEvent::Tray(TrayEvent::Upsert(Box::new(item))));
    }

    async fn remove_item(&mut self, conn: &Connection, key: &str) {
        let removed_tracked = self.tracked.remove(key).is_some();
        if self.role == TrayRole::Watcher {
            if let Ok(mut reg) = self.registry.lock() {
                let _ = reg.remove_by_bus_name(key);
            }
            emit_watcher_unregistered(conn, key).await;
        }
        if removed_tracked {
            let _ = self.tx.send(SessionBusEvent::Tray(TrayEvent::Remove {
                key: key.to_owned(),
            }));
        }
    }

    async fn handle_owner_vanished(&mut self, conn: &Connection, name: &str) {
        let matching_keys: Vec<String> = self
            .tracked
            .iter()
            .filter(|(_, info)| info.bus_name == name || info.unique_owner.as_deref() == Some(name))
            .map(|(k, _)| k.clone())
            .collect();

        if self.role == TrayRole::Watcher {
            let reg_removed = self
                .registry
                .lock()
                .map(|mut reg| reg.remove_by_bus_name(name))
                .unwrap_or_default();
            for key in &reg_removed {
                emit_watcher_unregistered(conn, key).await;
            }
        }

        for key in matching_keys {
            self.tracked.remove(&key);
            if self.role == TrayRole::Watcher {
                emit_watcher_unregistered(conn, &key).await;
            }
            let _ = self
                .tx
                .send(SessionBusEvent::Tray(TrayEvent::Remove { key }));
        }
    }

    async fn handle_sni_signal(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        path: &str,
    ) {
        let targets: Vec<(String, String)> = self
            .tracked
            .values()
            .filter(|info| {
                info.object_path == path
                    && (info.bus_name == sender || info.unique_owner.as_deref() == Some(sender))
            })
            .map(|info| (info.bus_name.clone(), info.object_path.clone()))
            .collect();
        for (bus, obj) in targets {
            self.refresh_item(conn, dbus, &bus, &obj).await;
        }
    }

    async fn dispatch_command(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        cmd: TrayCommand,
    ) {
        match cmd {
            TrayCommand::ItemRegistered {
                bus_name,
                object_path,
            } => {
                self.refresh_item(conn, dbus, &bus_name, &object_path).await;
            }
            TrayCommand::Activate { item_key, x, y } => {
                let Some(info) = self.tracked.get(&item_key).cloned() else {
                    return;
                };
                if let Some(proxy) =
                    build_dynamic_proxy(conn, &info.bus_name, &info.object_path, SNI_ITEM_IFACE)
                        .await
                {
                    let _ = proxy.call_noreply("Activate", &(x, y)).await;
                }
            }
            TrayCommand::FetchMenu { item_key } => {
                let entries = match self.tracked.get(&item_key).cloned() {
                    Some(info) => match info.menu_path.as_deref() {
                        Some(menu_path) => fetch_dbusmenu(conn, &info.bus_name, menu_path).await,
                        None => Vec::new(),
                    },
                    None => Vec::new(),
                };
                let _ = self.tx.send(SessionBusEvent::Tray(TrayEvent::MenuLoaded {
                    item_key,
                    entries,
                }));
            }
            TrayCommand::MenuClick {
                item_key,
                menu_item_id,
            } => {
                let Some(info) = self.tracked.get(&item_key).cloned() else {
                    return;
                };
                let Some(menu_path) = info.menu_path.as_deref() else {
                    return;
                };
                if let Some(proxy) =
                    build_dynamic_proxy(conn, &info.bus_name, menu_path, DBUSMENU_IFACE).await
                {
                    let empty_data = Variant::from("");
                    let _ = proxy
                        .call_noreply("Event", &(menu_item_id, "clicked", empty_data, 0u32))
                        .await;
                }
            }
        }
    }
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

    loop {
        match next_event(&mut stream, &queue).await {
            SessionItem::Shutdown => break,
            SessionItem::Command(SessionBusCommand::Notification(notif_cmd)) => {
                if notifications_active {
                    dispatch_notification_command(&conn, notif_cmd).await;
                }
            }
            SessionItem::Command(SessionBusCommand::Tray(tray_cmd)) => {
                if tray.is_active() {
                    tray.dispatch_command(&conn, dbus_proxy.as_ref(), tray_cmd)
                        .await;
                }
            }
            SessionItem::Command(SessionBusCommand::Mpris(mpris_cmd)) => {
                mpris
                    .dispatch_command(&conn, dbus_proxy.as_ref(), mpris_cmd)
                    .await;
            }
            SessionItem::Message(item) => {
                let Ok(msg) = item else {
                    continue;
                };
                handle_session_signal(&conn, dbus_proxy.as_ref(), &mut tray, &mut mpris, &msg)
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

async fn init_tray(
    conn: &Connection,
    dbus: Option<&DBusProxy<'_>>,
    queue: &Arc<CommandQueue>,
    tray: &mut TrayRuntime,
) -> Vec<(String, String)> {
    let q_clone = Arc::clone(queue);
    let server = StatusNotifierWatcherServer::new(
        Arc::clone(&tray.registry),
        Arc::new(move |bus_name, object_path| {
            q_clone.push(SessionBusCommand::Tray(TrayCommand::ItemRegistered {
                bus_name,
                object_path,
            }));
        }),
    );

    let at_ok = conn.object_server().at(SNI_WATCHER_PATH, server).await;
    let claim_result = if at_ok.is_ok() {
        Some(
            conn.request_name_with_flags(SNI_WATCHER_BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
                .await,
        )
    } else {
        None
    };

    match claim_result {
        Some(Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)) => {
            tray.role = TrayRole::Watcher;
            if let Some(dbus_proxy) = dbus {
                install_common_tray_rules(dbus_proxy).await;
            }
            return Vec::new();
        }
        _ => {
            if at_ok.is_ok() {
                let _ = conn
                    .object_server()
                    .remove::<StatusNotifierWatcherServer, _>(SNI_WATCHER_PATH)
                    .await;
            }
        }
    }

    // Another StatusNotifierWatcher already exists (or claiming failed): register as a Host.
    let Some(watcher_proxy) = build_dynamic_proxy(
        conn,
        SNI_WATCHER_BUS_NAME,
        SNI_WATCHER_PATH,
        SNI_WATCHER_IFACE,
    )
    .await
    else {
        warn_session_bus(
            "failed to connect to existing StatusNotifierWatcher; system tray disabled",
        );
        return Vec::new();
    };

    let host_bus_name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    let claimed_host = conn
        .request_name_with_flags(host_bus_name.as_str(), RequestNameFlags::DO_NOT_QUEUE)
        .await
        .is_ok_and(|r| {
            matches!(
                r,
                RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner
            )
        });
    let reg_name = if claimed_host {
        host_bus_name.as_str()
    } else {
        conn.unique_name()
            .map_or(host_bus_name.as_str(), |u| u.as_str())
    };

    if let Err(err) = watcher_proxy
        .call_noreply("RegisterStatusNotifierHost", &(reg_name,))
        .await
    {
        if claimed_host {
            let _ = conn.release_name(host_bus_name.as_str()).await;
        }
        warn_session_bus(&format!(
            "failed to register as StatusNotifierHost ({err}); system tray disabled"
        ));
        return Vec::new();
    }

    tray.role = TrayRole::Host {
        host_name: claimed_host.then_some(host_bus_name),
    };

    if let Some(dbus_proxy) = dbus {
        install_common_tray_rules(dbus_proxy).await;
        add_signal_rule(
            dbus_proxy,
            SNI_WATCHER_IFACE,
            "StatusNotifierItemRegistered",
        )
        .await;
        add_signal_rule(
            dbus_proxy,
            SNI_WATCHER_IFACE,
            "StatusNotifierItemUnregistered",
        )
        .await;
    }

    let existing: Vec<String> = watcher_proxy
        .get_property("RegisteredStatusNotifierItems")
        .await
        .unwrap_or_default();
    existing
        .into_iter()
        .filter_map(|svc| parse_sni_service(&svc, None))
        .collect()
}

async fn install_common_tray_rules(dbus: &DBusProxy<'_>) {
    add_signal_rule(dbus, DBUS_IFACE, "NameOwnerChanged").await;
    for member in ["NewIcon", "NewStatus", "NewTitle", "NewAttentionIcon"] {
        add_signal_rule(dbus, SNI_ITEM_IFACE, member).await;
    }
}

async fn add_signal_rule(dbus: &DBusProxy<'_>, iface: &str, member: &str) {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .build()
    else {
        return;
    };
    let _ = dbus.add_match_rule(rule).await;
}

async fn handle_session_signal(
    conn: &Connection,
    dbus: Option<&DBusProxy<'_>>,
    tray: &mut TrayRuntime,
    mpris: &mut MprisRuntime,
    msg: &zbus::Message,
) {
    let header = msg.header();
    if header.message_type() != MessageType::Signal {
        return;
    }
    let Some(iface) = header.interface().map(|i| i.as_str()) else {
        return;
    };
    let Some(member) = header.member().map(|m| m.as_str()) else {
        return;
    };

    if iface == DBUS_IFACE && member == "NameOwnerChanged" {
        if let Ok((name, _old, new_owner)) = msg.body().deserialize::<(String, String, String)>() {
            if new_owner.is_empty() && tray.is_active() {
                tray.handle_owner_vanished(conn, &name).await;
            }
            if name.starts_with(MPRIS_BUS_PREFIX) {
                mpris
                    .handle_name_owner_changed(conn, dbus, &name, &new_owner)
                    .await;
            }
        }
        return;
    }

    if let Some(path) = header.path().map(|p| p.as_str())
        && path == MPRIS_OBJECT_PATH
        && let Some(sender) = header.sender().map(|s| s.as_str())
    {
        if iface == DBUS_PROPERTIES_IFACE && member == "PropertiesChanged" {
            mpris
                .handle_properties_changed(conn, dbus, sender, msg)
                .await;
            return;
        }
        if iface == MPRIS_PLAYER_IFACE && member == "Seeked" {
            mpris.handle_seeked(dbus, sender, msg).await;
            return;
        }
    }

    if !tray.is_active() {
        return;
    }

    if iface == SNI_WATCHER_IFACE {
        if member == "StatusNotifierItemRegistered" {
            if let Ok(service) = msg.body().deserialize::<String>()
                && let Some((bus_name, object_path)) = parse_sni_service(&service, None)
            {
                tray.refresh_item(conn, dbus, &bus_name, &object_path).await;
            }
        } else if member == "StatusNotifierItemUnregistered"
            && let Ok(service) = msg.body().deserialize::<String>()
        {
            let key = parse_sni_service(&service, None)
                .map_or(service, |(b, p)| canonical_item_key(&b, &p));
            tray.remove_item(conn, &key).await;
        }
        return;
    }

    if iface == SNI_ITEM_IFACE
        && matches!(
            member,
            "NewIcon" | "NewStatus" | "NewTitle" | "NewAttentionIcon"
        )
        && let Some(sender) = header.sender().map(|s| s.as_str())
        && let Some(path) = header.path().map(|p| p.as_str())
    {
        tray.handle_sni_signal(conn, dbus, sender, path).await;
    }
}

async fn emit_watcher_unregistered(conn: &Connection, key: &str) {
    let Ok(iface_ref) = conn
        .object_server()
        .interface::<_, StatusNotifierWatcherServer>(SNI_WATCHER_PATH)
        .await
    else {
        return;
    };
    let _ = StatusNotifierWatcherServer::status_notifier_item_unregistered(
        iface_ref.signal_emitter(),
        key,
    )
    .await;
}

async fn resolve_unique_owner(dbus: Option<&DBusProxy<'_>>, bus_name: &str) -> Option<String> {
    if bus_name.starts_with(':') {
        return Some(bus_name.to_owned());
    }
    let dbus = dbus?;
    let parsed = BusName::try_from(bus_name).ok()?;
    dbus.get_name_owner(parsed)
        .await
        .ok()
        .map(|owner| owner.to_string())
}

async fn build_dynamic_proxy(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &'static str,
) -> Option<Proxy<'static>> {
    let dest_owned: BusName<'static> = BusName::try_from(dest).ok()?.to_owned();
    let path_owned: ObjectPath<'static> = ObjectPath::try_from(path).ok()?.to_owned();
    zbus::proxy::Builder::<Proxy<'static>>::new(conn)
        .destination(dest_owned)
        .path(path_owned)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()
}

/// Returns `true` when a D-Bus error indicates the remote peer timed out or disappeared,
/// so callers abort further property queries to that peer instead of burning consecutive timeouts.
fn is_fatal_peer_error(err: &zbus::Error) -> bool {
    match err {
        zbus::Error::InputOutput(io_err) => matches!(
            io_err.kind(),
            io::ErrorKind::TimedOut
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::UnexpectedEof
        ),
        zbus::Error::FDO(fdo_err) => matches!(
            fdo_err.as_ref(),
            zbus::fdo::Error::NoReply(_)
                | zbus::fdo::Error::TimedOut(_)
                | zbus::fdo::Error::Timeout(_)
                | zbus::fdo::Error::ServiceUnknown(_)
                | zbus::fdo::Error::NameHasNoOwner(_)
                | zbus::fdo::Error::Disconnected(_)
        ),
        _ => false,
    }
}

fn unwrap_property_or_bail<T: Default>(res: zbus::Result<T>) -> Option<T> {
    match res {
        Ok(val) => Some(val),
        Err(err) if is_fatal_peer_error(&err) => None,
        Err(_) => Some(T::default()),
    }
}

async fn query_sni_item(
    conn: &Connection,
    cache: &mut TrayIconCache,
    bus_name: &str,
    object_path: &str,
) -> Option<TrayItem> {
    let proxy = build_dynamic_proxy(conn, bus_name, object_path, SNI_ITEM_IFACE).await?;

    let raw_id: String = unwrap_property_or_bail(proxy.get_property("Id").await)?;
    let raw_title: String = unwrap_property_or_bail(proxy.get_property("Title").await)?;
    let raw_status: String = unwrap_property_or_bail(proxy.get_property("Status").await)?;
    let status = TrayStatus::from_sni_str(&raw_status);

    let icon_name: String = unwrap_property_or_bail(proxy.get_property("IconName").await)?;
    let attention_icon_name: String = if status.needs_attention() {
        unwrap_property_or_bail(proxy.get_property("AttentionIconName").await)?
    } else {
        String::new()
    };

    let pixmaps: Vec<(i32, i32, Vec<u8>)> =
        unwrap_property_or_bail(proxy.get_property("IconPixmap").await)?;
    let attention_pixmaps: Vec<(i32, i32, Vec<u8>)> = if status.needs_attention() {
        unwrap_property_or_bail(proxy.get_property("AttentionIconPixmap").await)?
    } else {
        Vec::new()
    };

    let chosen_pixmaps = if !attention_pixmaps.is_empty() {
        &attention_pixmaps
    } else {
        &pixmaps
    };
    let chosen_icon_name = if !attention_icon_name.trim().is_empty() {
        attention_icon_name.trim()
    } else {
        icon_name.trim()
    };

    let icon = if !chosen_pixmaps.is_empty() {
        let key = format!("pix:{:016x}", hash_pixmaps(chosen_pixmaps));
        cache.get_or_insert_with(&key, || pixmaps_to_mask(chosen_pixmaps))
    } else if !chosen_icon_name.is_empty() {
        let key = format!("name:{chosen_icon_name}");
        cache.get_or_insert_with(&key, || load_icon_by_name(chosen_icon_name))
    } else {
        None
    };

    let menu_path = proxy
        .get_property::<OwnedObjectPath>("Menu")
        .await
        .ok()
        .map(|p| p.as_str().to_owned())
        .filter(|p| !p.is_empty() && p != "/");

    let item_is_menu = proxy
        .get_property::<bool>("ItemIsMenu")
        .await
        .unwrap_or(false);

    let id = sanitize_tray_text(&raw_id);
    let title = sanitize_tray_text(&raw_title);
    let badge = fallback_badge(&id, &title);

    Some(TrayItem {
        key: canonical_item_key(bus_name, object_path),
        bus_name: bus_name.to_owned(),
        object_path: object_path.to_owned(),
        id,
        title,
        badge,
        status,
        icon,
        menu_path,
        item_is_menu,
    })
}

type RawDbusMenuReply = (u32, (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>));

async fn fetch_dbusmenu(
    conn: &Connection,
    bus_name: &str,
    menu_path: &str,
) -> Vec<super::tray::TrayMenuEntry> {
    let Some(proxy) = build_dynamic_proxy(conn, bus_name, menu_path, DBUSMENU_IFACE).await else {
        return Vec::new();
    };
    let prop_names: Vec<&str> = Vec::new();
    let reply: zbus::Result<RawDbusMenuReply> =
        proxy.call("GetLayout", &(0i32, -1i32, prop_names)).await;
    let Ok((_revision, (id, properties, raw_children))) = reply else {
        return Vec::new();
    };
    let mut children = Vec::new();
    for child in raw_children {
        if let Some(parsed) = parse_raw_menu_value(child, 1) {
            children.push(parsed);
        }
    }
    let root = super::tray::RawMenuNode {
        id,
        properties,
        children,
    };
    flatten_dbusmenu(&root)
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

struct MprisRuntime {
    bus_to_unique: HashMap<String, String>,
    tx: Sender<SessionBusEvent>,
}

impl MprisRuntime {
    fn new(tx: Sender<SessionBusEvent>) -> Self {
        Self {
            bus_to_unique: HashMap::new(),
            tx,
        }
    }

    async fn init(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        queue: &CommandQueue,
    ) {
        let Some(dbus_proxy) = dbus else {
            return;
        };

        add_signal_rule(dbus_proxy, DBUS_IFACE, "NameOwnerChanged").await;
        add_mpris_signal_rule(
            dbus_proxy,
            DBUS_PROPERTIES_IFACE,
            "PropertiesChanged",
            MPRIS_OBJECT_PATH,
        )
        .await;
        add_mpris_signal_rule(dbus_proxy, MPRIS_PLAYER_IFACE, "Seeked", MPRIS_OBJECT_PATH).await;

        let Ok(names) = dbus_proxy.list_names().await else {
            return;
        };
        for name in names {
            if queue.is_stopped() {
                break;
            }
            let bus = name.as_str();
            if bus.starts_with(MPRIS_BUS_PREFIX) {
                self.refresh_player(conn, Some(dbus_proxy), bus).await;
            }
        }
    }

    async fn handle_name_owner_changed(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
        new_owner: &str,
    ) {
        if new_owner.is_empty() {
            if self.bus_to_unique.remove(bus_name).is_some() {
                let _ = self
                    .tx
                    .send(SessionBusEvent::Mpris(MprisEvent::PlayerRemoved {
                        bus_name: bus_name.to_owned(),
                    }));
            }
            return;
        }
        self.bus_to_unique
            .insert(bus_name.to_owned(), new_owner.to_owned());
        self.refresh_player(conn, dbus, bus_name).await;
    }

    async fn refresh_player(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
    ) {
        if let Some(owner) = resolve_unique_owner(dbus, bus_name).await {
            self.bus_to_unique.insert(bus_name.to_owned(), owner);
        }

        let Some(player_proxy) =
            build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE).await
        else {
            return;
        };

        let identity = if let Some(root_proxy) =
            build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_ROOT_IFACE).await
        {
            let Some(raw) =
                unwrap_property_or_bail(root_proxy.get_property::<String>("Identity").await)
            else {
                return;
            };
            sanitize_media_text(&raw)
        } else {
            String::new()
        };

        let Some(raw_status) =
            unwrap_property_or_bail(player_proxy.get_property::<String>("PlaybackStatus").await)
        else {
            return;
        };
        let status = if raw_status.is_empty() {
            PlaybackStatus::Stopped
        } else {
            PlaybackStatus::from_mpris_str(&raw_status)
        };

        let Some(raw_metadata) = unwrap_property_or_bail(
            player_proxy
                .get_property::<HashMap<String, OwnedVariant>>("Metadata")
                .await,
        ) else {
            return;
        };
        let metadata = parse_metadata_map(&raw_metadata);

        let Some(can_go_next) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanGoNext").await)
        else {
            return;
        };
        let Some(can_go_previous) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanGoPrevious").await)
        else {
            return;
        };
        let Some(can_play) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanPlay").await)
        else {
            return;
        };
        let Some(can_pause) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanPause").await)
        else {
            return;
        };
        let can_control = match player_proxy.get_property::<bool>("CanControl").await {
            Ok(val) => val,
            Err(err) if is_fatal_peer_error(&err) => return,
            Err(_) => true,
        };
        let capabilities = PlayerCapabilities {
            can_go_next,
            can_go_previous,
            can_play,
            can_pause,
            can_control,
        };

        let position_us = match player_proxy.get_property::<i64>("Position").await {
            Ok(v) => u64::try_from(v).unwrap_or(0),
            Err(err) if is_fatal_peer_error(&err) => return,
            Err(_) => 0,
        };

        let rate = match player_proxy.get_property::<f64>("Rate").await {
            Ok(r) if r.is_finite() && r > 0.0 => r,
            Err(err) if is_fatal_peer_error(&err) => return,
            Ok(_) | Err(_) => 1.0,
        };

        let snap = PlayerSnapshot {
            bus_name: bus_name.to_owned(),
            identity,
            status,
            metadata,
            capabilities,
            position_us,
            position_anchor: Instant::now(),
            rate,
            last_active_seq: 0,
        };

        let _ = self
            .tx
            .send(SessionBusEvent::Mpris(MprisEvent::PlayerUpsert(Box::new(
                snap,
            ))));
    }

    fn bus_names_for_sender(&self, sender: &str) -> Vec<String> {
        self.bus_to_unique
            .iter()
            .filter(|(bus, owner)| bus.as_str() == sender || owner.as_str() == sender)
            .map(|(bus, _)| bus.clone())
            .collect()
    }

    async fn resolve_bus_names_for_sender(
        &mut self,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
    ) -> Vec<String> {
        let existing = self.bus_names_for_sender(sender);
        if !existing.is_empty() {
            return existing;
        }
        let Some(dbus_proxy) = dbus else {
            return Vec::new();
        };
        let Ok(names) = dbus_proxy.list_names().await else {
            return Vec::new();
        };
        for name in names {
            let bus = name.as_str();
            if bus.starts_with(MPRIS_BUS_PREFIX)
                && let Some(owner) = resolve_unique_owner(Some(dbus_proxy), bus).await
            {
                self.bus_to_unique.insert(bus.to_owned(), owner);
            }
        }
        self.bus_names_for_sender(sender)
    }

    async fn handle_properties_changed(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        msg: &zbus::Message,
    ) {
        let Ok((iface_name, changed, invalidated)) =
            msg.body()
                .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        else {
            return;
        };
        if iface_name != MPRIS_PLAYER_IFACE {
            return;
        }
        let bus_names = self.resolve_bus_names_for_sender(dbus, sender).await;
        if bus_names.is_empty() {
            return;
        }
        let metadata_key_present = changed.contains_key("Metadata");
        let patch = parse_player_properties_patch(&changed);
        if !patch.is_empty() {
            for bus_name in &bus_names {
                let _ = self
                    .tx
                    .send(SessionBusEvent::Mpris(MprisEvent::PropertiesChanged {
                        bus_name: bus_name.clone(),
                        patch: Box::new(patch.clone()),
                    }));
            }
        }
        if properties_changed_needs_refresh(&patch, &invalidated, metadata_key_present) {
            for bus_name in &bus_names {
                self.refresh_player(conn, dbus, bus_name).await;
            }
        }
    }

    async fn handle_seeked(
        &mut self,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        msg: &zbus::Message,
    ) {
        let Ok(raw_pos) = msg.body().deserialize::<i64>() else {
            return;
        };
        let position_us = u64::try_from(raw_pos).unwrap_or(0);
        for bus_name in self.resolve_bus_names_for_sender(dbus, sender).await {
            let _ = self.tx.send(SessionBusEvent::Mpris(MprisEvent::Seeked {
                bus_name,
                position_us,
            }));
        }
    }

    async fn dispatch_command(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        cmd: MprisCommand,
    ) {
        match cmd {
            MprisCommand::PlayPause { bus_name } => {
                if !call_mpris_method(conn, &bus_name, "PlayPause").await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Next { bus_name } => {
                if !call_mpris_method(conn, &bus_name, "Next").await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Previous { bus_name } => {
                if !call_mpris_method(conn, &bus_name, "Previous").await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Refresh { bus_name } => {
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::SeekTo {
                bus_name,
                track_id,
                target_us,
                current_us,
            } => {
                let Some(proxy) =
                    build_dynamic_proxy(conn, &bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE)
                        .await
                else {
                    return;
                };
                let mut sought = false;
                if let Some(tid) = track_id.as_deref()
                    && let Ok(obj_path) = ObjectPath::try_from(tid)
                    && let Ok(pos_i64) = i64::try_from(target_us)
                {
                    match proxy
                        .call::<_, _, ()>("SetPosition", &(obj_path, pos_i64))
                        .await
                    {
                        Ok(()) => sought = true,
                        Err(err) if is_fatal_peer_error(&err) => return,
                        Err(_) => {}
                    }
                }
                if !sought {
                    let delta = i128::from(target_us) - i128::from(current_us);
                    let delta_i64 =
                        i64::try_from(delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)))
                            .unwrap_or(0);
                    if let Err(err) = proxy.call::<_, _, ()>("Seek", &(delta_i64,)).await
                        && is_fatal_peer_error(&err)
                    {
                        return;
                    }
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
        }
    }
}

/// Invokes a zero-arg MPRIS `Player` method; returns `false` if the proxy could not be built
/// or the peer timed out / vanished (so the caller skips a doomed follow-up refresh).
async fn call_mpris_method(conn: &Connection, bus_name: &str, method: &str) -> bool {
    let Some(proxy) =
        build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE).await
    else {
        return false;
    };
    let res: zbus::Result<()> = proxy.call(method, &()).await;
    should_continue_after_call(&res)
}

fn should_continue_after_call(res: &zbus::Result<()>) -> bool {
    match res {
        Ok(()) => true,
        Err(err) => !is_fatal_peer_error(err),
    }
}

async fn add_mpris_signal_rule(dbus: &DBusProxy<'_>, iface: &str, member: &str, path: &str) {
    let Ok(obj_path) = ObjectPath::try_from(path) else {
        return;
    };
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .path(obj_path)
        .build()
    else {
        return;
    };
    let _ = dbus.add_match_rule(rule).await;
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::pin::Pin;
    use std::sync::{Arc, mpsc};
    use std::task::{Context, Poll};
    use std::thread;
    use std::time::Duration;

    use super::{
        CommandQueue, MprisCommand, SessionBusCommand, SessionItem, is_fatal_peer_error,
        next_event_from_stream, should_continue_after_call, unwrap_property_or_bail,
    };

    struct PendingMessageStream;

    impl zbus::export::futures_core::Stream for PendingMessageStream {
        type Item = zbus::Result<zbus::Message>;

        fn poll_next(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            Poll::Pending
        }
    }

    #[test]
    fn command_queue_wakes_pending_next_event_fifo_without_lost_wakeups() {
        let queue = Arc::new(CommandQueue::new());
        let consumer_q = Arc::clone(&queue);
        let (done_tx, done_rx) = mpsc::channel();

        let consumer = thread::spawn(move || {
            let received = zbus::block_on(async move {
                let mut stream = PendingMessageStream;
                let mut out = Vec::new();
                loop {
                    match next_event_from_stream(&mut stream, &consumer_q).await {
                        SessionItem::Command(cmd) => out.push(cmd),
                        SessionItem::Shutdown => break,
                        SessionItem::Message(_) => unreachable!("pending stream yields nothing"),
                    }
                }
                out
            });
            let _ = done_tx.send(received);
        });

        let expected = vec![
            SessionBusCommand::Mpris(MprisCommand::PlayPause {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            }),
            SessionBusCommand::Mpris(MprisCommand::Next {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            }),
            SessionBusCommand::Mpris(MprisCommand::Previous {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
            }),
        ];

        // Allow the consumer task to park in `Poll::Pending` before waking it across threads.
        thread::sleep(Duration::from_millis(20));
        queue.push(expected[0].clone());
        thread::sleep(Duration::from_millis(10));
        queue.push(expected[1].clone());
        queue.push(expected[2].clone());
        thread::sleep(Duration::from_millis(10));
        queue.shutdown();

        let received = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("next_event must wake from Pending without lost wakeups");
        consumer
            .join()
            .expect("consumer thread should exit cleanly");
        assert_eq!(received, expected);
    }

    #[test]
    fn timeout_or_proxy_failure_does_not_block_subsequent_mpris_commands() {
        let timeout_err = zbus::Error::InputOutput(Arc::new(io::Error::new(
            io::ErrorKind::TimedOut,
            "method call timed out",
        )));
        let no_reply_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::NoReply(
            "peer did not reply".to_owned(),
        )));
        let vanished_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::ServiceUnknown(
            "org.mpris.MediaPlayer2.hung".to_owned(),
        )));
        let missing_prop_err = zbus::Error::FDO(Box::new(zbus::fdo::Error::UnknownProperty(
            "Rate".to_owned(),
        )));

        assert!(is_fatal_peer_error(&timeout_err));
        assert!(is_fatal_peer_error(&no_reply_err));
        assert!(is_fatal_peer_error(&vanished_err));
        assert!(!is_fatal_peer_error(&missing_prop_err));

        assert_eq!(unwrap_property_or_bail::<String>(Err(timeout_err)), None);
        assert_eq!(
            unwrap_property_or_bail::<String>(Err(missing_prop_err)),
            Some(String::new())
        );

        let queue = Arc::new(CommandQueue::new());
        queue.push(SessionBusCommand::Mpris(MprisCommand::PlayPause {
            bus_name: "org.mpris.MediaPlayer2.hung".to_owned(),
        }));
        queue.push(SessionBusCommand::Mpris(MprisCommand::PlayPause {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        }));
        queue.push(SessionBusCommand::Mpris(MprisCommand::Next {
            bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
        }));

        let processed = zbus::block_on(async {
            let mut stream = PendingMessageStream;
            let mut log = Vec::new();
            for _ in 0..3 {
                let SessionItem::Command(SessionBusCommand::Mpris(cmd)) =
                    next_event_from_stream(&mut stream, &queue).await
                else {
                    panic!("expected queued MPRIS command");
                };
                match cmd {
                    MprisCommand::PlayPause { bus_name } => {
                        let call_res: zbus::Result<()> = if bus_name.ends_with(".hung") {
                            Err(zbus::Error::InputOutput(Arc::new(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "hung player",
                            ))))
                        } else {
                            Ok(())
                        };
                        if should_continue_after_call(&call_res) {
                            log.push(format!("ok:PlayPause:{bus_name}"));
                        } else {
                            log.push(format!("bailed:PlayPause:{bus_name}"));
                        }
                    }
                    MprisCommand::Next { bus_name } => {
                        log.push(format!("ok:Next:{bus_name}"));
                    }
                    _ => unreachable!(),
                }
            }
            log
        });

        assert_eq!(
            processed,
            vec![
                "bailed:PlayPause:org.mpris.MediaPlayer2.hung",
                "ok:PlayPause:org.mpris.MediaPlayer2.mpd",
                "ok:Next:org.mpris.MediaPlayer2.mpd",
            ]
        );
    }
}
