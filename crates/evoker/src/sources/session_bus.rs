//! Shared single-connection `zbus` session bus worker bridged to `calloop`.
//!
//! Hosts `org.freedesktop.Notifications` (T13) and is designed to be extended
//! with StatusNotifierItem / DBusMenu (T15) on the same session D-Bus connection.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::io::{self, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};

use calloop::channel::{self, Channel, Sender};
use zbus::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

use super::notifications::{
    NOTIFICATIONS_BUS_NAME, NOTIFICATIONS_OBJECT_PATH, NotificationCommand, NotificationEvent,
    NotificationsServer,
};

/// Events delivered from the shared session D-Bus worker into the `calloop` event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionBusEvent {
    Notification(NotificationEvent),
}

/// Commands dispatched from `calloop` to the shared session D-Bus worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionBusCommand {
    Notification(NotificationCommand),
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

struct CommandQueue {
    stopped: AtomicBool,
    pending: Mutex<VecDeque<SessionBusCommand>>,
    waker: Mutex<Option<Waker>>,
}

impl CommandQueue {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            pending: Mutex::new(VecDeque::new()),
            waker: Mutex::new(None),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn push(&self, cmd: SessionBusCommand) {
        if self.is_stopped() {
            return;
        }
        if let Ok(mut pending) = self.pending.lock() {
            pending.push_back(cmd);
        }
        self.wake();
    }

    fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake();
    }

    fn wake(&self) {
        if let Ok(mut slot) = self.waker.lock()
            && let Some(waker) = slot.take()
        {
            waker.wake();
        }
    }

    fn register(&self, waker: &Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(waker.clone());
        }
    }

    fn pop(&self) -> Option<SessionBusCommand> {
        self.pending.lock().ok().and_then(|mut q| q.pop_front())
    }

    async fn next_or_shutdown(&self) -> Option<SessionBusCommand> {
        poll_fn(|cx| {
            if let Some(cmd) = self.pop() {
                return Poll::Ready(Some(cmd));
            }
            if self.is_stopped() {
                return Poll::Ready(None);
            }
            self.register(cx.waker());
            if let Some(cmd) = self.pop() {
                return Poll::Ready(Some(cmd));
            }
            if self.is_stopped() {
                return Poll::Ready(None);
            }
            Poll::Pending
        })
        .await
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
            zbus::block_on(run_session_bus(tx, worker_queue));
        }) {
        Ok(handle) => Some(handle),
        Err(err) => {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed to spawn session D-Bus thread ({err}); notifications disabled",
                evoker_core::APP_ID
            );
            None
        }
    };

    (rx, SessionBusHandle { queue, thread })
}

async fn run_session_bus(tx: Sender<SessionBusEvent>, queue: Arc<CommandQueue>) {
    if queue.is_stopped() {
        return;
    }

    let conn = match Connection::session().await {
        Ok(conn) => conn,
        Err(err) => {
            warn_session_bus(&format!(
                "session D-Bus unavailable ({err}); notifications disabled"
            ));
            return;
        }
    };

    if queue.is_stopped() {
        return;
    }

    let notifications_active = register_notifications(&conn, tx).await;
    if !notifications_active {
        return;
    }

    while let Some(cmd) = queue.next_or_shutdown().await {
        match cmd {
            SessionBusCommand::Notification(notif_cmd) => {
                dispatch_notification_command(&conn, notif_cmd).await;
            }
        }
    }

    let _ = conn.release_name(NOTIFICATIONS_BUS_NAME).await;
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
