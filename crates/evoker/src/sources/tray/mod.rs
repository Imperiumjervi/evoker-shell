//! System Tray backend: `org.kde.StatusNotifierWatcher` / `StatusNotifierItem` +
//! `com.canonical.dbusmenu` on the shared session D-Bus connection.
//!
//! Includes bounded `16×16` monochrome icon masking/caching, automatic 2-letter
//! fallback badges, and pure DBusMenu tree flattening.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use zbus::OwnedVariant;
use zbus::interface;
use zbus::object_server::SignalEmitter;

/// Well-known D-Bus name for the KDE StatusNotifierWatcher specification.
pub const SNI_WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";

/// Object path for `StatusNotifierWatcher`.
pub const SNI_WATCHER_PATH: &str = "/StatusNotifierWatcher";

/// Interface name for `StatusNotifierWatcher`.
pub const SNI_WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";

/// Interface name for `StatusNotifierItem`.
pub const SNI_ITEM_IFACE: &str = "org.kde.StatusNotifierItem";

/// Default object path when a `StatusNotifierItem` registers with only a bus name.
pub const SNI_DEFAULT_ITEM_PATH: &str = "/StatusNotifierItem";

/// Interface name for `com.canonical.dbusmenu`.
pub const DBUSMENU_IFACE: &str = "com.canonical.dbusmenu";

/// Fixed width and height of monochrome tray icon masks in pixels.
pub const TRAY_ICON_SIZE: usize = 16;

/// Maximum number of decoded monochrome icons kept in the bounded in-memory cache.
pub const TRAY_ICON_CACHE_MAX: usize = 32;

/// Maximum number of tray icons shown directly in `bar-top` before collapsing into `+N`.
pub const TRAY_MAX_VISIBLE: usize = 4;

/// Maximum number of tray items tracked simultaneously.
pub const TRAY_MAX_ITEMS: usize = 64;

/// Maximum flattened DBusMenu entries kept for a single popup.
pub const DBUSMENU_MAX_ENTRIES: usize = 64;

/// Maximum recursion depth when flattening a DBusMenu layout tree.
pub const DBUSMENU_MAX_DEPTH: u8 = 4;

/// Maximum icon file size accepted from disk (`512 KiB`) to bound memory and decode cost.
const MAX_ICON_FILE_BYTES: u64 = 512 * 1024;

/// Maximum pixmap dimension accepted from D-Bus `IconPixmap`.
const MAX_PIXMAP_DIM: i32 = 512;

/// Maximum Unicode scalar characters retained for tray item titles / menu labels.
const MAX_LABEL_CHARS: usize = 64;

/// Normalized `StatusNotifierItem.Status` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayStatus {
    Passive,
    #[default]
    Active,
    NeedsAttention,
}

impl TrayStatus {
    /// Parses the SNI `Status` string (`"Passive"`, `"Active"`, `"NeedsAttention"`).
    #[must_use]
    pub fn from_sni_str(raw: &str) -> Self {
        match raw.trim() {
            "Passive" => Self::Passive,
            "NeedsAttention" => Self::NeedsAttention,
            _ => Self::Active,
        }
    }

    #[must_use]
    pub const fn needs_attention(self) -> bool {
        matches!(self, Self::NeedsAttention)
    }
}

/// Fixed `16×16` monochrome alpha mask (tinted to the active TUI palette on draw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconMask {
    pub alpha: [u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE],
}

impl IconMask {
    /// Samples the mask alpha at `(x, y)` in `0..16`, returning `0` when out of bounds.
    #[must_use]
    pub fn alpha_at(&self, x: usize, y: usize) -> u8 {
        if x >= TRAY_ICON_SIZE || y >= TRAY_ICON_SIZE {
            return 0;
        }
        self.alpha[y * TRAY_ICON_SIZE + x]
    }
}

/// Bounded FIFO/LRU-like in-memory cache of `16×16` monochrome tray icon masks.
#[derive(Debug, Clone)]
pub struct TrayIconCache {
    capacity: usize,
    entries: HashMap<String, Option<IconMask>>,
    order: VecDeque<String>,
}

impl Default for TrayIconCache {
    fn default() -> Self {
        Self::new(TRAY_ICON_CACHE_MAX)
    }
}

impl TrayIconCache {
    /// Creates an icon cache holding at most `capacity` entries.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    #[must_use]
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Looks up a cached entry by key (`Some(Some(mask))` = hit with icon,
    /// `Some(None)` = cached negative lookup, `None` = cache miss).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<Option<IconMask>> {
        self.entries.get(key).copied()
    }

    /// Inserts or updates `key`, evicting the oldest key when `capacity` is exceeded.
    pub fn insert(&mut self, key: String, mask: Option<IconMask>) {
        if self.capacity == 0 {
            return;
        }
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), mask);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.entries.len() >= self.capacity {
            let Some(evicted) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&evicted);
        }
        self.entries.insert(key.clone(), mask);
        self.order.push_back(key);
    }

    /// Resolves `key` from cache or computes it once via `loader`.
    pub fn get_or_insert_with<F>(&mut self, key: &str, loader: F) -> Option<IconMask>
    where
        F: FnOnce() -> Option<IconMask>,
    {
        if let Some(cached) = self.get(key) {
            return cached;
        }
        let computed = loader();
        self.insert(key.to_owned(), computed);
        computed
    }
}

/// Toggle indicator type for a `com.canonical.dbusmenu` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleKind {
    Checkmark,
    Radio,
}

/// Single flattened entry from a `com.canonical.dbusmenu` layout tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub toggle_kind: Option<ToggleKind>,
    pub toggle_state: Option<bool>,
    pub depth: u8,
}

impl TrayMenuEntry {
    /// Returns `true` when the row can be focused/activated by keyboard or pointer.
    #[must_use]
    pub const fn is_selectable(&self) -> bool {
        self.enabled && !self.is_separator
    }
}

/// Raw recursive node matching `com.canonical.dbusmenu.GetLayout` `(i, a{sv}, av)`.
#[derive(Debug, Clone)]
pub struct RawMenuNode {
    pub id: i32,
    pub properties: HashMap<String, OwnedVariant>,
    pub children: Vec<RawMenuNode>,
}

/// Normalized tray item delivered from the session bus worker into `calloop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// Stable identifier `"<bus_name><object_path>"`.
    pub key: String,
    pub bus_name: String,
    pub object_path: String,
    pub id: String,
    pub title: String,
    pub badge: String,
    pub status: TrayStatus,
    pub icon: Option<IconMask>,
    pub menu_path: Option<String>,
    pub item_is_menu: bool,
}

impl TrayItem {
    /// Returns the human-readable title, falling back to `id` or `badge`.
    #[must_use]
    pub fn display_title(&self) -> &str {
        if !self.title.is_empty() {
            &self.title
        } else if !self.id.is_empty() {
            &self.id
        } else {
            &self.badge
        }
    }

    #[must_use]
    pub const fn has_menu(&self) -> bool {
        self.menu_path.is_some()
    }
}

/// Events emitted from the tray backend on the shared session bus into `calloop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEvent {
    Upsert(Box<TrayItem>),
    Remove {
        key: String,
    },
    MenuLoaded {
        item_key: String,
        entries: Vec<TrayMenuEntry>,
    },
}

/// Commands dispatched from `calloop` (or our local watcher) to the session bus worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    /// Internal notification from `StatusNotifierWatcherServer::RegisterStatusNotifierItem`.
    ItemRegistered {
        bus_name: String,
        object_path: String,
    },
    /// Calls `org.kde.StatusNotifierItem.Activate(x, y)`.
    Activate { item_key: String, x: i32, y: i32 },
    /// Calls `com.canonical.dbusmenu.GetLayout(0, -1, [])` and replies with `TrayEvent::MenuLoaded`.
    FetchMenu { item_key: String },
    /// Calls `com.canonical.dbusmenu.Event(menu_item_id, "clicked", "", 0)`.
    MenuClick { item_key: String, menu_item_id: i32 },
}

/// Pure UI-side state of all registered tray items.
#[derive(Debug, Default, Clone)]
pub struct TrayState {
    items: Vec<TrayItem>,
}

impl TrayState {
    #[must_use]
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Items displayed directly in `bar-top` (at most [`TRAY_MAX_VISIBLE`]).
    #[must_use]
    pub fn visible_items(&self) -> &[TrayItem] {
        let count = self.items.len().min(TRAY_MAX_VISIBLE);
        &self.items[..count]
    }

    /// Overflow items shown in the `[ TRAY · +N OCULTOS ]` popover.
    #[must_use]
    pub fn hidden_items(&self) -> &[TrayItem] {
        if self.items.len() > TRAY_MAX_VISIBLE {
            &self.items[TRAY_MAX_VISIBLE..]
        } else {
            &[]
        }
    }

    /// Count displayed in the `+N` overflow chip (`0` when all items fit).
    #[must_use]
    pub fn hidden_count(&self) -> usize {
        self.items.len().saturating_sub(TRAY_MAX_VISIBLE)
    }

    /// Approximate heap bytes occupied by cached `16×16` monochrome tray icon masks.
    #[must_use]
    pub fn icon_cache_bytes(&self) -> u64 {
        let mask_bytes = TRAY_ICON_SIZE * TRAY_ICON_SIZE;
        let count = self.items.iter().filter(|item| item.icon.is_some()).count();
        u64::try_from(count.saturating_mul(mask_bytes)).unwrap_or(u64::MAX)
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&TrayItem> {
        self.items.iter().find(|item| item.key == key)
    }

    /// Inserts or updates a tray item; returns `true` when state changed.
    pub fn upsert(&mut self, item: TrayItem) -> bool {
        if let Some(existing) = self.items.iter_mut().find(|i| i.key == item.key) {
            if *existing == item {
                return false;
            }
            *existing = item;
            return true;
        }
        if self.items.len() >= TRAY_MAX_ITEMS {
            return false;
        }
        self.items.push(item);
        true
    }

    /// Removes a tray item by `key`; returns `true` if it was present.
    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.key != key);
        self.items.len() != before
    }

    /// Clears all items (e.g. on shutdown).
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// Shared registry backing our in-process `org.kde.StatusNotifierWatcher` D-Bus object.
#[derive(Debug, Default)]
pub struct WatcherRegistry {
    items: Vec<String>,
    hosts: Vec<String>,
}

impl WatcherRegistry {
    /// Registers a canonical `"<bus_name><object_path>"` entry; returns `true` if newly added.
    pub fn register_item(&mut self, key: String) -> bool {
        if self.items.contains(&key) || self.items.len() >= TRAY_MAX_ITEMS {
            return false;
        }
        self.items.push(key);
        true
    }

    /// Removes all items whose bus name matches `owner`; returns the removed keys.
    pub fn remove_by_bus_name(&mut self, owner: &str) -> Vec<String> {
        let mut removed = Vec::new();
        self.items.retain(|entry| {
            let matches = split_canonical_key(entry).is_some_and(|(bus, _)| bus == owner);
            if matches {
                removed.push(entry.clone());
                false
            } else {
                true
            }
        });
        removed
    }

    pub fn register_host(&mut self, host: String) -> bool {
        if self.hosts.contains(&host) {
            return false;
        }
        self.hosts.push(host);
        true
    }

    #[must_use]
    pub fn items_snapshot(&self) -> Vec<String> {
        self.items.clone()
    }
}

/// Callback invoked by [`StatusNotifierWatcherServer`] when a new SNI client registers.
pub type RegisterCallback = Arc<dyn Fn(String, String) + Send + Sync>;

/// `zbus` object server implementation of `org.kde.StatusNotifierWatcher`.
pub struct StatusNotifierWatcherServer {
    registry: Arc<Mutex<WatcherRegistry>>,
    on_register: RegisterCallback,
}

impl StatusNotifierWatcherServer {
    #[must_use]
    pub fn new(registry: Arc<Mutex<WatcherRegistry>>, on_register: RegisterCallback) -> Self {
        Self {
            registry,
            on_register,
        }
    }
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl StatusNotifierWatcherServer {
    #[zbus(name = "RegisterStatusNotifierItem")]
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.as_str());
        let Some((bus_name, object_path)) = parse_sni_service(service, sender) else {
            return;
        };
        let key = canonical_item_key(&bus_name, &object_path);
        let added = self
            .registry
            .lock()
            .is_ok_and(|mut reg| reg.register_item(key.clone()));
        if added {
            let _ = Self::status_notifier_item_registered(&emitter, &key).await;
        }
        (self.on_register)(bus_name, object_path);
    }

    #[zbus(name = "RegisterStatusNotifierHost")]
    async fn register_status_notifier_host(
        &self,
        service: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let trimmed = service.trim();
        if trimmed.is_empty() {
            return;
        }
        let added = self
            .registry
            .lock()
            .is_ok_and(|mut reg| reg.register_host(trimmed.to_owned()));
        if added {
            let _ = Self::status_notifier_host_registered(&emitter).await;
        }
    }

    #[zbus(property, name = "RegisteredStatusNotifierItems")]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.registry
            .lock()
            .map(|reg| reg.items_snapshot())
            .unwrap_or_default()
    }

    #[zbus(property, name = "IsStatusNotifierHostRegistered")]
    fn is_status_notifier_host_registered(&self) -> bool {
        // Evoker itself hosts the registered items directly.
        true
    }

    #[zbus(property, name = "ProtocolVersion")]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal, name = "StatusNotifierItemRegistered")]
    pub async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "StatusNotifierItemUnregistered")]
    pub async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "StatusNotifierHostRegistered")]
    pub async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

mod icons;
mod menu;
pub use self::icons::*;
pub use self::menu::*;

#[cfg(test)]
mod tests;
