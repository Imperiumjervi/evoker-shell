//! Pure MPRIS2 (`org.mpris.MediaPlayer2.*`) state, player selection, monotonic progress
//! extrapolation, metadata parsing, and bounded cover-art decoding.
//!
//! Runs over the shared `zbus` session D-Bus connection in [`super::session_bus`] with zero
//! polling of `Position` and zero native MPD protocol (`mpd-mpris` enters via MPRIS).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use image::imageops::FilterType;
use zbus::{OwnedObjectPath, OwnedVariant};

/// Well-known bus prefix for MPRIS2 media players.
pub const MPRIS_BUS_PREFIX: &str = "org.mpris.MediaPlayer2.";

/// Standard MPRIS2 object path.
pub const MPRIS_OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";

/// Root MPRIS2 interface (`Identity`, etc.).
pub const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";

/// Player MPRIS2 interface (`PlaybackStatus`, `Metadata`, `Seeked`, controls).
pub const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";

/// Standard D-Bus properties interface for `PropertiesChanged`.
pub const DBUS_PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

/// Maximum cover file size read from local disk (`2 MiB`, matching `HttpClient` image cap).
const MAX_LOCAL_COVER_BYTES: u64 = 2 * 1024 * 1024;

/// Maximum sanitized length for single-line metadata fields.
const MAX_META_CHARS: usize = 160;

/// MPRIS playback status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlaybackStatus {
    /// Parses an MPRIS `PlaybackStatus` string safely (unknown values default to `Stopped`).
    #[must_use]
    pub fn from_mpris_str(raw: &str) -> Self {
        match raw.trim() {
            "Playing" => Self::Playing,
            "Paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }

    /// Compact ASCII indicator for bars and popups (guaranteed present in JetBrains Mono).
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Playing => ">",
            Self::Paused => "||",
            Self::Stopped => "[]",
        }
    }

    /// Human-readable status label in Spanish TUI style.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Playing => "REPRODUCIENDO",
            Self::Paused => "PAUSADO",
            Self::Stopped => "DETENIDO",
        }
    }
}

/// Sanitized track metadata extracted from `org.mpris.MediaPlayer2.Player.Metadata`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackMetadata {
    pub track_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: Option<String>,
    pub url: Option<String>,
    pub length_us: Option<u64>,
}

impl TrackMetadata {
    /// Stable identity key for detecting track changes and caching lyrics.
    #[must_use]
    pub fn track_key(&self) -> String {
        let len = self.length_us.unwrap_or(0) / 1_000_000;
        format!(
            "{}|{}|{}|{}|{}|{len}",
            self.track_id.as_deref().unwrap_or(""),
            self.artist,
            self.title,
            self.album,
            self.url.as_deref().unwrap_or("")
        )
    }

    /// Returns `true` when at least a title or artist is present.
    #[must_use]
    pub fn has_title(&self) -> bool {
        !self.title.is_empty()
    }
}

/// Action capabilities advertised by an MPRIS2 player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerCapabilities {
    pub can_go_next: bool,
    pub can_go_previous: bool,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_control: bool,
}

impl PlayerCapabilities {
    /// Whether toggling play/pause is supported.
    ///
    /// Allows `PlayPause` whenever any of `CanControl`, `CanPlay`, or `CanPause` is advertised,
    /// avoiding false lockouts on players with partial capability flags (e.g. `mpd-mpris`).
    #[must_use]
    pub const fn can_play_pause(self, _status: PlaybackStatus) -> bool {
        self.can_control || self.can_play || self.can_pause
    }
}

/// Partial capability updates received in a `PropertiesChanged` signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PartialCapabilities {
    pub can_go_next: Option<bool>,
    pub can_go_previous: Option<bool>,
    pub can_play: Option<bool>,
    pub can_pause: Option<bool>,
    pub can_control: Option<bool>,
}

impl PartialCapabilities {
    fn is_empty(self) -> bool {
        self.can_go_next.is_none()
            && self.can_go_previous.is_none()
            && self.can_play.is_none()
            && self.can_pause.is_none()
            && self.can_control.is_none()
    }
}

/// Partial property update decoded from `org.freedesktop.DBus.Properties.PropertiesChanged`.
#[derive(Debug, Clone, PartialEq)]
pub struct MprisPropertiesPatch {
    pub status: Option<PlaybackStatus>,
    pub metadata: Option<TrackMetadata>,
    pub capabilities: PartialCapabilities,
    pub position_us: Option<u64>,
    pub rate: Option<f64>,
}

impl MprisPropertiesPatch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.status.is_none()
            && self.metadata.is_none()
            && self.capabilities.is_empty()
            && self.position_us.is_none()
            && self.rate.is_none()
    }
}

/// Complete snapshot of one MPRIS2 player tracked in [`MprisState`].
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    pub bus_name: String,
    pub identity: String,
    pub status: PlaybackStatus,
    pub metadata: TrackMetadata,
    pub capabilities: PlayerCapabilities,
    pub position_us: u64,
    pub position_anchor: Instant,
    pub rate: f64,
    pub last_active_seq: u64,
}

impl PlayerSnapshot {
    /// Short name derived from `org.mpris.MediaPlayer2.<short>` (stripping `.instanceNNN`).
    #[must_use]
    pub fn short_name(&self) -> &str {
        let stripped = self
            .bus_name
            .strip_prefix(MPRIS_BUS_PREFIX)
            .unwrap_or(&self.bus_name);
        stripped.split('.').next().unwrap_or(stripped)
    }

    /// Extrapolates the current playback position in microseconds using a monotonic [`Instant`].
    ///
    /// Performs zero D-Bus calls: advances from `position_anchor` while `Playing`, stays frozen
    /// while `Paused` or `Stopped`, and clamps to `metadata.length_us` when known.
    #[must_use]
    pub fn extrapolated_position_us(&self, now: Instant) -> u64 {
        if self.status != PlaybackStatus::Playing {
            return clamp_to_length(self.position_us, self.metadata.length_us);
        }
        let elapsed = now.saturating_duration_since(self.position_anchor);
        let rate = if self.rate.is_finite() && self.rate > 0.0 {
            self.rate
        } else {
            1.0
        };
        let elapsed_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let delta_us = if (rate - 1.0).abs() < f64::EPSILON {
            elapsed_us
        } else {
            (elapsed_us as f64 * rate).clamp(0.0, u64::MAX as f64) as u64
        };
        clamp_to_length(
            self.position_us.saturating_add(delta_us),
            self.metadata.length_us,
        )
    }
}

fn clamp_to_length(pos_us: u64, length_us: Option<u64>) -> u64 {
    match length_us {
        Some(len) if len > 0 => pos_us.min(len),
        _ => pos_us,
    }
}

/// Events emitted by the session D-Bus worker into the `calloop` main loop.
#[derive(Debug, Clone, PartialEq)]
pub enum MprisEvent {
    PlayerUpsert(Box<PlayerSnapshot>),
    PlayerRemoved {
        bus_name: String,
    },
    PropertiesChanged {
        bus_name: String,
        patch: Box<MprisPropertiesPatch>,
    },
    Seeked {
        bus_name: String,
        position_us: u64,
    },
}

/// Playback commands dispatched from `calloop` to the session D-Bus worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MprisCommand {
    PlayPause {
        bus_name: String,
    },
    Next {
        bus_name: String,
    },
    Previous {
        bus_name: String,
    },
    Refresh {
        bus_name: String,
    },
    SeekTo {
        bus_name: String,
        track_id: Option<String>,
        target_us: u64,
        current_us: u64,
    },
}

/// Returns `true` when a `PropertiesChanged` signal should trigger an immediate asynchronous
/// `refresh_player` to fetch authoritative `Metadata`, `PlaybackStatus`, `Capabilities`, and
/// `Position`.
#[must_use]
pub fn properties_changed_needs_refresh(
    patch: &MprisPropertiesPatch,
    invalidated: &[String],
    metadata_key_present: bool,
) -> bool {
    if invalidated.iter().any(|prop| {
        matches!(
            prop.as_str(),
            "Metadata"
                | "PlaybackStatus"
                | "CanGoNext"
                | "CanGoPrevious"
                | "CanPlay"
                | "CanPause"
                | "CanControl"
        )
    }) {
        return true;
    }
    metadata_key_present || patch.metadata.is_some()
}

/// Summary of what changed on the active player after applying an [`MprisEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MprisChange {
    pub active_changed: bool,
    pub track_changed: bool,
    pub status_changed: bool,
    pub seeked: bool,
    pub art_changed: bool,
    pub ui_dirty: bool,
}

/// Pure multi-player MPRIS registry with deterministic active-player selection.
///
/// Selection precedence:
/// 1. `Playing` players first.
/// 2. Most recently active player (`last_active_seq`).
/// 3. Configured `[media].player_priority` order.
/// 4. Deterministic lexicographical `bus_name` fallback.
#[derive(Debug, Default, Clone)]
pub struct MprisState {
    players: HashMap<String, PlayerSnapshot>,
    priority: Vec<String>,
    next_seq: u64,
    active_bus_name: Option<String>,
}

impl MprisState {
    #[must_use]
    pub fn new(player_priority: Vec<String>) -> Self {
        Self {
            players: HashMap::new(),
            priority: normalize_priority(player_priority),
            next_seq: 0,
            active_bus_name: None,
        }
    }

    /// Updates `[media].player_priority` (e.g. on `evoker ctl reload`) and re-evaluates selection.
    pub fn set_priority(&mut self, player_priority: Vec<String>) -> bool {
        self.priority = normalize_priority(player_priority);
        let prev = self.active_bus_name.clone();
        self.recompute_active();
        prev != self.active_bus_name
    }

    /// Clears all tracked players (used on shutdown).
    pub fn clear(&mut self) {
        self.players.clear();
        self.active_bus_name = None;
    }

    /// Currently selected active player, if any.
    #[must_use]
    pub fn active_player(&self) -> Option<&PlayerSnapshot> {
        self.active_bus_name
            .as_deref()
            .and_then(|name| self.players.get(name))
    }

    /// Compact label for `bar-bottom`, or `None` when no MPRIS player is present.
    #[must_use]
    pub fn bar_label(&self, max_chars: usize) -> Option<String> {
        let player = self.active_player()?;
        Some(format_bar_label(player, max_chars))
    }

    /// Applies an [`MprisEvent`] at monotonic timestamp `now` and reports what changed.
    pub fn apply_event(&mut self, event: MprisEvent, now: Instant) -> MprisChange {
        let prev_active = self.active_bus_name.clone();
        let prev_track = self.active_player().map(|p| p.metadata.track_key());
        let prev_status = self.active_player().map(|p| p.status);
        let prev_art = self
            .active_player()
            .and_then(|p| p.metadata.art_url.clone());

        let mut seeked_bus: Option<String> = None;
        let mut touched_active = false;

        match event {
            MprisEvent::PlayerUpsert(mut snap) => {
                snap.position_anchor = now;
                if snap.status == PlaybackStatus::Playing {
                    self.next_seq = self.next_seq.saturating_add(1);
                    snap.last_active_seq = self.next_seq;
                } else if let Some(existing) = self.players.get(&snap.bus_name) {
                    snap.last_active_seq = existing.last_active_seq;
                }
                let bus = snap.bus_name.clone();
                self.players.insert(bus.clone(), *snap);
                if prev_active.as_deref() == Some(bus.as_str()) {
                    touched_active = true;
                }
            }
            MprisEvent::PlayerRemoved { bus_name } => {
                if self.players.remove(&bus_name).is_some()
                    && prev_active.as_deref() == Some(bus_name.as_str())
                {
                    touched_active = true;
                }
            }
            MprisEvent::PropertiesChanged { bus_name, patch } => {
                if let Some(player) = self.players.get_mut(&bus_name) {
                    let old_status = player.status;
                    let old_track = player.metadata.track_key();

                    if let Some(new_rate) = patch.rate
                        && new_rate.is_finite()
                        && new_rate > 0.0
                    {
                        player.position_us = player.extrapolated_position_us(now);
                        player.position_anchor = now;
                        player.rate = new_rate;
                    }

                    if let Some(new_status) = patch.status
                        && new_status != old_status
                    {
                        if old_status == PlaybackStatus::Playing {
                            player.position_us = player.extrapolated_position_us(now);
                        }
                        player.position_anchor = now;
                        player.status = new_status;
                        if new_status == PlaybackStatus::Playing {
                            self.next_seq = self.next_seq.saturating_add(1);
                            player.last_active_seq = self.next_seq;
                        }
                    }

                    if let Some(new_meta) = patch.metadata {
                        let track_changed = new_meta.track_key() != old_track;
                        player.metadata = new_meta;
                        if track_changed && patch.position_us.is_none() {
                            player.position_us = 0;
                            player.position_anchor = now;
                        }
                        if player.status == PlaybackStatus::Playing {
                            self.next_seq = self.next_seq.saturating_add(1);
                            player.last_active_seq = self.next_seq;
                        }
                    }

                    if let Some(pos) = patch.position_us {
                        player.position_us = clamp_to_length(pos, player.metadata.length_us);
                        player.position_anchor = now;
                    }

                    if let Some(v) = patch.capabilities.can_go_next {
                        player.capabilities.can_go_next = v;
                    }
                    if let Some(v) = patch.capabilities.can_go_previous {
                        player.capabilities.can_go_previous = v;
                    }
                    if let Some(v) = patch.capabilities.can_play {
                        player.capabilities.can_play = v;
                    }
                    if let Some(v) = patch.capabilities.can_pause {
                        player.capabilities.can_pause = v;
                    }
                    if let Some(v) = patch.capabilities.can_control {
                        player.capabilities.can_control = v;
                    }

                    if prev_active.as_deref() == Some(bus_name.as_str()) {
                        touched_active = true;
                    }
                }
            }
            MprisEvent::Seeked {
                bus_name,
                position_us,
            } => {
                if let Some(player) = self.players.get_mut(&bus_name) {
                    player.position_us = clamp_to_length(position_us, player.metadata.length_us);
                    player.position_anchor = now;
                    seeked_bus = Some(bus_name);
                }
            }
        }

        self.recompute_active();

        let active_changed = prev_active != self.active_bus_name;
        let new_track = self.active_player().map(|p| p.metadata.track_key());
        let new_status = self.active_player().map(|p| p.status);
        let new_art = self
            .active_player()
            .and_then(|p| p.metadata.art_url.clone());

        let track_changed = active_changed || prev_track != new_track;
        let status_changed = active_changed || prev_status != new_status;
        let art_changed = active_changed || prev_art != new_art;
        let seeked = seeked_bus
            .as_deref()
            .is_some_and(|b| self.active_bus_name.as_deref() == Some(b));
        let ui_dirty =
            active_changed || track_changed || status_changed || seeked || touched_active;

        MprisChange {
            active_changed,
            track_changed,
            status_changed,
            seeked,
            art_changed,
            ui_dirty,
        }
    }

    fn recompute_active(&mut self) {
        self.active_bus_name = self
            .players
            .values()
            .max_by(|a, b| self.compare_players(a, b))
            .map(|p| p.bus_name.clone());
    }

    fn compare_players(&self, a: &PlayerSnapshot, b: &PlayerSnapshot) -> Ordering {
        let a_playing = a.status == PlaybackStatus::Playing;
        let b_playing = b.status == PlaybackStatus::Playing;
        a_playing
            .cmp(&b_playing)
            .then_with(|| a.last_active_seq.cmp(&b.last_active_seq))
            .then_with(|| {
                // Lower priority rank wins, so reverse comparison for `max_by`.
                self.priority_rank(b).cmp(&self.priority_rank(a))
            })
            .then_with(|| b.bus_name.cmp(&a.bus_name))
    }

    fn priority_rank(&self, player: &PlayerSnapshot) -> usize {
        if self.priority.is_empty() {
            return usize::MAX;
        }
        let short = player.short_name().to_ascii_lowercase();
        let identity = player.identity.to_ascii_lowercase();
        let full = player.bus_name.to_ascii_lowercase();
        self.priority
            .iter()
            .position(|entry| *entry == short || *entry == identity || *entry == full)
            .unwrap_or(usize::MAX)
    }
}

fn normalize_priority(raw: Vec<String>) -> Vec<String> {
    raw.into_iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Decodes a `Metadata` `a{sv}` map from D-Bus into [`TrackMetadata`] without panicking.
#[must_use]
pub fn parse_metadata_map(map: &HashMap<String, OwnedVariant>) -> TrackMetadata {
    let track_id = map.get("mpris:trackid").and_then(|v| {
        if let Ok(path) = <&zbus::ObjectPath<'_>>::try_from(v) {
            Some(path.as_str().to_owned())
        } else if let Ok(path) = OwnedObjectPath::try_from(v.clone()) {
            Some(path.as_str().to_owned())
        } else {
            <&str>::try_from(v).ok().map(str::to_owned)
        }
    });

    let title = map
        .get("xesam:title")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(sanitize_media_text)
        .unwrap_or_default();

    let artist = map
        .get("xesam:artist")
        .and_then(|v| {
            if let Ok(list) = Vec::<String>::try_from(v.clone()) {
                let joined = list
                    .into_iter()
                    .map(|s| sanitize_media_text(&s))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                if joined.is_empty() {
                    None
                } else {
                    Some(joined)
                }
            } else {
                <&str>::try_from(v).ok().map(sanitize_media_text)
            }
        })
        .unwrap_or_default();

    let album = map
        .get("xesam:album")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(sanitize_media_text)
        .unwrap_or_default();

    let art_url = map
        .get("mpris:artUrl")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let url = map
        .get("xesam:url")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let length_us = map.get("mpris:length").and_then(variant_to_nonneg_u64);

    TrackMetadata {
        track_id,
        title,
        artist,
        album,
        art_url,
        url,
        length_us,
    }
}

/// Decodes a `PropertiesChanged` `a{sv}` map for `org.mpris.MediaPlayer2.Player`.
#[must_use]
pub fn parse_player_properties_patch(
    changed: &HashMap<String, OwnedVariant>,
) -> MprisPropertiesPatch {
    let status = changed
        .get("PlaybackStatus")
        .and_then(|v| <&str>::try_from(v).ok())
        .map(PlaybackStatus::from_mpris_str);

    let metadata = changed
        .get("Metadata")
        .and_then(|v| HashMap::<String, OwnedVariant>::try_from(v.clone()).ok())
        .map(|m| parse_metadata_map(&m));

    let capabilities = PartialCapabilities {
        can_go_next: changed
            .get("CanGoNext")
            .and_then(|v| bool::try_from(v).ok()),
        can_go_previous: changed
            .get("CanGoPrevious")
            .and_then(|v| bool::try_from(v).ok()),
        can_play: changed.get("CanPlay").and_then(|v| bool::try_from(v).ok()),
        can_pause: changed.get("CanPause").and_then(|v| bool::try_from(v).ok()),
        can_control: changed
            .get("CanControl")
            .and_then(|v| bool::try_from(v).ok()),
    };

    let position_us = changed.get("Position").and_then(variant_to_nonneg_u64);
    let rate = changed.get("Rate").and_then(|v| f64::try_from(v).ok());

    MprisPropertiesPatch {
        status,
        metadata,
        capabilities,
        position_us,
        rate,
    }
}

fn variant_to_nonneg_u64(val: &OwnedVariant) -> Option<u64> {
    if let Ok(v) = i64::try_from(val) {
        return u64::try_from(v).ok();
    }
    if let Ok(v) = u64::try_from(val) {
        return Some(v);
    }
    if let Ok(v) = i32::try_from(val) {
        return u64::try_from(v).ok();
    }
    if let Ok(v) = u32::try_from(val) {
        return Some(u64::from(v));
    }
    None
}

/// Sanitizes arbitrary media text for safe single-line TUI display.
#[must_use]
pub fn sanitize_media_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_utf8_chars(&collapsed, MAX_META_CHARS)
}

/// Truncates `input` safely on UTF-8 character boundaries to at most `max_chars` characters.
#[must_use]
pub fn truncate_utf8_chars(input: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(take).collect();
    out.push('…');
    out
}

/// Formats a compact event-driven label for `bar-bottom` (UTF-8 safe truncation).
#[must_use]
pub fn format_bar_label(player: &PlayerSnapshot, max_chars: usize) -> String {
    let icon = player.status.icon();
    let text = if !player.metadata.title.is_empty() && !player.metadata.artist.is_empty() {
        format!("{} - {}", player.metadata.title, player.metadata.artist)
    } else if !player.metadata.title.is_empty() {
        player.metadata.title.clone()
    } else if !player.identity.is_empty() {
        player.identity.clone()
    } else {
        player.short_name().to_owned()
    };
    let budget = max_chars.saturating_sub(2);
    let short = truncate_utf8_chars(&text, budget);
    if short.is_empty() {
        icon.to_owned()
    } else {
        format!("{icon} {short}")
    }
}

/// Formats microseconds as `mm:ss` (or `h:mm:ss` if >= 1 hour).
#[must_use]
pub fn format_duration_mmss(us: u64) -> String {
    let total_secs = us / 1_000_000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

/// Decodes a `file://` URL (including percent-encoding such as `%20`, `%C3%A1`) into a local path.
///
/// Rejects non-`file://` URLs, non-local hosts, NUL bytes, and invalid UTF-8 sequences.
#[must_use]
pub fn percent_decode_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let path_part = if let Some(local) = rest.strip_prefix("localhost/") {
        format!("/{local}")
    } else if rest.starts_with('/') {
        rest.to_owned()
    } else {
        return None;
    };

    // Strip any trailing query or fragment.
    let clean = path_part.split(['?', '#']).next().unwrap_or(&path_part);
    let bytes = percent_decode_bytes(clean.as_bytes())?;
    if bytes.contains(&0) {
        return None;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    if decoded.is_empty() {
        return None;
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode_bytes(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%' {
            if i + 2 >= input.len() {
                return None;
            }
            let hi = hex_val(input[i + 1])?;
            let lo = hex_val(input[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
    Some(out)
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Compact premultiplied-RGBA cover art resized to at most `cover_max_px × cover_max_px`.
///
/// Kept only inside the open `evoker:media` popup and dropped immediately on close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub width: u32,
    pub height: u32,
    pub premul_rgba: Vec<u8>,
}

/// Decodes and resizes cover image bytes (PNG/JPEG/WebP) to fit within `max_px × max_px`.
#[must_use]
pub fn decode_cover_bytes(bytes: &[u8], max_px: u32) -> Option<CoverImage> {
    let cap = max_px.clamp(16, 256);
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > cap || img.height() > cap {
        img.resize(cap, cap, FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let width = rgba.width();
    let height = rgba.height();
    if width == 0 || height == 0 {
        return None;
    }
    let mut premul = Vec::with_capacity(rgba.as_raw().len());
    for px in rgba.as_raw().as_chunks::<4>().0 {
        let a = u16::from(px[3]);
        let r = u8::try_from((u16::from(px[0]) * a + 127) / 255).unwrap_or(0);
        let g = u8::try_from((u16::from(px[1]) * a + 127) / 255).unwrap_or(0);
        let b = u8::try_from((u16::from(px[2]) * a + 127) / 255).unwrap_or(0);
        premul.extend_from_slice(&[r, g, b, px[3]]);
    }
    Some(CoverImage {
        width,
        height,
        premul_rgba: premul,
    })
}

/// Loads and resizes a local cover art file (`<= 2 MiB`) without panicking.
#[must_use]
pub fn load_local_cover(path: &Path, max_px: u32) -> Option<CoverImage> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LOCAL_COVER_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    decode_cover_bytes(&bytes, max_px)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use zbus::OwnedVariant;

    use super::{
        MprisEvent, MprisPropertiesPatch, MprisState, PartialCapabilities, PlaybackStatus,
        PlayerCapabilities, PlayerSnapshot, TrackMetadata, format_bar_label, format_duration_mmss,
        parse_metadata_map, percent_decode_file_url, properties_changed_needs_refresh,
        truncate_utf8_chars,
    };

    fn make_player(bus: &str, status: PlaybackStatus, title: &str, now: Instant) -> PlayerSnapshot {
        PlayerSnapshot {
            bus_name: format!("org.mpris.MediaPlayer2.{bus}"),
            identity: bus.to_owned(),
            status,
            metadata: TrackMetadata {
                track_id: Some(format!("/track/{title}")),
                title: title.to_owned(),
                artist: "Artist".to_owned(),
                album: "Album".to_owned(),
                art_url: None,
                url: None,
                length_us: Some(180_000_000),
            },
            capabilities: PlayerCapabilities {
                can_go_next: true,
                can_go_previous: true,
                can_play: true,
                can_pause: true,
                can_control: true,
            },
            position_us: 10_000_000,
            position_anchor: now,
            rate: 1.0,
            last_active_seq: 0,
        }
    }

    #[test]
    fn selects_playing_first_then_last_active_then_player_priority() {
        let now = Instant::now();
        let mut state = MprisState::new(vec!["mpd".to_owned(), "spotify".to_owned()]);

        // Both paused at startup -> `player_priority` picks `mpd`.
        state.apply_event(
            MprisEvent::PlayerUpsert(Box::new(make_player(
                "spotify",
                PlaybackStatus::Paused,
                "Track S",
                now,
            ))),
            now,
        );
        state.apply_event(
            MprisEvent::PlayerUpsert(Box::new(make_player(
                "mpd",
                PlaybackStatus::Paused,
                "Track M",
                now,
            ))),
            now,
        );
        assert_eq!(
            state.active_player().map(PlayerSnapshot::short_name),
            Some("mpd")
        );

        // `spotify` starts playing -> Playing wins over priority.
        let t1 = now + Duration::from_secs(1);
        state.apply_event(
            MprisEvent::PropertiesChanged {
                bus_name: "org.mpris.MediaPlayer2.spotify".to_owned(),
                patch: Box::new(MprisPropertiesPatch {
                    status: Some(PlaybackStatus::Playing),
                    metadata: None,
                    capabilities: PartialCapabilities::default(),
                    position_us: None,
                    rate: None,
                }),
            },
            t1,
        );
        assert_eq!(
            state.active_player().map(PlayerSnapshot::short_name),
            Some("spotify")
        );

        // `spotify` pauses -> it is still the most recently active player (`last_active_seq` > `mpd`).
        let t2 = t1 + Duration::from_secs(2);
        state.apply_event(
            MprisEvent::PropertiesChanged {
                bus_name: "org.mpris.MediaPlayer2.spotify".to_owned(),
                patch: Box::new(MprisPropertiesPatch {
                    status: Some(PlaybackStatus::Paused),
                    metadata: None,
                    capabilities: PartialCapabilities::default(),
                    position_us: None,
                    rate: None,
                }),
            },
            t2,
        );
        assert_eq!(
            state.active_player().map(PlayerSnapshot::short_name),
            Some("spotify")
        );
    }

    #[test]
    fn extrapolates_position_monotonically_and_resyncs_on_seeked_and_pause() {
        let t0 = Instant::now();
        let mut state = MprisState::new(Vec::new());
        state.apply_event(
            MprisEvent::PlayerUpsert(Box::new(make_player(
                "mpd",
                PlaybackStatus::Playing,
                "Song",
                t0,
            ))),
            t0,
        );

        // 5 seconds later while Playing: 10s + 5s = 15s.
        let t1 = t0 + Duration::from_secs(5);
        let pos1 = state
            .active_player()
            .map(|p| p.extrapolated_position_us(t1));
        assert_eq!(pos1, Some(15_000_000));

        // Seeked to 42s at t1.
        let ch = state.apply_event(
            MprisEvent::Seeked {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
                position_us: 42_000_000,
            },
            t1,
        );
        assert!(ch.seeked);

        // 3 seconds later -> 45s.
        let t2 = t1 + Duration::from_secs(3);
        assert_eq!(
            state
                .active_player()
                .map(|p| p.extrapolated_position_us(t2)),
            Some(45_000_000)
        );

        // Pause at t2 freezes position at 45s even at t2 + 10s.
        state.apply_event(
            MprisEvent::PropertiesChanged {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
                patch: Box::new(MprisPropertiesPatch {
                    status: Some(PlaybackStatus::Paused),
                    metadata: None,
                    capabilities: PartialCapabilities::default(),
                    position_us: None,
                    rate: None,
                }),
            },
            t2,
        );
        let t3 = t2 + Duration::from_secs(10);
        assert_eq!(
            state
                .active_player()
                .map(|p| p.extrapolated_position_us(t3)),
            Some(45_000_000)
        );
    }

    #[test]
    fn handles_incomplete_metadata_utf8_truncation_and_file_url_decoding() {
        let mut raw = HashMap::<String, OwnedVariant>::new();
        if let Ok(v) = OwnedVariant::try_from(zbus::Variant::from("Canción 日本語\t\ncon control"))
        {
            raw.insert("xesam:title".to_owned(), v);
        }
        if let Ok(v) = OwnedVariant::try_from(zbus::Variant::from(-500i64)) {
            raw.insert("mpris:length".to_owned(), v);
        }
        let meta = parse_metadata_map(&raw);
        assert_eq!(meta.title, "Canción 日本語 con control");
        assert!(meta.artist.is_empty());
        assert_eq!(meta.length_us, None);

        assert_eq!(truncate_utf8_chars("Canción 日本語", 9), "Canción …");
        assert_eq!(format_duration_mmss(125_000_000), "02:05");
        assert_eq!(format_duration_mmss(3_661_000_000), "1:01:01");

        let now = Instant::now();
        let snap = make_player("mpd", PlaybackStatus::Playing, "Canción 日本語", now);
        assert!(format_bar_label(&snap, 16).starts_with("> "));

        assert_eq!(
            percent_decode_file_url("file:///home/user/M%C3%BAsica/01%20Song.flac"),
            Some(PathBuf::from("/home/user/Música/01 Song.flac"))
        );
        assert_eq!(percent_decode_file_url("https://example.com/a.jpg"), None);
        assert_eq!(percent_decode_file_url("file:///bad%00path"), None);
        assert_eq!(percent_decode_file_url("file:///broken%2"), None);
    }

    #[test]
    fn track_change_resets_position_anchor_art_and_invalidated_triggers_refresh() {
        let t0 = Instant::now();
        let mut state = MprisState::new(Vec::new());
        let mut initial = make_player("mpd", PlaybackStatus::Playing, "Track A", t0);
        initial.metadata.length_us = Some(353_000_000);
        initial.metadata.art_url = Some("file:///tmp/cover-a.jpg".to_owned());
        initial.position_us = 353_000_000;
        state.apply_event(MprisEvent::PlayerUpsert(Box::new(initial)), t0);

        let t1 = t0 + Duration::from_secs(10);
        let new_meta = TrackMetadata {
            track_id: Some("/track/Track B".to_owned()),
            title: "Track B".to_owned(),
            artist: "New Artist".to_owned(),
            album: "New Album".to_owned(),
            art_url: Some("file:///tmp/cover-b.jpg".to_owned()),
            url: Some("file:///music/b.flac".to_owned()),
            length_us: Some(175_000_000),
        };
        let change = state.apply_event(
            MprisEvent::PropertiesChanged {
                bus_name: "org.mpris.MediaPlayer2.mpd".to_owned(),
                patch: Box::new(MprisPropertiesPatch {
                    status: None,
                    metadata: Some(new_meta),
                    capabilities: PartialCapabilities::default(),
                    position_us: None,
                    rate: None,
                }),
            },
            t1,
        );
        assert!(change.track_changed);
        assert!(change.art_changed);
        assert!(change.ui_dirty);

        let Some(active) = state.active_player() else {
            panic!("expected active player after track change");
        };
        assert_eq!(active.metadata.title, "Track B");
        assert_eq!(
            active.metadata.art_url.as_deref(),
            Some("file:///tmp/cover-b.jpg")
        );
        assert_eq!(active.position_us, 0);
        assert_eq!(active.position_anchor, t1);
        assert_eq!(
            active.extrapolated_position_us(t1 + Duration::from_secs(4)),
            4_000_000
        );

        let empty_patch = MprisPropertiesPatch {
            status: None,
            metadata: None,
            capabilities: PartialCapabilities::default(),
            position_us: None,
            rate: None,
        };
        assert!(properties_changed_needs_refresh(
            &empty_patch,
            &["Metadata".to_owned()],
            false,
        ));
        assert!(properties_changed_needs_refresh(
            &empty_patch,
            &["PlaybackStatus".to_owned()],
            false,
        ));
        assert!(properties_changed_needs_refresh(&empty_patch, &[], true));
        assert!(!properties_changed_needs_refresh(
            &empty_patch,
            &["Volume".to_owned()],
            false,
        ));

        // Partial capabilities still allow PlayPause when any control/play/pause flag is set.
        let partial = PlayerCapabilities {
            can_go_next: true,
            can_go_previous: true,
            can_play: true,
            can_pause: false,
            can_control: false,
        };
        assert!(partial.can_play_pause(PlaybackStatus::Playing));
        assert!(partial.can_play_pause(PlaybackStatus::Paused));
        let none = PlayerCapabilities::default();
        assert!(!none.can_play_pause(PlaybackStatus::Playing));
    }
}
