//! Single-connection `zbus` system bus monitor: UPower battery, logind `LockedHint`,
//! `net.hadess.PowerProfiles` (`power-profiles-daemon`) and logind power actions.

use std::collections::{HashMap, VecDeque};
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
use zbus::proxy::CacheProperties;
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Proxy};

use evoker_core::ipc::PowerProfileKind;

use super::battery::{self, BatteryReading};
use super::power_profiles::{
    POWER_PROFILES_DEST, POWER_PROFILES_IFACE, POWER_PROFILES_PATH, PowerProfilesStatus,
    ProfileSet, parse_profile_name, profile_dbus_name,
};

const UPOWER_DEST: &str = "org.freedesktop.UPower";
const UPOWER_DISPLAY_PATH: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const UPOWER_DEVICE_IFACE: &str = "org.freedesktop.UPower.Device";
const UPOWER_TYPE_BATTERY: u32 = 2;

const LOGIND_DEST: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER_IFACE: &str = "org.freedesktop.login1.Manager";
const LOGIND_SESSION_IFACE: &str = "org.freedesktop.login1.Session";

const DBUS_PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const DBUS_IFACE: &str = "org.freedesktop.DBus";

/// Events delivered from the system D-Bus monitor into the `calloop` event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemBusEvent {
    Battery(Option<BatteryReading>),
    Locked(bool),
    PowerProfiles(PowerProfilesStatus),
}

/// Commands dispatched from `calloop` to the system D-Bus worker (same single connection).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemBusCommand {
    /// Sets `net.hadess.PowerProfiles.ActiveProfile`.
    SetPowerProfile(PowerProfileKind),
    /// `org.freedesktop.login1.Manager.Suspend(false)`.
    Suspend,
    /// `org.freedesktop.login1.Manager.Reboot(false)`.
    Reboot,
    /// `org.freedesktop.login1.Manager.PowerOff(false)`.
    PowerOff,
}

impl SystemBusCommand {
    /// logind `Manager` method name for power actions (`None` for non-logind commands).
    #[must_use]
    pub const fn logind_method(self) -> Option<&'static str> {
        match self {
            Self::Suspend => Some("Suspend"),
            Self::Reboot => Some("Reboot"),
            Self::PowerOff => Some("PowerOff"),
            Self::SetPowerProfile(_) => None,
        }
    }
}

/// Handle owning the dedicated system-bus worker thread; shuts down without blocking forever.
pub struct SystemBusHandle {
    shutdown: Arc<ShutdownSignal>,
    thread: Option<JoinHandle<()>>,
}

impl SystemBusHandle {
    /// Queues a command for the worker thread; returns `false` when the worker is not running
    /// (e.g. the system bus is unavailable) so callers can warn cleanly.
    #[must_use]
    pub fn send(&self, cmd: SystemBusCommand) -> bool {
        self.shutdown.push(cmd)
    }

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
    closed: AtomicBool,
    pending: Mutex<VecDeque<SystemBusCommand>>,
    waker: Mutex<Option<Waker>>,
}

impl ShutdownSignal {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            pending: Mutex::new(VecDeque::new()),
            waker: Mutex::new(None),
        }
    }

    /// Marks the worker as gone so later [`Self::push`] calls report failure.
    fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    /// Enqueues `cmd`; returns `false` when the worker already exited or is shutting down.
    fn push(&self, cmd: SystemBusCommand) -> bool {
        if self.is_stopped() || self.closed.load(Ordering::Acquire) {
            return false;
        }
        let queued = self.pending.lock().is_ok_and(|mut q| {
            q.push_back(cmd);
            true
        });
        if queued {
            self.wake();
        }
        queued
    }

    fn pop(&self) -> Option<SystemBusCommand> {
        self.pending.lock().ok().and_then(|mut q| q.pop_front())
    }

    fn wake(&self) {
        if let Ok(mut slot) = self.waker.lock()
            && let Some(waker) = slot.take()
        {
            waker.wake();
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
        self.wake();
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
    last_profiles: Option<PowerProfilesStatus>,
}

impl<'a> EventEmitter<'a> {
    fn new(tx: &'a Sender<SystemBusEvent>) -> Self {
        Self {
            tx,
            last_battery: None,
            last_locked: None,
            last_profiles: None,
        }
    }

    fn power_profiles(&mut self, status: PowerProfilesStatus) -> bool {
        if self.last_profiles == Some(status) {
            return true;
        }
        self.last_profiles = Some(status);
        self.tx.send(SystemBusEvent::PowerProfiles(status)).is_ok()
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
    run_system_bus_inner(tx, &shutdown).await;
    shutdown.mark_closed();
}

#[allow(clippy::too_many_lines)]
async fn run_system_bus_inner(tx: Sender<SystemBusEvent>, shutdown: &Arc<ShutdownSignal>) {
    if shutdown.is_stopped() {
        return;
    }

    let mut emitter = EventEmitter::new(&tx);
    let mut warned = false;
    let mut profiles_warned = false;

    let conn = match Connection::system().await {
        Ok(conn) => conn,
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("system D-Bus unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            let _ = emitter.locked(false);
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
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

    // `power-profiles-daemon` (optional): same connection, no polling. Rules are installed even
    // when the daemon is absent so a later start is noticed via `NameOwnerChanged`.
    let profiles_proxy = build_uncached_proxy(
        &conn,
        POWER_PROFILES_DEST,
        POWER_PROFILES_PATH,
        POWER_PROFILES_IFACE,
    )
    .await;
    let mut profiles_active = false;
    if let Some(ref dbus) = dbus_proxy {
        profiles_active = add_props_rule(dbus, POWER_PROFILES_PATH, POWER_PROFILES_IFACE).await;
        profiles_active &= add_name_owner_rule(dbus, POWER_PROFILES_DEST).await;
    }
    match profiles_proxy.as_ref() {
        Some(proxy) => {
            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned).await;
        }
        None => {
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
        }
    }

    loop {
        let item = match next_event(&mut stream, shutdown).await {
            BusItem::Shutdown => break,
            BusItem::Command(cmd) => {
                run_command(&conn, profiles_proxy.as_ref(), cmd).await;
                continue;
            }
            BusItem::Message(item) => item,
        };
        let Ok(msg) = item else {
            continue;
        };
        let header = msg.header();
        if header.message_type() != MessageType::Signal {
            continue;
        }
        if profiles_active
            && header.interface().is_some_and(|i| i.as_str() == DBUS_IFACE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "NameOwnerChanged")
        {
            if let Ok((name, _old, new_owner)) =
                msg.body().deserialize::<(String, String, String)>()
                && name == POWER_PROFILES_DEST
                && let Some(proxy) = profiles_proxy.as_ref()
            {
                if new_owner.is_empty() {
                    if !emitter.power_profiles(PowerProfilesStatus::Absent) {
                        break;
                    }
                } else {
                    refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned).await;
                }
            }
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

        if profiles_active
            && path == POWER_PROFILES_PATH
            && iface == POWER_PROFILES_IFACE
            && let Some(proxy) = profiles_proxy.as_ref()
        {
            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned).await;
        } else if upower_active && path == UPOWER_DISPLAY_PATH && iface == UPOWER_DEVICE_IFACE {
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

enum BusItem {
    Message(zbus::Result<zbus::Message>),
    Command(SystemBusCommand),
    Shutdown,
}

async fn next_event(stream: &mut MessageStream, control: &ShutdownSignal) -> BusItem {
    poll_fn(|cx| {
        if control.is_stopped() {
            return Poll::Ready(BusItem::Shutdown);
        }
        if let Some(cmd) = control.pop() {
            return Poll::Ready(BusItem::Command(cmd));
        }
        control.register(cx.waker());
        if control.is_stopped() {
            return Poll::Ready(BusItem::Shutdown);
        }
        if let Some(cmd) = control.pop() {
            return Poll::Ready(BusItem::Command(cmd));
        }
        match Pin::new(&mut *stream).poll_next(cx) {
            Poll::Ready(Some(item)) => Poll::Ready(BusItem::Message(item)),
            Poll::Ready(None) => Poll::Ready(BusItem::Shutdown),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

async fn build_uncached_proxy(
    conn: &Connection,
    dest: &'static str,
    path: &'static str,
    iface: &'static str,
) -> Option<Proxy<'static>> {
    zbus::proxy::Builder::<Proxy<'static>>::new(conn)
        .destination(dest)
        .path(path)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()
}

async fn add_name_owner_rule(dbus: &DBusProxy<'_>, name: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_IFACE)
        .member("NameOwnerChanged")
        .add_arg(name)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

/// Reads `ActiveProfile` + `Profiles`; emits `Absent` once (single warning) if the daemon is missing.
async fn refresh_power_profiles(
    proxy: &Proxy<'_>,
    emitter: &mut EventEmitter<'_>,
    warned: &mut bool,
) {
    let status = match read_power_profiles(proxy).await {
        Ok(status) => status,
        Err(err) => {
            warn_once(
                warned,
                &format!("power-profiles-daemon unavailable ({err}); hiding power profile module"),
            );
            PowerProfilesStatus::Absent
        }
    };
    let _ = emitter.power_profiles(status);
}

async fn read_power_profiles(proxy: &Proxy<'_>) -> zbus::Result<PowerProfilesStatus> {
    let active: String = proxy.get_property("ActiveProfile").await?;
    let profiles: Vec<HashMap<String, OwnedVariant>> = proxy.get_property("Profiles").await?;
    let names: Vec<String> = profiles
        .iter()
        .filter_map(|dict| {
            dict.get("Profile")
                .and_then(|v| v.downcast_ref::<&str>().ok())
                .map(str::to_owned)
        })
        .collect();
    let available = ProfileSet::from_names(names.iter().map(String::as_str));
    let Some(active) = parse_profile_name(&active) else {
        return Err(zbus::Error::Failure(format!(
            "unknown ActiveProfile `{active}`"
        )));
    };
    Ok(PowerProfilesStatus::Present { active, available })
}

async fn run_command(conn: &Connection, profiles: Option<&Proxy<'_>>, cmd: SystemBusCommand) {
    let result: Result<(), String> = match cmd {
        SystemBusCommand::SetPowerProfile(kind) => match profiles {
            Some(proxy) => proxy
                .set_property("ActiveProfile", profile_dbus_name(kind))
                .await
                .map_err(|e| e.to_string()),
            None => Err("power-profiles-daemon proxy unavailable".to_owned()),
        },
        SystemBusCommand::Suspend | SystemBusCommand::Reboot | SystemBusCommand::PowerOff => {
            match cmd.logind_method() {
                Some(method) => call_logind(conn, method).await,
                None => Ok(()),
            }
        }
    };
    if let Err(err) = result {
        let _ = writeln!(
            io::stderr(),
            "{}: warning: system D-Bus command {cmd:?} failed: {err}",
            evoker_core::APP_ID
        );
    }
}

async fn call_logind(conn: &Connection, method: &str) -> Result<(), String> {
    let manager = Proxy::new(conn, LOGIND_DEST, LOGIND_PATH, LOGIND_MANAGER_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    manager
        .call_method(method, &(false,))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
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

#[cfg(test)]
mod tests {
    use evoker_core::ipc::PowerProfileKind;

    use super::{ShutdownSignal, SystemBusCommand};

    #[test]
    fn command_queue_is_fifo_and_rejects_after_close_or_stop() {
        let signal = ShutdownSignal::new();
        assert!(signal.push(SystemBusCommand::Suspend));
        assert!(signal.push(SystemBusCommand::SetPowerProfile(
            PowerProfileKind::Balanced
        )));
        assert_eq!(signal.pop(), Some(SystemBusCommand::Suspend));
        assert_eq!(
            signal.pop(),
            Some(SystemBusCommand::SetPowerProfile(
                PowerProfileKind::Balanced
            ))
        );
        assert_eq!(signal.pop(), None);

        signal.mark_closed();
        assert!(!signal.push(SystemBusCommand::Reboot));

        let stopped = ShutdownSignal::new();
        stopped.trigger();
        assert!(!stopped.push(SystemBusCommand::PowerOff));
    }

    #[test]
    fn logind_methods_map_to_manager_calls() {
        assert_eq!(SystemBusCommand::Suspend.logind_method(), Some("Suspend"));
        assert_eq!(SystemBusCommand::Reboot.logind_method(), Some("Reboot"));
        assert_eq!(SystemBusCommand::PowerOff.logind_method(), Some("PowerOff"));
        assert_eq!(
            SystemBusCommand::SetPowerProfile(PowerProfileKind::Balanced).logind_method(),
            None
        );
    }
}
