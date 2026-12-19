//! Single-connection `zbus` system bus monitor: UPower battery + logind `LockedHint`.

use std::collections::HashMap;
use std::future::poll_fn;
use std::io::{self, Write as _};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};

use calloop::channel::{self, Channel, Sender};
use zbus::export::futures_core::Stream as _;
use zbus::fdo::DBusProxy;
use zbus::message::Type as MessageType;
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Proxy};

use super::battery::{self, BatteryReading};

const UPOWER_DEST: &str = "org.freedesktop.UPower";
const UPOWER_DISPLAY_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const UPOWER_DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";
const UPOWER_TYPE_BATTERY: u32 = 2;

const LOGIND_DEST: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER_IFACE: &str = "org.freedesktop.login1.Manager";
const LOGIND_SESSION_IFACE: &str = "org.freedesktop.login1.Session";

const DBUS_PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";

/// Events delivered from the system D-Bus monitor into the `calloop` event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemBusEvent {
    Battery(Option<BatteryReading>),
    Locked(bool),
}

/// Handle owning the dedicated system-bus worker thread; shuts down without blocking forever.
pub struct SystemBusHandle {
    shutdown: Arc<ShutdownSignal>,
    thread: Option<JoinHandle<()>>,
}

impl SystemBusHandle {
    /// Signals the worker thread to exit and joins it cleanly.
    pub fn shutdown(&mut self) {
        self.shutdown.trigger();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SystemBusHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct ShutdownSignal {
    stopped: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl ShutdownSignal {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn register(&self, waker: &Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(waker.clone());
        }
    }

    fn trigger(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Ok(mut slot) = self.waker.lock()
            && let Some(waker) = slot.take()
        {
            waker.wake();
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct UpowerDeviceState {
    is_present: bool,
    device_type: u32,
    percentage: f64,
    state: u32,
}

impl UpowerDeviceState {
    fn reading(self) -> Option<BatteryReading> {
        if self.device_type != UPOWER_TYPE_BATTERY {
            return None;
        }
        BatteryReading::from_upower(self.percentage, self.state, self.is_present)
    }

    fn apply_changes(&mut self, changed: &HashMap<String, OwnedVariant>) -> bool {
        let mut touched = false;
        if let Some(v) = changed.get("IsPresent")
            && let Ok(val) = bool::try_from(v)
        {
            self.is_present = val;
            touched = true;
        }
        if let Some(v) = changed.get("Type")
            && let Ok(val) = u32::try_from(v)
        {
            self.device_type = val;
            touched = true;
        }
        if let Some(v) = changed.get("Percentage")
            && let Ok(val) = f64::try_from(v)
        {
            self.percentage = val;
            touched = true;
        }
        if let Some(v) = changed.get("State")
            && let Ok(val) = u32::try_from(v)
        {
            self.state = val;
            touched = true;
        }
        touched
    }
}

/// Spawns the lightweight single-connection `zbus` system bus thread.
#[must_use]
pub fn spawn() -> (Channel<SystemBusEvent>, SystemBusHandle) {
    let (tx, rx) = channel::channel();
    let shutdown = Arc::new(ShutdownSignal::new());
    let worker_shutdown = Arc::clone(&shutdown);

    let thread = match thread::Builder::new()
        .name("evoker-sysbus".to_owned())
        .spawn(move || {
            zbus::block_on(run_system_bus(tx, worker_shutdown));
        }) {
        Ok(handle) => Some(handle),
        Err(err) => {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed to spawn system D-Bus thread ({err}); using sysfs fallback",
                evoker_core::APP_ID
            );
            None
        }
    };

    (rx, SystemBusHandle { shutdown, thread })
}

struct EventEmitter<'a> {
    tx: &'a Sender<SystemBusEvent>,
    last_battery: Option<Option<BatteryReading>>,
    last_locked: Option<bool>,
}

impl<'a> EventEmitter<'a> {
    fn new(tx: &'a Sender<SystemBusEvent>) -> Self {
        Self {
            tx,
            last_battery: None,
            last_locked: None,
        }
    }

    fn battery(&mut self, reading: Option<BatteryReading>) -> bool {
        if self.last_battery == Some(reading) {
            return true;
        }
        self.last_battery = Some(reading);
        self.tx.send(SystemBusEvent::Battery(reading)).is_ok()
    }

    fn locked(&mut self, locked: bool) -> bool {
        if self.last_locked == Some(locked) {
            return true;
        }
        self.last_locked = Some(locked);
        self.tx.send(SystemBusEvent::Locked(locked)).is_ok()
    }
}

async fn run_system_bus(tx: Sender<SystemBusEvent>, shutdown: Arc<ShutdownSignal>) {
    if shutdown.is_stopped() {
        return;
    }

    let mut emitter = EventEmitter::new(&tx);
    let mut warned = false;

    let conn = match Connection::system().await {
        Ok(conn) => conn,
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("system D-Bus unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            let _ = emitter.locked(false);
            return;
        }
    };

    if shutdown.is_stopped() {
        return;
    }

    // Create the single message stream before installing match rules so no signal is missed.
    let mut stream = MessageStream::from(&conn);
    let dbus_proxy = DBusProxy::new(&conn).await.ok();

    let mut upower = UpowerDeviceState::default();
    let upower_active = match read_initial_upower(&conn).await {
        Ok(initial) => {
            upower = initial;
            let _ = emitter.battery(upower.reading());
            if let Some(ref dbus) = dbus_proxy {
                add_props_rule(dbus, UPOWER_DISPLAY_PATH, UPOWER_DEVICE_IFACE).await
            } else {
                false
            }
        }
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("UPower unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            false
        }
    };

    let session_path = match resolve_logind_session(&conn).await {
        Ok(path) => {
            let locked = read_initial_locked_hint(&conn, &path)
                .await
                .unwrap_or(false);
            let _ = emitter.locked(locked);
            let subscribed = if let Some(ref dbus) = dbus_proxy {
                add_props_rule(dbus, path.as_str(), LOGIND_SESSION_IFACE).await
            } else {
                false
            };
            subscribed.then_some(path)
        }
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("logind LockedHint unavailable ({err}); assuming unlocked"),
            );
            let _ = emitter.locked(false);
            None
        }
    };

    if !upower_active && session_path.is_none() {
        return;
    }

    while let Some(item) = next_or_shutdown(&mut stream, &shutdown).await {
        let Ok(msg) = item else {
            continue;
        };
        let header = msg.header();
        if header.message_type() != MessageType::Signal {
            continue;
        }
        let is_props_changed = header
            .interface()
            .is_some_and(|i| i.as_str() == DBUS_PROPS_IFACE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "PropertiesChanged");
        if !is_props_changed {
            continue;
        }
        let Some(path) = header.path().map(|p| p.as_str().to_owned()) else {
            continue;
        };
        let Ok((iface, changed, _invalidated)) =
            msg.body()
                .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        else {
            continue;
        };

        if upower_active && path == UPOWER_DISPLAY_PATH && iface == UPOWER_DEVICE_IFACE {
            if upower.apply_changes(&changed) && !emitter.battery(upower.reading()) {
                break;
            }
        } else if session_path.as_deref() == Some(path.as_str())
            && iface == LOGIND_SESSION_IFACE
            && let Some(val) = changed.get("LockedHint")
            && let Ok(locked) = bool::try_from(val)
            && !emitter.locked(locked)
        {
            break;
        }
    }
}

async fn next_or_shutdown(
    stream: &mut MessageStream,
    shutdown: &ShutdownSignal,
) -> Option<zbus::Result<zbus::Message>> {
    poll_fn(|cx| {
        if shutdown.is_stopped() {
            return Poll::Ready(None);
        }
        shutdown.register(cx.waker());
        if shutdown.is_stopped() {
            return Poll::Ready(None);
        }
        Pin::new(&mut *stream).poll_next(cx)
    })
    .await
}

async fn add_props_rule(dbus: &DBusProxy<'_>, path: &str, arg0: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_PROPS_IFACE)
        .member("PropertiesChanged")
        .path(path)
        .add_arg(arg0)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

async fn read_initial_upower(conn: &Connection) -> zbus::Result<UpowerDeviceState> {
    let proxy = Proxy::new(conn, UPOWER_DEST, UPOWER_DISPLAY_PATH, UPOWER_DEVICE_IFACE).await?;
    let is_present: bool = proxy.get_property("IsPresent").await?;
    let device_type: u32 = proxy.get_property("Type").await?;
    let percentage: f64 = proxy.get_property("Percentage").await.unwrap_or(0.0);
    let state: u32 = proxy.get_property("State").await.unwrap_or(0);
    Ok(UpowerDeviceState {
        is_present,
        device_type,
        percentage,
        state,
    })
}

async fn resolve_logind_session(conn: &Connection) -> zbus::Result<String> {
    let manager = Proxy::new(conn, LOGIND_DEST, LOGIND_PATH, LOGIND_MANAGER_IFACE).await?;
    if let Ok(reply) = manager
        .call_method("GetSessionByPID", &(std::process::id(),))
        .await
        && let Ok(path) = reply.body().deserialize::<OwnedObjectPath>()
    {
        return Ok(path.as_str().to_owned());
    }
    if let Ok(session_id) = std::env::var("XDG_SESSION_ID") {
        let trimmed = session_id.trim();
        if !trimmed.is_empty() {
            let reply = manager.call_method("GetSession", &(trimmed,)).await?;
            let path: OwnedObjectPath = reply.body().deserialize()?;
            return Ok(path.as_str().to_owned());
        }
    }
    let reply = manager.call_method("GetSession", &("auto",)).await?;
    let path: OwnedObjectPath = reply.body().deserialize()?;
    Ok(path.as_str().to_owned())
}

async fn read_initial_locked_hint(conn: &Connection, session_path: &str) -> zbus::Result<bool> {
    let proxy = Proxy::new(conn, LOGIND_DEST, session_path, LOGIND_SESSION_IFACE).await?;
    proxy.get_property("LockedHint").await
}

fn warn_once(warned: &mut bool, message: &str) {
    if !*warned {
        *warned = true;
        let _ = writeln!(io::stderr(), "{}: warning: {message}", evoker_core::APP_ID);
    }
}
