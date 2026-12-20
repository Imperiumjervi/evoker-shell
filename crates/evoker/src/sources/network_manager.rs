//! Pure `org.freedesktop.NetworkManager` Wi-Fi state, SSID decoding, polkit error classification,
//! scan debouncing, and async D-Bus helpers over the shared system `zbus` connection.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zbus::proxy::CacheProperties;
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy, Variant};

/// Well-known bus name of NetworkManager.
pub const NM_DEST: &str = "org.freedesktop.NetworkManager";
/// Root object path of NetworkManager.
pub const NM_PATH: &str = "/org/freedesktop/NetworkManager";
/// Root interface of NetworkManager.
pub const NM_IFACE: &str = "org.freedesktop.NetworkManager";
/// Generic NetworkManager device interface.
pub const NM_DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
/// Wireless device interface (`RequestScan`, `GetAccessPoints`, `ActiveAccessPoint`).
pub const NM_WIRELESS_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
/// Access point interface (`Ssid`, `Strength`).
pub const NM_AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
/// Saved connections settings path.
pub const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
/// Saved connections settings interface.
pub const NM_SETTINGS_IFACE: &str = "org.freedesktop.NetworkManager.Settings";
/// Individual saved connection interface.
pub const NM_CONNECTION_IFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";

/// `NMDeviceType::NM_DEVICE_TYPE_WIFI`.
const NM_DEVICE_TYPE_WIFI: u32 = 2;

/// Minimum interval between `RequestScan` calls triggered when opening `evoker:quick`.
pub const WIFI_SCAN_DEBOUNCE: Duration = Duration::from_secs(15);

/// Maximum number of visible Wi-Fi networks retained for the Quick Panel.
pub const WIFI_MAX_VISIBLE_NETWORKS: usize = 12;

/// Error surfaced by a user-initiated NetworkManager action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiErrorKind {
    /// Polkit / D-Bus rejected the action without an interactive authorization agent.
    PermissionDenied,
    /// Any other NetworkManager or D-Bus failure.
    Failed(String),
}

impl WifiErrorKind {
    /// Short Spanish UI label for the Quick Panel status banner.
    #[must_use]
    pub const fn display_label(&self) -> &'static str {
        match self {
            Self::PermissionDenied => "SIN PERMISO",
            Self::Failed(_) => "ERROR WI-FI",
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

/// Returns `true` if a D-Bus error message indicates a polkit / authorization rejection.
#[must_use]
pub fn is_polkit_permission_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("accessdenied")
        || lower.contains("permissiondenied")
        || lower.contains("notauthorized")
        || lower.contains("notallowed")
        || lower.contains("authfailed")
        || lower.contains("interactiveauthorizationrequired")
        || lower.contains("not authorized")
        || lower.contains("permission denied")
}

/// Decodes a raw NetworkManager SSID byte slice into a displayable UTF-8 string.
///
/// Empty or control-only SSIDs return `None` (hidden networks are omitted).
#[must_use]
pub fn decode_ssid(raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let decoded = String::from_utf8_lossy(raw);
    let cleaned: String = decoded
        .chars()
        .filter(|&c| c != '\0' && !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Raw access point reading used to build deduplicated [`WifiNetwork`] entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawAccessPoint {
    pub path: String,
    pub ssid: Vec<u8>,
    pub strength: u8,
}

/// Deduplicated visible Wi-Fi network entry rendered in `evoker:quick`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub strength: u8,
    pub active: bool,
    /// Object path of a matching saved `Settings.Connection`, if one exists.
    pub saved_connection_path: Option<String>,
    pub ap_path: String,
}

impl WifiNetwork {
    /// `true` when NetworkManager already stores a profile for this SSID.
    #[cfg(test)]
    #[must_use]
    pub const fn is_saved(&self) -> bool {
        self.saved_connection_path.is_some()
    }
}

/// Deduplicates raw access points by SSID (keeping the active AP or highest strength), attaches
/// saved connection paths, and sorts active-first, then signal strength descending, then SSID.
#[must_use]
pub fn build_wifi_networks(
    raw_aps: Vec<RawAccessPoint>,
    active_ap_path: Option<&str>,
    saved_connections: &HashMap<String, String>,
) -> Vec<WifiNetwork> {
    let mut by_ssid: HashMap<String, WifiNetwork> = HashMap::new();

    for ap in raw_aps {
        let Some(ssid) = decode_ssid(&ap.ssid) else {
            continue;
        };
        let is_active = active_ap_path.is_some_and(|p| p == ap.path);
        let strength = ap.strength.min(100);
        let saved_connection_path = saved_connections.get(&ssid).cloned();
        let candidate = WifiNetwork {
            ssid: ssid.clone(),
            strength,
            active: is_active,
            saved_connection_path,
            ap_path: ap.path,
        };

        match by_ssid.get_mut(&ssid) {
            Some(existing) => {
                let replace = (candidate.active && !existing.active)
                    || (candidate.active == existing.active
                        && candidate.strength > existing.strength);
                if replace {
                    *existing = candidate;
                }
            }
            None => {
                by_ssid.insert(ssid, candidate);
            }
        }
    }

    let mut list: Vec<WifiNetwork> = by_ssid.into_values().collect();
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });
    list.truncate(WIFI_MAX_VISIBLE_NETWORKS);
    list
}

/// Live snapshot of the primary Wi-Fi adapter managed by NetworkManager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiSnapshot {
    pub enabled: bool,
    pub device_path: String,
    pub active_connection_path: Option<String>,
    pub active_ssid: Option<String>,
    pub active_strength: Option<u8>,
    pub networks: Vec<WifiNetwork>,
}

/// Live status delivered from the system bus worker.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum WifiStatus {
    /// No reading received yet.
    #[default]
    Unknown,
    /// NetworkManager is absent or no Wi-Fi device is present (section hidden).
    Absent,
    /// NetworkManager and at least one Wi-Fi device are present.
    Present(WifiSnapshot),
}

/// Cached Wi-Fi state held in `WaylandState`, including scan debouncing and last polkit/action error.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WifiState {
    status: WifiStatus,
    last_error: Option<WifiErrorKind>,
    last_scan: Option<Instant>,
}

impl WifiState {
    /// Replaces the live status; returns `true` if the snapshot changed.
    pub fn update(&mut self, status: WifiStatus) -> bool {
        if self.status == status {
            return false;
        }
        if matches!(status, WifiStatus::Absent) {
            self.last_error = None;
            self.last_scan = None;
        }
        self.status = status;
        true
    }

    /// Records or clears the latest action error (e.g. `SIN PERMISO`).
    pub fn set_error(&mut self, error: Option<WifiErrorKind>) -> bool {
        if self.last_error == error {
            return false;
        }
        self.last_error = error;
        true
    }

    /// `true` when NetworkManager and a Wi-Fi device are available.
    #[cfg(test)]
    #[must_use]
    pub const fn is_present(&self) -> bool {
        matches!(self.status, WifiStatus::Present(_))
    }

    /// Current `WirelessEnabled` state, or `None` when Wi-Fi is unavailable.
    #[must_use]
    pub fn is_enabled(&self) -> Option<bool> {
        match &self.status {
            WifiStatus::Present(snap) => Some(snap.enabled),
            _ => None,
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<&WifiSnapshot> {
        match &self.status {
            WifiStatus::Present(snap) => Some(snap),
            _ => None,
        }
    }

    #[must_use]
    pub fn error_label(&self) -> Option<&'static str> {
        self.last_error.as_ref().map(WifiErrorKind::display_label)
    }

    /// Returns `Some(device_path)` when a `RequestScan` should be triggered upon opening
    /// `evoker:quick`, enforcing at least [`WIFI_SCAN_DEBOUNCE`] (15 s) between scans.
    pub fn try_begin_scan(&mut self, now: Instant) -> Option<String> {
        let WifiStatus::Present(snap) = &self.status else {
            return None;
        };
        if !snap.enabled {
            return None;
        }
        if let Some(prev) = self.last_scan
            && now.saturating_duration_since(prev) < WIFI_SCAN_DEBOUNCE
        {
            return None;
        }
        self.last_scan = Some(now);
        Some(snap.device_path.clone())
    }
}

/// Reads the current Wi-Fi snapshot from NetworkManager on the shared system bus.
pub async fn read_wifi_status(conn: &Connection) -> WifiStatus {
    let Ok(nm) = build_proxy(conn, NM_PATH, NM_IFACE).await else {
        return WifiStatus::Absent;
    };

    let Ok(enabled) = nm.get_property::<bool>("WirelessEnabled").await else {
        return WifiStatus::Absent;
    };

    let Ok(devices) = nm.get_property::<Vec<OwnedObjectPath>>("Devices").await else {
        return WifiStatus::Absent;
    };

    let Some(device_path) = find_wifi_device(conn, &devices).await else {
        return WifiStatus::Absent;
    };

    if !enabled {
        return WifiStatus::Present(WifiSnapshot {
            enabled: false,
            device_path,
            active_connection_path: None,
            active_ssid: None,
            active_strength: None,
            networks: Vec::new(),
        });
    }

    let active_connection_path = read_device_active_connection(conn, &device_path).await;
    let active_ap_path = read_active_ap_path(conn, &device_path).await;
    let saved_connections = read_saved_wifi_connections(conn).await;
    let raw_aps = read_access_points(conn, &device_path).await;
    let networks = build_wifi_networks(raw_aps, active_ap_path.as_deref(), &saved_connections);

    let (active_ssid, active_strength) = networks
        .iter()
        .find(|n| n.active)
        .map_or((None, None), |n| (Some(n.ssid.clone()), Some(n.strength)));

    WifiStatus::Present(WifiSnapshot {
        enabled: true,
        device_path,
        active_connection_path,
        active_ssid,
        active_strength,
        networks,
    })
}

/// Toggles `org.freedesktop.NetworkManager.WirelessEnabled`.
pub async fn set_wifi_enabled(conn: &Connection, enabled: bool) -> Result<(), WifiErrorKind> {
    let nm = build_proxy(conn, NM_PATH, NM_IFACE)
        .await
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))?;
    nm.set_property("WirelessEnabled", enabled)
        .await
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))
}

/// Triggers `Device.Wireless.RequestScan({})` on `device_path`.
pub async fn request_wifi_scan(conn: &Connection, device_path: &str) -> Result<(), WifiErrorKind> {
    let wireless = build_proxy(conn, device_path, NM_WIRELESS_IFACE)
        .await
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))?;
    let options: HashMap<&str, Variant<'_>> = HashMap::new();
    wireless
        .call_method("RequestScan", &(options,))
        .await
        .map(|_| ())
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))
}

/// Activates an already-saved Wi-Fi connection profile without prompting for credentials.
pub async fn activate_saved_connection(
    conn: &Connection,
    conn_path: &str,
    device_path: &str,
    ap_path: &str,
) -> Result<(), WifiErrorKind> {
    let nm = build_proxy(conn, NM_PATH, NM_IFACE)
        .await
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))?;
    let conn_obj =
        ObjectPath::try_from(conn_path).map_err(|e| WifiErrorKind::Failed(e.to_string()))?;
    let dev_obj =
        ObjectPath::try_from(device_path).map_err(|e| WifiErrorKind::Failed(e.to_string()))?;
    let ap_obj = ObjectPath::try_from(ap_path).map_err(|e| WifiErrorKind::Failed(e.to_string()))?;
    nm.call_method("ActivateConnection", &(conn_obj, dev_obj, ap_obj))
        .await
        .map(|_| ())
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))
}

/// Deactivates the currently active Wi-Fi connection.
pub async fn deactivate_connection(
    conn: &Connection,
    active_conn_path: &str,
) -> Result<(), WifiErrorKind> {
    let nm = build_proxy(conn, NM_PATH, NM_IFACE)
        .await
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))?;
    let active_obj =
        ObjectPath::try_from(active_conn_path).map_err(|e| WifiErrorKind::Failed(e.to_string()))?;
    nm.call_method("DeactivateConnection", &(active_obj,))
        .await
        .map(|_| ())
        .map_err(|e| WifiErrorKind::from_dbus_error(&e.to_string()))
}

async fn build_proxy<'a>(
    conn: &Connection,
    path: &'a str,
    iface: &'a str,
) -> zbus::Result<Proxy<'a>> {
    zbus::proxy::Builder::<Proxy<'a>>::new(conn)
        .destination(NM_DEST)
        .path(path)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn find_wifi_device(conn: &Connection, devices: &[OwnedObjectPath]) -> Option<String> {
    for dev in devices {
        let path = dev.as_str();
        let Ok(proxy) = build_proxy(conn, path, NM_DEVICE_IFACE).await else {
            continue;
        };
        if let Ok(dev_type) = proxy.get_property::<u32>("DeviceType").await
            && dev_type == NM_DEVICE_TYPE_WIFI
        {
            return Some(path.to_owned());
        }
    }
    None
}

async fn read_device_active_connection(conn: &Connection, device_path: &str) -> Option<String> {
    let proxy = build_proxy(conn, device_path, NM_DEVICE_IFACE).await.ok()?;
    let active: OwnedObjectPath = proxy.get_property("ActiveConnection").await.ok()?;
    let s = active.as_str();
    if s.is_empty() || s == "/" {
        None
    } else {
        Some(s.to_owned())
    }
}

async fn read_active_ap_path(conn: &Connection, device_path: &str) -> Option<String> {
    let proxy = build_proxy(conn, device_path, NM_WIRELESS_IFACE)
        .await
        .ok()?;
    let active: OwnedObjectPath = proxy.get_property("ActiveAccessPoint").await.ok()?;
    let s = active.as_str();
    if s.is_empty() || s == "/" {
        None
    } else {
        Some(s.to_owned())
    }
}

async fn read_access_points(conn: &Connection, device_path: &str) -> Vec<RawAccessPoint> {
    let Ok(proxy) = build_proxy(conn, device_path, NM_WIRELESS_IFACE).await else {
        return Vec::new();
    };
    let ap_paths: Vec<OwnedObjectPath> = match proxy.call_method("GetAccessPoints", &()).await {
        Ok(reply) => reply.body().deserialize().unwrap_or_default(),
        Err(_) => proxy
            .get_property::<Vec<OwnedObjectPath>>("AccessPoints")
            .await
            .unwrap_or_default(),
    };

    let mut out = Vec::with_capacity(ap_paths.len());
    for ap_path in ap_paths {
        let path_str = ap_path.as_str();
        let Ok(ap_proxy) = build_proxy(conn, path_str, NM_AP_IFACE).await else {
            continue;
        };
        let Ok(ssid) = ap_proxy.get_property::<Vec<u8>>("Ssid").await else {
            continue;
        };
        let strength = ap_proxy.get_property::<u8>("Strength").await.unwrap_or(0);
        out.push(RawAccessPoint {
            path: path_str.to_owned(),
            ssid,
            strength,
        });
    }
    out
}

async fn read_saved_wifi_connections(conn: &Connection) -> HashMap<String, String> {
    let mut saved = HashMap::new();
    let Ok(settings) = build_proxy(conn, NM_SETTINGS_PATH, NM_SETTINGS_IFACE).await else {
        return saved;
    };
    let Ok(reply) = settings.call_method("ListConnections", &()).await else {
        return saved;
    };
    let Ok(paths) = reply.body().deserialize::<Vec<OwnedObjectPath>>() else {
        return saved;
    };

    for conn_path in paths {
        let path_str = conn_path.as_str();
        let Ok(conn_proxy) = build_proxy(conn, path_str, NM_CONNECTION_IFACE).await else {
            continue;
        };
        let Ok(reply) = conn_proxy.call_method("GetSettings", &()).await else {
            continue;
        };
        let Ok(all_settings) = reply
            .body()
            .deserialize::<HashMap<String, HashMap<String, OwnedVariant>>>()
        else {
            continue;
        };
        if let Some(wifi_section) = all_settings.get("802-11-wireless")
            && let Some(ssid_var) = wifi_section.get("ssid")
            && let Ok(ssid_bytes) = Vec::<u8>::try_from(ssid_var.clone())
            && let Some(ssid) = decode_ssid(&ssid_bytes)
        {
            saved.entry(ssid).or_insert_with(|| path_str.to_owned());
        }
    }

    saved
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use super::{
        RawAccessPoint, WIFI_SCAN_DEBOUNCE, WifiErrorKind, WifiSnapshot, WifiState, WifiStatus,
        build_wifi_networks, decode_ssid, is_polkit_permission_error,
    };

    #[test]
    fn decode_ssid_handles_utf8_invalid_bytes_and_hidden_networks() {
        assert_eq!(decode_ssid(b"Casa-5G"), Some("Casa-5G".to_owned()));
        assert_eq!(decode_ssid(b""), None);
        assert_eq!(decode_ssid(b"\0\0  "), None);
        assert_eq!(decode_ssid(b"Cafe\x00Net"), Some("CafeNet".to_owned()));
    }

    #[test]
    fn polkit_permission_errors_map_to_sin_permiso() {
        let err = WifiErrorKind::from_dbus_error(
            "org.freedesktop.NetworkManager.PermissionDenied: Not authorized to control networking",
        );
        assert_eq!(err, WifiErrorKind::PermissionDenied);
        assert_eq!(err.display_label(), "SIN PERMISO");
        assert!(is_polkit_permission_error(
            "org.freedesktop.DBus.Error.AccessDenied"
        ));
        assert!(is_polkit_permission_error(
            "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired"
        ));

        let other = WifiErrorKind::from_dbus_error("org.freedesktop.DBus.Error.NoReply");
        assert!(matches!(other, WifiErrorKind::Failed(_)));
        assert_eq!(other.display_label(), "ERROR WI-FI");
    }

    #[test]
    fn build_wifi_networks_deduplicates_sorts_by_signal_and_marks_saved() {
        let raw = vec![
            RawAccessPoint {
                path: "/ap/1".to_owned(),
                ssid: b"Office".to_vec(),
                strength: 45,
            },
            RawAccessPoint {
                path: "/ap/2".to_owned(),
                ssid: b"Office".to_vec(),
                strength: 82,
            },
            RawAccessPoint {
                path: "/ap/3".to_owned(),
                ssid: b"Home".to_vec(),
                strength: 60,
            },
            RawAccessPoint {
                path: "/ap/4".to_owned(),
                ssid: b"Guest".to_vec(),
                strength: 95,
            },
            RawAccessPoint {
                path: "/ap/hidden".to_owned(),
                ssid: Vec::new(),
                strength: 99,
            },
        ];
        let mut saved = HashMap::new();
        saved.insert("Home".to_owned(), "/conn/home".to_owned());
        saved.insert("Office".to_owned(), "/conn/office".to_owned());

        let nets = build_wifi_networks(raw, Some("/ap/3"), &saved);
        assert_eq!(nets.len(), 3);
        // Active network comes first even when another AP has higher signal.
        assert_eq!(nets[0].ssid, "Home");
        assert!(nets[0].active);
        assert!(nets[0].is_saved());
        // Remaining networks sorted by strongest signal descending.
        assert_eq!(nets[1].ssid, "Guest");
        assert_eq!(nets[1].strength, 95);
        assert!(!nets[1].is_saved());
        assert_eq!(nets[2].ssid, "Office");
        assert_eq!(nets[2].strength, 82);
        assert!(nets[2].is_saved());
    }

    #[test]
    fn scan_debounce_and_absent_adapter_behavior() {
        let mut state = WifiState::default();
        let t0 = Instant::now();

        // Unknown / Absent: never scans and reports not present.
        assert!(!state.is_present());
        assert_eq!(state.try_begin_scan(t0), None);
        state.update(WifiStatus::Absent);
        assert!(!state.is_present());
        assert_eq!(state.try_begin_scan(t0), None);

        // Disabled Wi-Fi: present, but never requests scan.
        state.update(WifiStatus::Present(WifiSnapshot {
            enabled: false,
            device_path: "/dev/wlan0".to_owned(),
            active_connection_path: None,
            active_ssid: None,
            active_strength: None,
            networks: Vec::new(),
        }));
        assert!(state.is_present());
        assert_eq!(state.is_enabled(), Some(false));
        assert_eq!(state.try_begin_scan(t0), None);

        // Enabled Wi-Fi: first scan allowed, second within 15 s debounced, after 15 s allowed.
        state.update(WifiStatus::Present(WifiSnapshot {
            enabled: true,
            device_path: "/dev/wlan0".to_owned(),
            active_connection_path: None,
            active_ssid: None,
            active_strength: None,
            networks: Vec::new(),
        }));
        assert_eq!(state.try_begin_scan(t0), Some("/dev/wlan0".to_owned()));
        assert_eq!(state.try_begin_scan(t0 + Duration::from_secs(5)), None);
        assert_eq!(
            state.try_begin_scan(t0 + WIFI_SCAN_DEBOUNCE),
            Some("/dev/wlan0".to_owned())
        );

        // Permission error clears cleanly if daemon disappears.
        assert!(state.set_error(Some(WifiErrorKind::PermissionDenied)));
        assert_eq!(state.error_label(), Some("SIN PERMISO"));
        assert!(state.update(WifiStatus::Absent));
        assert_eq!(state.error_label(), None);
    }
}
