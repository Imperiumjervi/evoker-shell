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

/// Builds the canonical key `"<bus_name><object_path>"` used by SNI watchers and Evoker.
#[must_use]
pub fn canonical_item_key(bus_name: &str, object_path: &str) -> String {
    format!("{bus_name}{object_path}")
}

/// Splits a canonical `"<bus_name><object_path>"` key back into `(bus_name, object_path)`.
#[must_use]
pub fn split_canonical_key(key: &str) -> Option<(&str, &str)> {
    let slash = key.find('/')?;
    if slash == 0 {
        return None;
    }
    Some((&key[..slash], &key[slash..]))
}

/// Parses an SNI registration string (`service`) plus optional D-Bus `sender` into
/// `(bus_name, object_path)`.
///
/// Handles all three conventions used in the wild:
/// 1. `"/StatusNotifierItem"` or `"/org/ayatana/NotificationItem/foo"` -> `(sender, service)`
/// 2. `":1.42"` or `"org.kde.StatusNotifierItem-123-1"` -> `(service, "/StatusNotifierItem")`
/// 3. `":1.42/org/ayatana/NotificationItem/foo"` -> `(":1.42", "/org/ayatana/NotificationItem/foo")`
#[must_use]
pub fn parse_sni_service(service: &str, sender: Option<&str>) -> Option<(String, String)> {
    let trimmed = service.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('/') {
        let bus = sender?.trim();
        if bus.is_empty() {
            return None;
        }
        return Some((bus.to_owned(), trimmed.to_owned()));
    }
    if let Some((bus, path)) = split_canonical_key(trimmed) {
        return Some((bus.to_owned(), path.to_owned()));
    }
    Some((trimmed.to_owned(), SNI_DEFAULT_ITEM_PATH.to_owned()))
}

/// Generates a 2-letter uppercase fallback badge (e.g. `OB`, `ST`, `KP`, `SY`) from `id`/`title`.
#[must_use]
pub fn fallback_badge(id: &str, title: &str) -> String {
    let source = pick_badge_source(id, title);
    let first_word = source
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '/')
        .find(|seg| seg.chars().any(char::is_alphanumeric))
        .unwrap_or(source);

    let chars: Vec<char> = first_word.chars().filter(|c| c.is_alphanumeric()).collect();
    if chars.is_empty() {
        return "??".to_owned();
    }

    // Prefer CamelCase initials inside the first word (e.g. `KeePassXC` -> `KP`).
    let mut prev_lower = chars[0].is_lowercase();
    let mut camel_second = None;
    for &ch in &chars[1..] {
        if prev_lower && ch.is_uppercase() {
            camel_second = Some(ch);
            break;
        }
        prev_lower = ch.is_lowercase();
    }

    let mut out = String::with_capacity(2);
    push_upper_char(&mut out, chars[0]);
    if let Some(second) = camel_second {
        push_upper_char(&mut out, second);
    } else if let Some(&second) = chars.get(1) {
        push_upper_char(&mut out, second);
    } else {
        // Single-char first word: try taking first alnum char of the next word.
        let mut all_alnum = source.chars().filter(|c| c.is_alphanumeric()).skip(1);
        if let Some(second) = all_alnum.next() {
            push_upper_char(&mut out, second);
        }
    }
    out
}

fn pick_badge_source<'a>(id: &'a str, title: &'a str) -> &'a str {
    let clean_title = title.trim();
    if !clean_title.is_empty() {
        return clean_title;
    }
    let clean_id = id.trim();
    if let Some(last) = clean_id.rsplit('.').next()
        && last.chars().any(char::is_alphanumeric)
    {
        return last;
    }
    clean_id
}

fn push_upper_char(out: &mut String, ch: char) {
    for up in ch.to_uppercase() {
        if out.chars().count() < 2 {
            out.push(up);
        }
    }
}

/// Converts SNI `IconPixmap` entries (`(width, height, ARGB32 network byte order)`) into a
/// `16×16` monochrome alpha mask. Returns `None` when no valid non-empty pixmap is present.
#[must_use]
pub fn pixmaps_to_mask(pixmaps: &[(i32, i32, Vec<u8>)]) -> Option<IconMask> {
    let best = select_best_pixmap(pixmaps)?;
    let w = usize::try_from(best.0).ok()?;
    let h = usize::try_from(best.1).ok()?;
    argb32_to_mask(w, h, &best.2)
}

type SniPixmap = (i32, i32, Vec<u8>);

fn select_best_pixmap(pixmaps: &[SniPixmap]) -> Option<&SniPixmap> {
    let mut best_ge: Option<(&SniPixmap, i32)> = None;
    let mut best_lt: Option<(&SniPixmap, i32)> = None;
    let target = i32::try_from(TRAY_ICON_SIZE).unwrap_or(16);

    for entry in pixmaps {
        let (w, h, bytes) = entry;
        if *w <= 0 || *h <= 0 || *w > MAX_PIXMAP_DIM || *h > MAX_PIXMAP_DIM {
            continue;
        }
        let Ok(wu) = usize::try_from(*w) else {
            continue;
        };
        let Ok(hu) = usize::try_from(*h) else {
            continue;
        };
        let Some(expected) = wu.checked_mul(hu).and_then(|n| n.checked_mul(4)) else {
            continue;
        };
        if bytes.len() != expected {
            continue;
        }
        let side = (*w).min(*h);
        if side >= target {
            if best_ge.is_none_or(|(_, cur)| side < cur) {
                best_ge = Some((entry, side));
            }
        } else if best_lt.is_none_or(|(_, cur)| side > cur) {
            best_lt = Some((entry, side));
        }
    }

    best_ge.or(best_lt).map(|(entry, _)| entry)
}

/// Converts a single ARGB32 (big-endian `[a, r, g, b]`) buffer into a `16×16` monochrome mask.
#[must_use]
pub fn argb32_to_mask(width: usize, height: usize, argb: &[u8]) -> Option<IconMask> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected = width.checked_mul(height)?.checked_mul(4)?;
    if argb.len() != expected {
        return None;
    }
    argb_to_rgba_iter_check(width, height, argb, true)
}

fn argb_to_rgba_iter_check(
    width: usize,
    height: usize,
    bytes: &[u8],
    is_argb_be: bool,
) -> Option<IconMask> {
    let pixel_at = |x: usize, y: usize| -> (u8, u8, u8, u8) {
        let off = (y * width + x) * 4;
        if is_argb_be {
            (bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3])
        } else {
            (bytes[off + 3], bytes[off], bytes[off + 1], bytes[off + 2])
        }
    };

    let mut min_alpha = u8::MAX;
    let mut max_alpha = 0u8;
    let mut min_luma = u32::MAX;
    let mut max_luma = 0u32;
    let mut edge_luma_sum = 0u64;
    let mut edge_count = 0u64;
    let mut opaque_luma_sum = 0u64;
    let mut opaque_count = 0u64;

    for y in 0..height {
        for x in 0..width {
            let (a, r, g, b) = pixel_at(x, y);
            min_alpha = min_alpha.min(a);
            max_alpha = max_alpha.max(a);
            if a >= 128 {
                let l = luma_u32(r, g, b);
                min_luma = min_luma.min(l);
                max_luma = max_luma.max(l);
                opaque_luma_sum += u64::from(l);
                opaque_count += 1;
                let on_border = x == 0
                    || y == 0
                    || x + 1 == width
                    || y + 1 == height
                    || pixel_at(x - 1, y).0 < 128
                    || pixel_at(x + 1, y).0 < 128
                    || pixel_at(x, y - 1).0 < 128
                    || pixel_at(x, y + 1).0 < 128;
                if on_border {
                    edge_luma_sum += u64::from(l);
                    edge_count += 1;
                }
            }
        }
    }
    if max_alpha == 0 {
        return None;
    }

    // Extract inner symbol by luminance when the icon has an opaque canvas or a colored badge
    // with transparent corners (e.g. Telegram, Vesktop, Blueman). Flat symbolic icons stay alpha.
    let luma_range = if opaque_count > 0 {
        max_luma.saturating_sub(min_luma)
    } else {
        0
    };
    let use_luma = min_alpha >= 250 || luma_range >= 64;
    let (bg_luma, bright_fg, span) = if use_luma {
        let bg = if min_alpha >= 250 {
            let corners = [
                pixel_at(0, 0),
                pixel_at(width - 1, 0),
                pixel_at(0, height - 1),
                pixel_at(width - 1, height - 1),
            ];
            corners
                .iter()
                .map(|&(_, r, g, b)| luma_u32(r, g, b))
                .sum::<u32>()
                / 4
        } else if let Some(avg) = edge_luma_sum.checked_div(edge_count) {
            u32::try_from(avg).unwrap_or(128)
        } else {
            opaque_luma_sum
                .checked_div(opaque_count)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(128)
        };
        let hi = max_luma.saturating_sub(bg);
        let lo = bg.saturating_sub(min_luma);
        if hi >= lo {
            (bg, true, hi.max(1))
        } else {
            (bg, false, lo.max(1))
        }
    } else {
        (0, true, 1)
    };

    let mut alpha = [0u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE];
    let mut any_non_zero = false;

    for dy in 0..TRAY_ICON_SIZE {
        let y0 = (dy * height) / TRAY_ICON_SIZE;
        let y1 = (((dy + 1) * height) / TRAY_ICON_SIZE)
            .max(y0 + 1)
            .min(height);
        for dx in 0..TRAY_ICON_SIZE {
            let x0 = (dx * width) / TRAY_ICON_SIZE;
            let x1 = (((dx + 1) * width) / TRAY_ICON_SIZE).max(x0 + 1).min(width);

            let mut sum = 0u64;
            let mut count = 0u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let (a, r, g, b) = pixel_at(sx, sy);
                    let val = if use_luma {
                        if a < 32 {
                            0
                        } else {
                            let l = luma_u32(r, g, b);
                            let dist = if bright_fg {
                                l.saturating_sub(bg_luma)
                            } else {
                                bg_luma.saturating_sub(l)
                            };
                            let norm = (dist * 255 / span).min(255);
                            (norm * u32::from(a)) / 255
                        }
                    } else {
                        u32::from(a)
                    };
                    sum += u64::from(val);
                    count += 1;
                }
            }
            let avg = sum
                .checked_div(count)
                .map_or(0, |v| u8::try_from(v.min(255)).unwrap_or(255));
            if avg > 0 {
                any_non_zero = true;
            }
            alpha[dy * TRAY_ICON_SIZE + dx] = avg;
        }
    }

    any_non_zero.then_some(IconMask { alpha })
}

const fn luma_u32(r: u8, g: u8, b: u8) -> u32 {
    (299 * r as u32 + 587 * g as u32 + 114 * b as u32) / 1000
}

/// Computes a lightweight FNV-1a 64-bit hash over an SNI `IconPixmap` slice for cache keying.
#[must_use]
pub fn hash_pixmaps(pixmaps: &[(i32, i32, Vec<u8>)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (w, h_px, bytes) in pixmaps {
        for b in w.to_le_bytes().into_iter().chain(h_px.to_le_bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        // Mix length + sampled bytes to stay fast even on 256×256 pixmaps.
        for b in (bytes.len() as u64).to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        let step = (bytes.len() / 256).max(1);
        let mut idx = 0;
        while idx < bytes.len() {
            h ^= u64::from(bytes[idx]);
            h = h.wrapping_mul(0x0100_0000_01b3);
            idx += step;
        }
    }
    h
}

/// Bounded local lookup for an SNI `IconName` (absolute raster file or standard hicolor/pixmaps).
#[must_use]
pub fn load_icon_by_name(icon_name: &str) -> Option<IconMask> {
    let trimmed = icon_name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }

    let as_path = Path::new(trimmed);
    if as_path.is_absolute() {
        return load_icon_from_file(as_path);
    }

    // Reject path traversal in themed icon names.
    if trimmed.contains('/') || trimmed.contains("..") {
        return None;
    }

    for candidate in candidate_icon_paths(trimmed) {
        if let Some(mask) = load_icon_from_file(&candidate) {
            return Some(mask);
        }
    }
    None
}

fn candidate_icon_paths(icon_name: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME")
        && !xdg_data.trim().is_empty()
    {
        roots.push(PathBuf::from(xdg_data).join("icons/hicolor"));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        roots.push(PathBuf::from(home).join(".local/share/icons/hicolor"));
    }
    roots.push(PathBuf::from("/usr/share/icons/hicolor"));

    let mut out = Vec::new();
    for root in roots {
        for size in ["16x16", "22x22", "24x24", "32x32", "48x48"] {
            for category in ["status", "apps", "panel"] {
                out.push(
                    root.join(size)
                        .join(category)
                        .join(format!("{icon_name}.png")),
                );
            }
        }
    }
    out.push(PathBuf::from("/usr/share/pixmaps").join(format!("{icon_name}.png")));
    out
}

fn load_icon_from_file(path: &Path) -> Option<IconMask> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ICON_FILE_BYTES {
        return None;
    }
    let decoded = image::open(path).ok()?;
    let rgba = decoded.to_rgba8();
    let w = usize::try_from(rgba.width()).ok()?;
    let h = usize::try_from(rgba.height()).ok()?;
    argb_to_rgba_iter_check(w, h, rgba.as_raw(), false)
}

/// Flattens a `com.canonical.dbusmenu` root node into a bounded list of popup entries.
///
/// Filters out invisible nodes (`visible == false`), preserves disabled entries and separators,
/// strips mnemonic underscores from labels, and collapses redundant separators.
#[must_use]
pub fn flatten_dbusmenu(root: &RawMenuNode) -> Vec<TrayMenuEntry> {
    let mut out = Vec::new();
    for child in &root.children {
        flatten_node(child, 0, &mut out);
        if out.len() >= DBUSMENU_MAX_ENTRIES {
            break;
        }
    }
    trim_redundant_separators(&mut out);
    out
}

fn flatten_node(node: &RawMenuNode, depth: u8, out: &mut Vec<TrayMenuEntry>) {
    if out.len() >= DBUSMENU_MAX_ENTRIES || depth > DBUSMENU_MAX_DEPTH {
        return;
    }
    let visible = prop_bool(&node.properties, "visible").unwrap_or(true);
    if !visible {
        return;
    }
    let is_separator = prop_str(&node.properties, "type").is_some_and(|t| t == "separator");
    let enabled = prop_bool(&node.properties, "enabled").unwrap_or(true);
    let raw_label = prop_str(&node.properties, "label").unwrap_or_default();
    let label = clean_menu_label(raw_label);

    let toggle_kind = match prop_str(&node.properties, "toggle-type") {
        Some("checkmark") => Some(ToggleKind::Checkmark),
        Some("radio") => Some(ToggleKind::Radio),
        _ => None,
    };
    let toggle_state = match prop_i32(&node.properties, "toggle-state") {
        Some(1) => Some(true),
        Some(0) => Some(false),
        _ => None,
    };

    if is_separator || !label.is_empty() {
        out.push(TrayMenuEntry {
            id: node.id,
            label,
            enabled: enabled && !is_separator,
            is_separator,
            toggle_kind,
            toggle_state,
            depth,
        });
    }

    if !is_separator && depth < DBUSMENU_MAX_DEPTH {
        for child in &node.children {
            flatten_node(child, depth + 1, out);
            if out.len() >= DBUSMENU_MAX_ENTRIES {
                break;
            }
        }
    }
}

fn trim_redundant_separators(entries: &mut Vec<TrayMenuEntry>) {
    let mut cleaned: Vec<TrayMenuEntry> = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        if entry.is_separator
            && (cleaned.is_empty() || cleaned.last().is_some_and(|prev| prev.is_separator))
        {
            continue;
        }
        cleaned.push(entry);
    }
    while cleaned.last().is_some_and(|last| last.is_separator) {
        cleaned.pop();
    }
    *entries = cleaned;
}

/// Strips DBusMenu mnemonic underscores (`"_Quit"` -> `"Quit"`, `"A__B"` -> `"A_B"`),
/// collapses whitespace/control chars, and caps length to [`MAX_LABEL_CHARS`].
#[must_use]
pub fn clean_menu_label(raw: &str) -> String {
    let mut unescaped = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if chars.peek() == Some(&'_') {
                let _ = chars.next();
                unescaped.push('_');
            }
            continue;
        }
        if ch.is_control() {
            unescaped.push(' ');
        } else {
            unescaped.push(ch);
        }
    }
    let collapsed: String = unescaped.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, MAX_LABEL_CHARS)
}

/// Sanitizes an arbitrary SNI title/id string for safe single-line TUI display.
#[must_use]
pub fn sanitize_tray_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, MAX_LABEL_CHARS)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(take).collect();
    out.push('…');
    out
}

fn prop_bool(props: &HashMap<String, OwnedVariant>, key: &str) -> Option<bool> {
    let val = props.get(key)?;
    bool::try_from(val).ok()
}

fn prop_i32(props: &HashMap<String, OwnedVariant>, key: &str) -> Option<i32> {
    let val = props.get(key)?;
    i32::try_from(val).ok()
}

fn prop_str<'a>(props: &'a HashMap<String, OwnedVariant>, key: &str) -> Option<&'a str> {
    let val = props.get(key)?;
    <&str>::try_from(val).ok()
}

/// Decodes a `zbus` `OwnedVariant` representing a DBusMenu layout tuple `(i, a{sv}, av)` into
/// a [`RawMenuNode`], with strict depth guarding so malformed D-Bus payloads never panic.
#[must_use]
pub fn parse_raw_menu_value(value: OwnedVariant, depth: u8) -> Option<RawMenuNode> {
    if depth > DBUSMENU_MAX_DEPTH + 1 {
        return None;
    }
    let (id, properties, raw_children): (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>) =
        value.try_into().ok()?;
    let mut children = Vec::new();
    for child_val in raw_children {
        if let Some(child) = parse_raw_menu_value(child_val, depth + 1) {
            children.push(child);
        }
    }
    Some(RawMenuNode {
        id,
        properties,
        children,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::{OwnedVariant, Variant};

    use super::{
        RawMenuNode, TRAY_ICON_SIZE, TRAY_MAX_VISIBLE, ToggleKind, TrayIconCache, TrayItem,
        TrayState, TrayStatus, argb32_to_mask, clean_menu_label, fallback_badge, flatten_dbusmenu,
        parse_sni_service, pixmaps_to_mask,
    };

    fn dummy_item(idx: usize, status: TrayStatus) -> TrayItem {
        TrayItem {
            key: format!(":1.{idx}/StatusNotifierItem"),
            bus_name: format!(":1.{idx}"),
            object_path: "/StatusNotifierItem".to_owned(),
            id: format!("app-{idx}"),
            title: format!("App {idx}"),
            badge: format!("A{idx}"),
            status,
            icon: None,
            menu_path: Some("/MenuBar".to_owned()),
            item_is_menu: false,
        }
    }

    #[test]
    fn fallback_badge_produces_two_letter_uppercase_codes() {
        assert_eq!(fallback_badge("obs", "OBS Studio"), "OB");
        assert_eq!(fallback_badge("steam", "Steam"), "ST");
        assert_eq!(fallback_badge("keepassxc", "KeePassXC"), "KP");
        assert_eq!(fallback_badge("syncthing", "Syncthing"), "SY");
        assert_eq!(fallback_badge("org.obsproject.Studio", ""), "ST");
        assert_eq!(fallback_badge("", "   "), "??");
        assert_eq!(fallback_badge("x", ""), "X");
    }

    #[test]
    fn parse_sni_service_handles_all_three_registration_conventions() {
        assert_eq!(
            parse_sni_service("/org/ayatana/NotificationItem/obs", Some(":1.42")),
            Some((
                ":1.42".to_owned(),
                "/org/ayatana/NotificationItem/obs".to_owned()
            ))
        );
        assert_eq!(
            parse_sni_service(":1.55", None),
            Some((":1.55".to_owned(), "/StatusNotifierItem".to_owned()))
        );
        assert_eq!(
            parse_sni_service(":1.77/MenuItem", None),
            Some((":1.77".to_owned(), "/MenuItem".to_owned()))
        );
        assert_eq!(parse_sni_service("/StatusNotifierItem", None), None);
        assert_eq!(parse_sni_service("   ", Some(":1.42")), None);
    }

    #[test]
    fn argb32_pixmap_converts_to_16x16_monochrome_mask_and_rejects_malformed() {
        // 32x32 ARGB32 with top-left quadrant opaque white and the rest transparent.
        let (w, h) = (32usize, 32usize);
        let mut bytes = vec![0u8; w * h * 4];
        for y in 0..16 {
            for x in 0..16 {
                let off = (y * w + x) * 4;
                bytes[off] = 0xFF; // A
                bytes[off + 1] = 0xFF; // R
                bytes[off + 2] = 0xFF; // G
                bytes[off + 3] = 0xFF; // B
            }
        }
        let mask = argb32_to_mask(w, h, &bytes).expect("valid 32x32 ARGB32 mask");
        assert_eq!(mask.alpha.len(), TRAY_ICON_SIZE * TRAY_ICON_SIZE);
        assert_eq!(mask.alpha_at(0, 0), 0xFF);
        assert_eq!(mask.alpha_at(7, 7), 0xFF);
        assert_eq!(mask.alpha_at(8, 8), 0x00);
        assert_eq!(mask.alpha_at(15, 15), 0x00);

        // Malformed inputs return None without panicking.
        assert_eq!(argb32_to_mask(0, 16, &[]), None);
        assert_eq!(argb32_to_mask(16, 16, &[0u8; 10]), None);
        assert_eq!(
            pixmaps_to_mask(&[(-4, 16, vec![0; 64]), (16, 16, vec![0; 16 * 16 * 4])]),
            None
        );
    }

    #[test]
    fn icon_cache_is_strictly_bounded() {
        let mut cache = TrayIconCache::new(3);
        let mask = super::IconMask { alpha: [0xFF; 256] };
        cache.insert("a".to_owned(), Some(mask));
        cache.insert("b".to_owned(), Some(mask));
        cache.insert("c".to_owned(), None);
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.get("a"), Some(Some(mask)));
        assert_eq!(cache.get("c"), Some(None));

        // Inserting a 4th key evicts the oldest ("a").
        cache.insert("d".to_owned(), Some(mask));
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.get("b"), Some(Some(mask)));
        assert_eq!(cache.get("d"), Some(Some(mask)));
    }

    fn node(
        id: i32,
        label: Option<&str>,
        enabled: Option<bool>,
        visible: Option<bool>,
        kind: Option<&str>,
        toggle: Option<(&str, i32)>,
        children: Vec<RawMenuNode>,
    ) -> RawMenuNode {
        let mut props: HashMap<String, OwnedVariant> = HashMap::new();
        if let Some(l) = label
            && let Ok(v) = OwnedVariant::try_from(Variant::from(l))
        {
            props.insert("label".to_owned(), v);
        }
        if let Some(e) = enabled {
            props.insert("enabled".to_owned(), OwnedVariant::from(e));
        }
        if let Some(v) = visible {
            props.insert("visible".to_owned(), OwnedVariant::from(v));
        }
        if let Some(k) = kind
            && let Ok(v) = OwnedVariant::try_from(Variant::from(k))
        {
            props.insert("type".to_owned(), v);
        }
        if let Some((tt, ts)) = toggle
            && let Ok(v) = OwnedVariant::try_from(Variant::from(tt))
        {
            props.insert("toggle-type".to_owned(), v);
            props.insert("toggle-state".to_owned(), OwnedVariant::from(ts));
        }
        RawMenuNode {
            id,
            properties: props,
            children,
        }
    }

    #[test]
    fn flatten_dbusmenu_filters_hidden_and_collapses_separators() {
        let root = node(
            0,
            None,
            None,
            None,
            None,
            None,
            vec![
                // Leading separator must be dropped.
                node(1, None, None, None, Some("separator"), None, vec![]),
                node(
                    2,
                    Some("_Show Window"),
                    Some(true),
                    Some(true),
                    None,
                    None,
                    vec![],
                ),
                // Hidden item (and its child) must be skipped.
                node(
                    3,
                    Some("Hidden"),
                    Some(true),
                    Some(false),
                    None,
                    None,
                    vec![node(
                        4,
                        Some("Hidden Child"),
                        None,
                        None,
                        None,
                        None,
                        vec![],
                    )],
                ),
                // Duplicate separators collapse to one.
                node(5, None, None, None, Some("separator"), None, vec![]),
                node(6, None, None, None, Some("separator"), None, vec![]),
                node(
                    7,
                    Some("Auto__Start"),
                    Some(true),
                    None,
                    None,
                    Some(("checkmark", 1)),
                    vec![],
                ),
                node(
                    8,
                    Some("Disabled Action"),
                    Some(false),
                    None,
                    None,
                    None,
                    vec![],
                ),
                // Trailing separator must be dropped.
                node(9, None, None, None, Some("separator"), None, vec![]),
            ],
        );

        let flat = flatten_dbusmenu(&root);
        assert_eq!(flat.len(), 4);
        assert_eq!(flat[0].label, "Show Window");
        assert!(flat[0].is_selectable());
        assert!(flat[1].is_separator);
        assert!(!flat[1].is_selectable());
        assert_eq!(flat[2].label, "Auto_Start");
        assert_eq!(flat[2].toggle_kind, Some(ToggleKind::Checkmark));
        assert_eq!(flat[2].toggle_state, Some(true));
        assert_eq!(flat[3].label, "Disabled Action");
        assert!(!flat[3].enabled);
        assert!(!flat[3].is_selectable());
        assert_eq!(clean_menu_label("_File  __Test\n"), "File _Test");
    }

    #[test]
    fn tray_state_visible_limit_hidden_count_and_needs_attention() {
        let mut state = TrayState::default();
        assert!(state.is_empty());
        assert_eq!(state.hidden_count(), 0);

        for i in 0..(TRAY_MAX_VISIBLE + 2) {
            let status = if i == 1 {
                TrayStatus::NeedsAttention
            } else {
                TrayStatus::Active
            };
            assert!(state.upsert(dummy_item(i, status)));
        }
        assert_eq!(state.visible_items().len(), TRAY_MAX_VISIBLE);
        assert_eq!(state.hidden_items().len(), 2);
        assert_eq!(state.hidden_count(), 2);
        assert!(state.visible_items()[1].status.needs_attention());
        assert!(!state.visible_items()[0].status.needs_attention());

        // Removing an item updates counts cleanly.
        assert!(state.remove(":1.0/StatusNotifierItem"));
        assert_eq!(state.hidden_count(), 1);
    }
}
