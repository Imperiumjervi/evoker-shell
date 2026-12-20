//! Pure `org.bluez` Bluetooth state (`ObjectManager`, `Adapter1.Powered`, `Device1`),
//! event-driven model (zero polling), and async D-Bus helpers over the shared system `zbus`
//! connection.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use zbus::proxy::CacheProperties;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy};

use super::network_manager::is_polkit_permission_error;

/// Well-known bus name of BlueZ.
pub const BLUEZ_DEST: &str = "org.bluez";
/// Root object path exposing `org.freedesktop.DBus.ObjectManager`.
pub const BLUEZ_ROOT_PATH: &str = "/";
/// Standard D-Bus ObjectManager interface.
pub const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
/// BlueZ adapter interface (`Powered`).
pub const BLUEZ_ADAPTER_IFACE: &str = "org.bluez.Adapter1";
/// BlueZ device interface (`Paired`, `Connected`, `Alias`, `Name`, `Icon`).
pub const BLUEZ_DEVICE_IFACE: &str = "org.bluez.Device1";

/// Bounded timeout for user-initiated `Device1.Connect` / `Device1.Disconnect`.
pub const BLUEZ_ACTION_TIMEOUT: Duration = Duration::from_secs(10);

/// Maximum number of paired devices exposed to the Quick Panel.
pub const BLUEZ_MAX_VISIBLE_DEVICES: usize = 12;

/// Error surfaced by a user-initiated BlueZ action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BluetoothErrorKind {
    /// Polkit / D-Bus rejected the action.
    PermissionDenied,
    /// `Connect` or `Disconnect` exceeded [`BLUEZ_ACTION_TIMEOUT`].
    Timeout,
    /// Connection refused or other BlueZ failure.
    Failed(String),
}

impl BluetoothErrorKind {
    /// Short Spanish UI label for the Quick Panel status banner.
    #[must_use]
    pub const fn display_label(&self) -> &'static str {
        match self {
            Self::PermissionDenied => "SIN PERMISO",
            Self::Timeout => "TIEMPO AGOTADO",
            Self::Failed(_) => "ERROR CONEXIÓN",
        }
    }

    /// Classifies a D-Bus error string into `PermissionDenied` or `Failed`.
    #[must_use]
    pub fn from_dbus_error(err: &str) -> Self {
        if is_polkit_permission_error(err) {
            Self::PermissionDenied
        } else {
            Self::Failed(err.to_owned())
        }
    }
}

/// One BlueZ device tracked from `ObjectManager` / `PropertiesChanged`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub path: String,
    pub name: String,
    pub icon: Option<String>,
    pub paired: bool,
    pub connected: bool,
}

/// Live snapshot of the primary Bluetooth adapter and its **paired** devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothSnapshot {
    pub adapter_path: String,
    pub powered: bool,
    pub devices: Vec<BluetoothDevice>,
}

/// Live status delivered from the system bus worker.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BluetoothStatus {
    /// No reading received yet.
    #[default]
    Unknown,
    /// BlueZ is absent or no adapter is present (section hidden).
    Absent,
    /// BlueZ and at least one adapter are present.
    Present(BluetoothSnapshot),
}

/// Pure event-driven model of BlueZ managed objects (adapters + devices).
#[derive(Debug, Default, Clone)]
pub struct BluetoothModel {
    adapters: BTreeMap<String, bool>,
    devices: BTreeMap<String, BluetoothDevice>,
}

impl BluetoothModel {
    /// Replaces the full model from an initial `GetManagedObjects` reply.
    pub fn reset_from_managed_objects(
        &mut self,
        objects: &HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>,
    ) {
        self.adapters.clear();
        self.devices.clear();
        for (path, ifaces) in objects {
            self.apply_interfaces_added_map(path.as_str(), ifaces);
        }
    }

    /// Clears all adapters and devices (e.g. when `org.bluez` loses its bus owner).
    pub fn clear(&mut self) {
        self.adapters.clear();
        self.devices.clear();
    }

    /// Applies an `ObjectManager.InterfacesAdded` signal.
    pub fn apply_interfaces_added_map(
        &mut self,
        path: &str,
        ifaces: &HashMap<String, HashMap<String, OwnedVariant>>,
    ) {
        if let Some(props) = ifaces.get(BLUEZ_ADAPTER_IFACE) {
            let powered = props
                .get("Powered")
                .and_then(|v| bool::try_from(v).ok())
                .unwrap_or(false);
            self.adapters.insert(path.to_owned(), powered);
        }
        if let Some(props) = ifaces.get(BLUEZ_DEVICE_IFACE) {
            let device = parse_device_props(path, props);
            self.devices.insert(path.to_owned(), device);
        }
    }

    /// Applies an `ObjectManager.InterfacesRemoved` signal.
    pub fn apply_interfaces_removed(&mut self, path: &str, ifaces: &[String]) -> bool {
        let mut changed = false;
        for iface in ifaces {
            if (iface == BLUEZ_ADAPTER_IFACE && self.adapters.remove(path).is_some())
                || (iface == BLUEZ_DEVICE_IFACE && self.devices.remove(path).is_some())
            {
                changed = true;
            }
        }
        changed
    }

    /// Applies a `PropertiesChanged` signal for an adapter or device.
    pub fn apply_properties_changed(
        &mut self,
        path: &str,
        iface: &str,
        changed: &HashMap<String, OwnedVariant>,
    ) -> bool {
        if iface == BLUEZ_ADAPTER_IFACE {
            if let Some(val) = changed.get("Powered")
                && let Ok(powered) = bool::try_from(val)
            {
                let prev = self.adapters.insert(path.to_owned(), powered);
                return prev != Some(powered);
            }
            return false;
        }
        if iface == BLUEZ_DEVICE_IFACE {
            let entry = self
                .devices
                .entry(path.to_owned())
                .or_insert_with(|| BluetoothDevice {
                    path: path.to_owned(),
                    name: fallback_device_name(path),
                    icon: None,
                    paired: false,
                    connected: false,
                });
            let mut touched = false;
            if let Some(val) = changed.get("Paired")
                && let Ok(paired) = bool::try_from(val)
                && entry.paired != paired
            {
                entry.paired = paired;
                touched = true;
            }
            if let Some(val) = changed.get("Connected")
                && let Ok(connected) = bool::try_from(val)
                && entry.connected != connected
            {
                entry.connected = connected;
                touched = true;
            }
            if let Some(alias) = changed
                .get("Alias")
                .and_then(variant_to_nonempty_string)
                .or_else(|| changed.get("Name").and_then(variant_to_nonempty_string))
                && entry.name != alias
            {
                entry.name = alias;
                touched = true;
            }
            if let Some(icon) = changed.get("Icon").and_then(variant_to_nonempty_string)
                && entry.icon.as_deref() != Some(icon.as_str())
            {
                entry.icon = Some(icon);
                touched = true;
            }
            return touched;
        }
        false
    }

    /// Inserts or updates a simulated adapter (for pure unit tests).
    #[cfg(test)]
    pub fn upsert_adapter(&mut self, path: &str, powered: bool) {
        self.adapters.insert(path.to_owned(), powered);
    }

    /// Inserts or updates a simulated device (for pure unit tests).
    #[cfg(test)]
    pub fn upsert_device(&mut self, device: BluetoothDevice) {
        self.devices.insert(device.path.clone(), device);
    }

    /// Projects the current model into a [`BluetoothStatus`] (paired devices only).
    #[must_use]
    pub fn to_status(&self) -> BluetoothStatus {
        let Some((adapter_path, &powered)) = self.adapters.iter().next() else {
            return BluetoothStatus::Absent;
        };

        let prefix = format!("{adapter_path}/");
        let mut devices: Vec<BluetoothDevice> = self
            .devices
            .values()
            .filter(|d| d.paired && d.path.starts_with(&prefix))
            .cloned()
            .collect();
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.path.cmp(&b.path))
        });
        devices.truncate(BLUEZ_MAX_VISIBLE_DEVICES);

        BluetoothStatus::Present(BluetoothSnapshot {
            adapter_path: adapter_path.clone(),
            powered,
            devices,
        })
    }
}

/// Cached Bluetooth state held in `WaylandState`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct BluetoothState {
    status: BluetoothStatus,
    last_error: Option<BluetoothErrorKind>,
}

impl BluetoothState {
    /// Replaces the live status; returns `true` when it changed.
    pub fn update(&mut self, status: BluetoothStatus) -> bool {
        if self.status == status {
            return false;
        }
        if matches!(status, BluetoothStatus::Absent) {
            self.last_error = None;
        }
        self.status = status;
        true
    }

    /// Records or clears the latest action error.
    pub fn set_error(&mut self, error: Option<BluetoothErrorKind>) -> bool {
        if self.last_error == error {
            return false;
        }
        self.last_error = error;
        true
    }

    #[cfg(test)]
    #[must_use]
    pub const fn is_present(&self) -> bool {
        matches!(self.status, BluetoothStatus::Present(_))
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<&BluetoothSnapshot> {
        match &self.status {
            BluetoothStatus::Present(snap) => Some(snap),
            _ => None,
        }
    }

    #[must_use]
    pub fn error_label(&self) -> Option<&'static str> {
        self.last_error
            .as_ref()
            .map(BluetoothErrorKind::display_label)
    }
}

fn parse_device_props(path: &str, props: &HashMap<String, OwnedVariant>) -> BluetoothDevice {
    let name = props
        .get("Alias")
        .and_then(variant_to_nonempty_string)
        .or_else(|| props.get("Name").and_then(variant_to_nonempty_string))
        .unwrap_or_else(|| fallback_device_name(path));
    let icon = props.get("Icon").and_then(variant_to_nonempty_string);
    let paired = props
        .get("Paired")
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false);
    let connected = props
        .get("Connected")
        .and_then(|v| bool::try_from(v).ok())
        .unwrap_or(false);
    BluetoothDevice {
        path: path.to_owned(),
        name,
        icon,
        paired,
        connected,
    }
}

fn variant_to_nonempty_string(var: &OwnedVariant) -> Option<String> {
    let raw = var.downcast_ref::<&str>().ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn fallback_device_name(path: &str) -> String {
    path.rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Dispositivo")
        .to_owned()
}

/// Calls `org.freedesktop.DBus.ObjectManager.GetManagedObjects` on `org.bluez`.
pub async fn load_initial_bluez(conn: &Connection, model: &mut BluetoothModel) -> bool {
    let Ok(proxy) = build_proxy(conn, BLUEZ_ROOT_PATH, OBJECT_MANAGER_IFACE).await else {
        model.clear();
        return false;
    };
    let Ok(reply) = proxy.call_method("GetManagedObjects", &()).await else {
        model.clear();
        return false;
    };
    let Ok(objects) = reply
        .body()
        .deserialize::<HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>>()
    else {
        model.clear();
        return false;
    };
    model.reset_from_managed_objects(&objects);
    true
}

/// Toggles `org.bluez.Adapter1.Powered` on `adapter_path`.
pub async fn set_adapter_powered(
    conn: &Connection,
    adapter_path: &str,
    powered: bool,
) -> Result<(), BluetoothErrorKind> {
    let proxy = build_proxy(conn, adapter_path, BLUEZ_ADAPTER_IFACE)
        .await
        .map_err(|e| BluetoothErrorKind::from_dbus_error(&e.to_string()))?;
    proxy
        .set_property("Powered", powered)
        .await
        .map_err(|e| BluetoothErrorKind::from_dbus_error(&e.to_string()))
}

/// Runs `Device1.Connect` or `Device1.Disconnect` on the shared system `Connection` with a strict
/// [`BLUEZ_ACTION_TIMEOUT`] without stalling the main system bus signal loop.
pub fn run_device_action_with_timeout(
    conn: Connection,
    device_path: String,
    connect: bool,
    on_done: impl FnOnce(Result<(), BluetoothErrorKind>) + Send + 'static,
) {
    let method = if connect { "Connect" } else { "Disconnect" };
    let _ = thread::Builder::new()
        .name("evoker-bt-op".to_owned())
        .spawn(move || {
            let (tx, rx) = mpsc::channel();
            let conn_clone = conn.clone();
            let path_clone = device_path.clone();
            let _ = thread::Builder::new()
                .name("evoker-bt-call".to_owned())
                .spawn(move || {
                    let res = zbus::block_on(async move {
                        let proxy = build_proxy(&conn_clone, &path_clone, BLUEZ_DEVICE_IFACE)
                            .await
                            .map_err(|e| BluetoothErrorKind::from_dbus_error(&e.to_string()))?;
                        proxy
                            .call_method(method, &())
                            .await
                            .map(|_| ())
                            .map_err(|e| BluetoothErrorKind::from_dbus_error(&e.to_string()))
                    });
                    let _ = tx.send(res);
                });

            let outcome = match rx.recv_timeout(BLUEZ_ACTION_TIMEOUT) {
                Ok(res) => res,
                Err(_) => Err(BluetoothErrorKind::Timeout),
            };
            on_done(outcome);
        });
}

async fn build_proxy<'a>(
    conn: &Connection,
    path: &'a str,
    iface: &'a str,
) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::<Proxy<'a>>::new(conn)
        .destination(BLUEZ_DEST)
        .path(path)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

#[cfg(test)]
mod tests {
    use super::{
        BLUEZ_DEVICE_IFACE, BluetoothDevice, BluetoothErrorKind, BluetoothModel, BluetoothState,
        BluetoothStatus,
    };

    fn sample_device(path: &str, name: &str, paired: bool, connected: bool) -> BluetoothDevice {
        BluetoothDevice {
            path: path.to_owned(),
            name: name.to_owned(),
            icon: Some("audio-headset".to_owned()),
            paired,
            connected,
        }
    }

    #[test]
    fn model_filters_only_paired_devices_and_handles_adapter_off_and_removal() {
        let mut model = BluetoothModel::default();
        assert_eq!(model.to_status(), BluetoothStatus::Absent);

        // Adapter powered off with paired + unpaired devices.
        model.upsert_adapter("/org/bluez/hci0", false);
        model.upsert_device(sample_device(
            "/org/bluez/hci0/dev_AA",
            "Headphones",
            true,
            false,
        ));
        model.upsert_device(sample_device(
            "/org/bluez/hci0/dev_BB",
            "Stranger Phone",
            false,
            false,
        ));
        model.upsert_device(sample_device(
            "/org/bluez/hci0/dev_CC",
            "Keyboard",
            true,
            true,
        ));

        let status = model.to_status();
        let BluetoothStatus::Present(snap) = status else {
            panic!("expected Present status");
        };
        assert!(!snap.powered);
        // Only paired devices are included, connected first.
        assert_eq!(snap.devices.len(), 2);
        assert_eq!(snap.devices[0].name, "Keyboard");
        assert!(snap.devices[0].connected);
        assert_eq!(snap.devices[1].name, "Headphones");

        // Device disappears via InterfacesRemoved.
        assert!(
            model.apply_interfaces_removed(
                "/org/bluez/hci0/dev_CC",
                &[BLUEZ_DEVICE_IFACE.to_owned()],
            )
        );
        let BluetoothStatus::Present(after_remove) = model.to_status() else {
            panic!("expected Present status");
        };
        assert_eq!(after_remove.devices.len(), 1);
        assert_eq!(after_remove.devices[0].name, "Headphones");

        // Daemon disappears -> Absent.
        model.clear();
        assert_eq!(model.to_status(), BluetoothStatus::Absent);
    }

    #[test]
    fn bluetooth_errors_map_permission_timeout_and_connection_rejected() {
        let perm = BluetoothErrorKind::from_dbus_error(
            "org.freedesktop.DBus.Error.AccessDenied: Not authorized",
        );
        assert_eq!(perm, BluetoothErrorKind::PermissionDenied);
        assert_eq!(perm.display_label(), "SIN PERMISO");

        assert_eq!(
            BluetoothErrorKind::Timeout.display_label(),
            "TIEMPO AGOTADO"
        );

        let rejected =
            BluetoothErrorKind::from_dbus_error("org.bluez.Error.Failed: br-connection-refused");
        assert!(matches!(rejected, BluetoothErrorKind::Failed(_)));
        assert_eq!(rejected.display_label(), "ERROR CONEXIÓN");

        let mut state = BluetoothState::default();
        assert!(!state.is_present());
        assert!(state.set_error(Some(rejected)));
        assert_eq!(state.error_label(), Some("ERROR CONEXIÓN"));
        assert!(state.update(BluetoothStatus::Absent));
        assert_eq!(state.error_label(), None);
    }
}
