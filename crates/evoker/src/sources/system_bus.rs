//! Single-connection `zbus` system bus monitor: UPower battery, logind `LockedHint`,
//! `net.hadess.PowerProfiles` (`power-profiles-daemon`) and logind power actions.

use std::collections::{HashMap, VecDeque};
use std::future::poll_fn;
use std::io::{self, Write as _};
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use calloop::channel::{self, Channel, Sender};
use zbus::export::futures_core::Stream as _;
use zbus::fdo::DBusProxy;
use zbus::message::Type as MessageType;
use zbus::proxy::CacheProperties;
use zbus::{Connection, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Proxy};

use evoker_core::ipc::PowerProfileKind;

use super::battery::{self, BatteryReading};
use super::bluez::{
    self, BLUEZ_ADAPTER_IFACE, BLUEZ_DEST, BLUEZ_DEVICE_IFACE, BLUEZ_ROOT_PATH, BluetoothErrorKind,
    BluetoothModel, BluetoothStatus, OBJECT_MANAGER_IFACE,
};
use super::network_manager::{
    self, NM_DEST, NM_DEVICE_IFACE, NM_IFACE, NM_PATH, NM_WIRELESS_IFACE, WifiErrorKind, WifiStatus,
};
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
const SYSTEM_DBUS_MAX_QUEUED: NonZeroUsize = NonZeroUsize::MIN.saturating_add(511);
const SYSTEM_DBUS_METHOD_TIMEOUT: Duration = Duration::from_secs(5);
const BUFFERED_SIGNAL_CAP: usize = 256;

/// Events delivered from the system D-Bus monitor into the `calloop` event loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemBusEvent {
    Battery(Option<BatteryReading>),
    Locked(bool),
    PowerProfiles(PowerProfilesStatus),
    Wifi(WifiStatus),
    WifiError(Option<WifiErrorKind>),
    Bluetooth(BluetoothStatus),
    BluetoothError(Option<BluetoothErrorKind>),
}

/// Commands dispatched from `calloop` to the system D-Bus worker (same single connection).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemBusCommand {
    /// Sets `net.hadess.PowerProfiles.ActiveProfile`.
    SetPowerProfile(PowerProfileKind),
    /// `org.freedesktop.login1.Manager.Suspend(false)`.
    Suspend,
    /// `org.freedesktop.login1.Manager.Reboot(false)`.
    Reboot,
    /// `org.freedesktop.login1.Manager.PowerOff(false)`.
    PowerOff,
    /// Toggles `org.freedesktop.NetworkManager.WirelessEnabled`.
    WifiSetEnabled(bool),
    /// Triggers `Device.Wireless.RequestScan({})` (only called when opening `evoker:quick`).
    WifiScan { device_path: String },
    /// Connects to an already saved NetworkManager Wi-Fi connection.
    WifiConnect {
        conn_path: String,
        device_path: String,
        ap_path: String,
    },
    /// Disconnects an active NetworkManager connection.
    WifiDisconnect { active_conn_path: String },
    /// Toggles `org.bluez.Adapter1.Powered`.
    BluetoothSetPowered { adapter_path: String, powered: bool },
    /// Connects an already paired BlueZ device (bounded timeout).
    BluetoothConnect { device_path: String },
    /// Disconnects a BlueZ device (bounded timeout).
    BluetoothDisconnect { device_path: String },
}

impl SystemBusCommand {
    /// logind `Manager` method name for power actions (`None` for non-logind commands).
    #[must_use]
    pub const fn logind_method(&self) -> Option<&'static str> {
        match self {
            Self::Suspend => Some("Suspend"),
            Self::Reboot => Some("Reboot"),
            Self::PowerOff => Some("PowerOff"),
            Self::SetPowerProfile(_)
            | Self::WifiSetEnabled(_)
            | Self::WifiScan { .. }
            | Self::WifiConnect { .. }
            | Self::WifiDisconnect { .. }
            | Self::BluetoothSetPowered { .. }
            | Self::BluetoothConnect { .. }
            | Self::BluetoothDisconnect { .. } => None,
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

struct ShutdownQueueState {
    pending: VecDeque<SystemBusCommand>,
    waker: Option<Waker>,
}

struct ShutdownSignal {
    stopped: AtomicBool,
    closed: AtomicBool,
    state: Mutex<ShutdownQueueState>,
    shutdown_waker: Mutex<Option<Waker>>,
}

impl ShutdownSignal {
    fn new() -> Self {
        Self {
            stopped: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            state: Mutex::new(ShutdownQueueState {
                pending: VecDeque::new(),
                waker: None,
            }),
            shutdown_waker: Mutex::new(None),
        }
    }

    /// Marks the worker as gone so later [`Self::push`] calls report failure.
    fn mark_closed(&self) {
        self.closed.store(true, Ordering::Release);
    }

    fn register_shutdown(&self, waker: &Waker) {
        if let Ok(mut slot) = self.shutdown_waker.lock() {
            match slot.as_mut() {
                Some(existing) => existing.clone_from(waker),
                None => *slot = Some(waker.clone()),
            }
        }
    }

    /// Enqueues `cmd`; returns `false` when the worker already exited or is shutting down.
    fn push(&self, cmd: SystemBusCommand) -> bool {
        if self.is_stopped() || self.closed.load(Ordering::Acquire) {
            return false;
        }
        let outcome = self.state.lock().ok().and_then(|mut state| {
            if self.is_stopped() || self.closed.load(Ordering::Acquire) {
                return None;
            }
            state.pending.push_back(cmd);
            Some(state.waker.take())
        });
        let Some(waker) = outcome else {
            return false;
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        true
    }

    #[cfg(test)]
    fn pop(&self) -> Option<SystemBusCommand> {
        self.state
            .lock()
            .ok()
            .and_then(|mut s| s.pending.pop_front())
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn poll_pop(&self, waker: &Waker) -> Poll<Option<SystemBusCommand>> {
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

    fn trigger(&self) {
        self.stopped.store(true, Ordering::Release);
        let shutdown_waker = self
            .shutdown_waker
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        if let Some(waker) = shutdown_waker {
            waker.wake();
        }
        let waker = self.state.lock().ok().and_then(|mut s| s.waker.take());
        if let Some(waker) = waker {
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
            let shutdown_sig = Arc::clone(&worker_shutdown);
            zbus::block_on(race_shutdown(
                shutdown_sig,
                run_system_bus(tx, worker_shutdown),
            ));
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
    last_wifi: Option<WifiStatus>,
    last_bluetooth: Option<BluetoothStatus>,
}

impl<'a> EventEmitter<'a> {
    fn new(tx: &'a Sender<SystemBusEvent>) -> Self {
        Self {
            tx,
            last_battery: None,
            last_locked: None,
            last_profiles: None,
            last_wifi: None,
            last_bluetooth: None,
        }
    }

    fn power_profiles(&mut self, status: PowerProfilesStatus) -> bool {
        if self.last_profiles == Some(status) {
            return true;
        }
        self.last_profiles = Some(status);
        self.tx.send(SystemBusEvent::PowerProfiles(status)).is_ok()
    }

    fn wifi(&mut self, status: WifiStatus) -> bool {
        if self.last_wifi.as_ref() == Some(&status) {
            return true;
        }
        self.last_wifi = Some(status.clone());
        self.tx.send(SystemBusEvent::Wifi(status)).is_ok()
    }

    fn wifi_error(&self, err: Option<WifiErrorKind>) -> bool {
        self.tx.send(SystemBusEvent::WifiError(err)).is_ok()
    }

    fn bluetooth(&mut self, status: BluetoothStatus) -> bool {
        if self.last_bluetooth.as_ref() == Some(&status) {
            return true;
        }
        self.last_bluetooth = Some(status.clone());
        self.tx.send(SystemBusEvent::Bluetooth(status)).is_ok()
    }

    fn bluetooth_error(&self, err: Option<BluetoothErrorKind>) -> bool {
        self.tx.send(SystemBusEvent::BluetoothError(err)).is_ok()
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

async fn race_shutdown(shutdown: Arc<ShutdownSignal>, fut: impl std::future::Future<Output = ()>) {
    let mut fut = std::pin::pin!(fut);
    poll_fn(|cx| {
        if shutdown.is_stopped() {
            return Poll::Ready(());
        }
        shutdown.register_shutdown(cx.waker());
        if shutdown.is_stopped() {
            return Poll::Ready(());
        }
        match std::future::Future::poll(fut.as_mut(), cx) {
            Poll::Ready(()) => Poll::Ready(()),
            Poll::Pending => {
                shutdown.register_shutdown(cx.waker());
                if shutdown.is_stopped() {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            }
        }
    })
    .await;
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

    let conn = match zbus::connection::Builder::system()
        .method_timeout(SYSTEM_DBUS_METHOD_TIMEOUT)
        .max_queued(SYSTEM_DBUS_MAX_QUEUED)
        .build()
        .await
    {
        Ok(conn) => conn,
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("system D-Bus unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            let _ = emitter.locked(false);
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
            let _ = emitter.wifi(WifiStatus::Absent);
            let _ = emitter.bluetooth(BluetoothStatus::Absent);
            return;
        }
    };

    if shutdown.is_stopped() {
        return;
    }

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
        let props_ok = add_props_rule(dbus, POWER_PROFILES_PATH, POWER_PROFILES_IFACE).await;
        let owner_ok = add_name_owner_rule(dbus, POWER_PROFILES_DEST).await;
        profiles_active = props_ok || owner_ok;
    }
    match profiles_proxy.as_ref() {
        Some(proxy) => {
            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned).await;
        }
        None => {
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
        }
    }

    // NetworkManager (optional Wi-Fi): same connection, zero polling (`RequestScan` only on demand).
    let mut nm_active = false;
    if let Some(ref dbus) = dbus_proxy {
        nm_active = add_name_owner_rule(dbus, NM_DEST).await;
        let _ = add_props_rule(dbus, NM_PATH, NM_IFACE).await;
        let _ = add_props_iface_rule(dbus, NM_WIRELESS_IFACE).await;
        let _ = add_props_iface_rule(dbus, NM_DEVICE_IFACE).await;
        let _ = add_signal_rule(dbus, NM_WIRELESS_IFACE, "AccessPointAdded").await;
        let _ = add_signal_rule(dbus, NM_WIRELESS_IFACE, "AccessPointRemoved").await;
    }
    let initial_wifi = network_manager::read_wifi_status(&conn).await;
    let _ = emitter.wifi(initial_wifi);

    // BlueZ (optional Bluetooth): same connection, `ObjectManager` + `PropertiesChanged`, zero polling.
    let mut bt_model = BluetoothModel::default();
    let mut bt_active = false;
    if let Some(ref dbus) = dbus_proxy {
        bt_active = add_name_owner_rule(dbus, BLUEZ_DEST).await;
        let _ = add_object_manager_rule(dbus, BLUEZ_ROOT_PATH, "InterfacesAdded").await;
        let _ = add_object_manager_rule(dbus, BLUEZ_ROOT_PATH, "InterfacesRemoved").await;
        let _ = add_props_iface_rule(dbus, BLUEZ_ADAPTER_IFACE).await;
        let _ = add_props_iface_rule(dbus, BLUEZ_DEVICE_IFACE).await;
    }
    let _ = bluez::load_initial_bluez(&conn, &mut bt_model).await;
    let _ = emitter.bluetooth(bt_model.to_status());

    // Create the single message stream right before entering the poll loop so startup D-Bus
    // replies cannot fill `max_queued` and stall zbus's socket reader.
    let mut stream = MessageStream::from(&conn);
    let mut buffered_signals: VecDeque<zbus::Message> = VecDeque::new();

    loop {
        let item = match next_event(&mut stream, &mut buffered_signals, shutdown).await {
            BusItem::Shutdown => break,
            BusItem::Command(cmd) => {
                await_draining(
                    run_command(
                        &conn,
                        profiles_proxy.as_ref(),
                        &mut emitter,
                        &mut profiles_warned,
                        &tx,
                        cmd,
                    ),
                    &mut stream,
                    &mut buffered_signals,
                )
                .await;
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
        if header.interface().is_some_and(|i| i.as_str() == DBUS_IFACE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "NameOwnerChanged")
        {
            if let Ok((name, _old, new_owner)) =
                msg.body().deserialize::<(String, String, String)>()
            {
                if profiles_active
                    && name == POWER_PROFILES_DEST
                    && let Some(proxy) = profiles_proxy.as_ref()
                {
                    if new_owner.is_empty() {
                        if !emitter.power_profiles(PowerProfilesStatus::Absent) {
                            break;
                        }
                    } else {
                        await_draining(
                            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await;
                    }
                } else if nm_active && name == NM_DEST {
                    let status = if new_owner.is_empty() {
                        WifiStatus::Absent
                    } else {
                        await_draining(
                            network_manager::read_wifi_status(&conn),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await
                    };
                    if !emitter.wifi(status) {
                        break;
                    }
                } else if bt_active && name == BLUEZ_DEST {
                    if new_owner.is_empty() {
                        bt_model.clear();
                    } else {
                        let _ = await_draining(
                            bluez::load_initial_bluez(&conn, &mut bt_model),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await;
                    }
                    if !emitter.bluetooth(bt_model.to_status()) {
                        break;
                    }
                }
            }
            continue;
        }
        if nm_active
            && header
                .interface()
                .is_some_and(|i| i.as_str() == NM_WIRELESS_IFACE)
            && header.member().is_some_and(|m| {
                m.as_str() == "AccessPointAdded" || m.as_str() == "AccessPointRemoved"
            })
        {
            let status = await_draining(
                network_manager::read_wifi_status(&conn),
                &mut stream,
                &mut buffered_signals,
            )
            .await;
            if !emitter.wifi(status) {
                break;
            }
            continue;
        }
        if bt_active
            && header
                .interface()
                .is_some_and(|i| i.as_str() == OBJECT_MANAGER_IFACE)
        {
            let member = header.member().map(|m| m.as_str().to_owned());
            if member.as_deref() == Some("InterfacesAdded") {
                if let Ok((path, ifaces)) = msg.body().deserialize::<(
                    OwnedObjectPath,
                    HashMap<String, HashMap<String, OwnedVariant>>,
                )>() {
                    bt_model.apply_interfaces_added_map(path.as_str(), &ifaces);
                    if !emitter.bluetooth(bt_model.to_status()) {
                        break;
                    }
                }
            } else if member.as_deref() == Some("InterfacesRemoved")
                && let Ok((path, ifaces)) =
                    msg.body().deserialize::<(OwnedObjectPath, Vec<String>)>()
                && bt_model.apply_interfaces_removed(path.as_str(), &ifaces)
                && !emitter.bluetooth(bt_model.to_status())
            {
                break;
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
            await_draining(
                refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned),
                &mut stream,
                &mut buffered_signals,
            )
            .await;
        } else if nm_active
            && ((path == NM_PATH && iface == NM_IFACE)
                || iface == NM_WIRELESS_IFACE
                || iface == NM_DEVICE_IFACE)
        {
            let status = await_draining(
                network_manager::read_wifi_status(&conn),
                &mut stream,
                &mut buffered_signals,
            )
            .await;
            if !emitter.wifi(status) {
                break;
            }
        } else if bt_active && (iface == BLUEZ_ADAPTER_IFACE || iface == BLUEZ_DEVICE_IFACE) {
            if bt_model.apply_properties_changed(&path, &iface, &changed)
                && !emitter.bluetooth(bt_model.to_status())
            {
                break;
            }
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

async fn next_event(
    stream: &mut MessageStream,
    buffered: &mut VecDeque<zbus::Message>,
    control: &ShutdownSignal,
) -> BusItem {
    poll_fn(|cx| {
        match control.poll_pop(cx.waker()) {
            Poll::Ready(Some(cmd)) => return Poll::Ready(BusItem::Command(cmd)),
            Poll::Ready(None) => return Poll::Ready(BusItem::Shutdown),
            Poll::Pending => {}
        }
        if let Some(msg) = buffered.pop_front() {
            return Poll::Ready(BusItem::Message(Ok(msg)));
        }
        match Pin::new(&mut *stream).poll_next(cx) {
            Poll::Ready(Some(item)) => Poll::Ready(BusItem::Message(item)),
            Poll::Ready(None) => Poll::Ready(BusItem::Shutdown),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Polls `fut` to completion while continuously draining `stream` so D-Bus method replies
/// and incoming signals can never fill `max_queued` and deadlock `zbus`'s socket reader.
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
                        if buffered.len() >= BUFFERED_SIGNAL_CAP {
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

async fn run_command(
    conn: &Connection,
    profiles: Option<&Proxy<'_>>,
    emitter: &mut EventEmitter<'_>,
    profiles_warned: &mut bool,
    tx: &Sender<SystemBusEvent>,
    cmd: SystemBusCommand,
) {
    let cmd_dbg = format!("{cmd:?}");
    let result: Result<(), String> = match cmd {
        SystemBusCommand::SetPowerProfile(kind) => match profiles {
            Some(proxy) => {
                let res = proxy
                    .set_property("ActiveProfile", profile_dbus_name(kind))
                    .await
                    .map_err(|e| e.to_string());
                if res.is_ok() {
                    refresh_power_profiles(proxy, emitter, profiles_warned).await;
                }
                res
            }
            None => Err("power-profiles-daemon proxy unavailable".to_owned()),
        },
        SystemBusCommand::Suspend | SystemBusCommand::Reboot | SystemBusCommand::PowerOff => {
            match cmd.logind_method() {
                Some(method) => call_logind(conn, method).await,
                None => Ok(()),
            }
        }
        SystemBusCommand::WifiSetEnabled(enabled) => {
            match network_manager::set_wifi_enabled(conn, enabled).await {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiScan { device_path } => {
            match network_manager::request_wifi_scan(conn, &device_path).await {
                Ok(()) => Ok(()),
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiConnect {
            conn_path,
            device_path,
            ap_path,
        } => {
            match network_manager::activate_saved_connection(
                conn,
                &conn_path,
                &device_path,
                &ap_path,
            )
            .await
            {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiDisconnect { active_conn_path } => {
            match network_manager::deactivate_connection(conn, &active_conn_path).await {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::BluetoothSetPowered {
            adapter_path,
            powered,
        } => match bluez::set_adapter_powered(conn, &adapter_path, powered).await {
            Ok(()) => {
                let _ = emitter.bluetooth_error(None);
                Ok(())
            }
            Err(err) => {
                let label = format!("{err:?}");
                let _ = emitter.bluetooth_error(Some(err));
                Err(label)
            }
        },
        SystemBusCommand::BluetoothConnect { device_path } => {
            let _ = emitter.bluetooth_error(None);
            let tx_clone = tx.clone();
            bluez::run_device_action_with_timeout(conn.clone(), device_path, true, move |res| {
                if let Err(err) = res {
                    let _ = writeln!(
                        io::stderr(),
                        "{}: warning: Bluetooth connect failed: {err:?}",
                        evoker_core::APP_ID
                    );
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(Some(err)));
                } else {
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(None));
                }
            });
            Ok(())
        }
        SystemBusCommand::BluetoothDisconnect { device_path } => {
            let _ = emitter.bluetooth_error(None);
            let tx_clone = tx.clone();
            bluez::run_device_action_with_timeout(conn.clone(), device_path, false, move |res| {
                if let Err(err) = res {
                    let _ = writeln!(
                        io::stderr(),
                        "{}: warning: Bluetooth disconnect failed: {err:?}",
                        evoker_core::APP_ID
                    );
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(Some(err)));
                } else {
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(None));
                }
            });
            Ok(())
        }
    };
    if let Err(err) = result {
        let _ = writeln!(
            io::stderr(),
            "{}: warning: system D-Bus command {cmd_dbg} failed: {err}",
            evoker_core::APP_ID
        );
    }
}

async fn call_logind(conn: &Connection, method: &str) -> Result<(), String> {
    let manager = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(LOGIND_PATH)
        .interface(LOGIND_MANAGER_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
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

async fn add_props_iface_rule(dbus: &DBusProxy<'_>, arg0: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_PROPS_IFACE)
        .member("PropertiesChanged")
        .add_arg(arg0)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

async fn add_signal_rule(dbus: &DBusProxy<'_>, iface: &str, member: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

async fn add_object_manager_rule(dbus: &DBusProxy<'_>, path: &str, member: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(OBJECT_MANAGER_IFACE)
        .member(member)
        .path(path)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

async fn read_initial_upower(conn: &Connection) -> zbus::Result<UpowerDeviceState> {
    let proxy = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(UPOWER_DEST)
        .path(UPOWER_DISPLAY_PATH)
        .interface(UPOWER_DEVICE_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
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
    let manager = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(LOGIND_PATH)
        .interface(LOGIND_MANAGER_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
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
    let proxy = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(session_path)
        .interface(LOGIND_SESSION_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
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
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Poll, Wake, Waker};

    use calloop::channel;
    use evoker_core::ipc::PowerProfileKind;
    use zbus::OwnedVariant;

    use super::{
        EventEmitter, PowerProfilesStatus, ProfileSet, ShutdownSignal, SystemBusCommand,
        SystemBusEvent, UPOWER_TYPE_BATTERY, UpowerDeviceState,
    };

    struct CountingWaker(AtomicUsize);

    impl Wake for CountingWaker {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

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
    fn shutdown_signal_wakes_registered_waker_on_command_and_trigger() {
        let signal = ShutdownSignal::new();
        let counter = Arc::new(CountingWaker(AtomicUsize::new(0)));
        let waker = Waker::from(Arc::clone(&counter));

        assert_eq!(signal.poll_pop(&waker), Poll::Pending);
        assert_eq!(counter.0.load(Ordering::SeqCst), 0);

        assert!(signal.push(SystemBusCommand::SetPowerProfile(
            PowerProfileKind::Performance
        )));
        assert_eq!(counter.0.load(Ordering::SeqCst), 1);
        assert_eq!(
            signal.poll_pop(&waker),
            Poll::Ready(Some(SystemBusCommand::SetPowerProfile(
                PowerProfileKind::Performance
            )))
        );

        assert_eq!(signal.poll_pop(&waker), Poll::Pending);
        signal.trigger();
        assert_eq!(counter.0.load(Ordering::SeqCst), 2);
        assert_eq!(signal.poll_pop(&waker), Poll::Ready(None));
    }

    #[test]
    fn upower_property_changes_and_power_profile_updates_emit_events() {
        let (tx, rx) = channel::channel();
        let mut emitter = EventEmitter::new(&tx);

        let mut upower = UpowerDeviceState {
            is_present: true,
            device_type: UPOWER_TYPE_BATTERY,
            percentage: 44.0,
            state: 2, // discharging
        };
        assert!(emitter.battery(upower.reading()));

        let mut changed = HashMap::new();
        changed.insert("Percentage".to_owned(), OwnedVariant::from(55.0_f64));
        changed.insert("State".to_owned(), OwnedVariant::from(1_u32)); // charging
        assert!(upower.apply_changes(&changed));
        assert!(emitter.battery(upower.reading()));
        // Duplicate reading is suppressed by EventEmitter.
        assert!(emitter.battery(upower.reading()));

        let available = ProfileSet::from_names(["power-saver", "balanced", "performance"]);
        assert!(emitter.power_profiles(PowerProfilesStatus::Present {
            active: PowerProfileKind::Balanced,
            available,
        }));
        assert!(emitter.power_profiles(PowerProfilesStatus::Present {
            active: PowerProfileKind::Performance,
            available,
        }));
        // Duplicate profile status is suppressed.
        assert!(emitter.power_profiles(PowerProfilesStatus::Present {
            active: PowerProfileKind::Performance,
            available,
        }));

        let first_bat = rx.try_recv().ok();
        let second_bat = rx.try_recv().ok();
        let first_prof = rx.try_recv().ok();
        let second_prof = rx.try_recv().ok();
        assert!(rx.try_recv().is_err());

        assert!(matches!(first_bat, Some(SystemBusEvent::Battery(Some(b))) if b.percent == 44));
        assert!(matches!(
            second_bat,
            Some(SystemBusEvent::Battery(Some(b))) if b.percent == 55 && b.charging
        ));
        assert_eq!(
            first_prof,
            Some(SystemBusEvent::PowerProfiles(
                PowerProfilesStatus::Present {
                    active: PowerProfileKind::Balanced,
                    available,
                }
            ))
        );
        assert_eq!(
            second_prof,
            Some(SystemBusEvent::PowerProfiles(
                PowerProfilesStatus::Present {
                    active: PowerProfileKind::Performance,
                    available,
                }
            ))
        );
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
