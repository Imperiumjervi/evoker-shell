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

mod helpers;
mod runtime;
use self::helpers::*;
use self::runtime::*;

#[cfg(test)]
mod tests;
