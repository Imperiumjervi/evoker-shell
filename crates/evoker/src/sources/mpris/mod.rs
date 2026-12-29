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
    pub position_resynced: bool,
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
    ignored_live_wallpaper: Option<PathBuf>,
}

impl MprisState {
    #[must_use]
    pub fn new(player_priority: Vec<String>) -> Self {
        Self {
            players: HashMap::new(),
            priority: normalize_priority(player_priority),
            next_seq: 0,
            active_bus_name: None,
            ignored_live_wallpaper: None,
        }
    }

    /// Configures the active live-wallpaper video path so any MPRIS player playing it
    /// (e.g. `mpvpaper` with a user-installed `mpv-mpris` script) is ignored and never
    /// hijacks `Now Playing`, `LYRICS`, or `cava`.
    ///
    /// Returns `true` when the active player changed as a result.
    pub fn set_ignored_live_wallpaper(&mut self, path: Option<PathBuf>) -> bool {
        if self.ignored_live_wallpaper == path {
            return false;
        }
        self.ignored_live_wallpaper = path;
        let prev = self.active_bus_name.clone();
        self.recompute_active();
        prev != self.active_bus_name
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
        let mut resynced_bus: Option<String> = None;
        let mut touched_active = false;

        match event {
            MprisEvent::PlayerUpsert(mut snap) => {
                snap.position_anchor = now;
                if let Some(existing) = self.players.get(&snap.bus_name) {
                    let prev_extrap = existing.extrapolated_position_us(now);
                    if existing.metadata.track_key() != snap.metadata.track_key()
                        || prev_extrap.abs_diff(snap.position_us) > 500_000
                    {
                        resynced_bus = Some(snap.bus_name.clone());
                    }
                    if snap.status != PlaybackStatus::Playing {
                        snap.last_active_seq = existing.last_active_seq;
                    }
                }
                if snap.status == PlaybackStatus::Playing {
                    self.next_seq = self.next_seq.saturating_add(1);
                    snap.last_active_seq = self.next_seq;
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
                        let track_changed = new_meta.track_key() != old_track
                            || (new_meta.track_id.is_some()
                                && new_meta.track_id != player.metadata.track_id)
                            || new_meta.title != player.metadata.title
                            || new_meta.artist != player.metadata.artist;
                        player.metadata = new_meta;
                        if track_changed {
                            player.position_us = 0;
                            player.position_anchor = now;
                            resynced_bus = Some(bus_name.clone());
                        }
                        if player.status == PlaybackStatus::Playing {
                            self.next_seq = self.next_seq.saturating_add(1);
                            player.last_active_seq = self.next_seq;
                        }
                    }

                    if let Some(pos) = patch.position_us {
                        player.position_us = clamp_to_length(pos, player.metadata.length_us);
                        player.position_anchor = now;
                        resynced_bus = Some(bus_name.clone());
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
        let position_resynced = seeked
            || resynced_bus
                .as_deref()
                .is_some_and(|b| self.active_bus_name.as_deref() == Some(b));
        let ui_dirty = active_changed
            || track_changed
            || status_changed
            || seeked
            || position_resynced
            || touched_active;

        MprisChange {
            active_changed,
            track_changed,
            status_changed,
            seeked,
            position_resynced,
            art_changed,
            ui_dirty,
        }
    }

    fn recompute_active(&mut self) {
        let ignored = self.ignored_live_wallpaper.as_deref();
        self.active_bus_name = self
            .players
            .values()
            .filter(|p| !is_live_wallpaper_player(p, ignored))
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

/// Returns `true` when `player` identifies `mpvpaper` or is playing the active live wallpaper.
#[must_use]
pub fn is_live_wallpaper_player(
    player: &PlayerSnapshot,
    active_live_wallpaper: Option<&Path>,
) -> bool {
    let bus_lc = player.bus_name.to_ascii_lowercase();
    let id_lc = player.identity.to_ascii_lowercase();
    if bus_lc.contains("mpvpaper") || id_lc.contains("mpvpaper") {
        return true;
    }
    let Some(wp) = active_live_wallpaper else {
        return false;
    };
    if let Some(url) = player.metadata.url.as_deref() {
        if let Some(decoded) = percent_decode_file_url(url)
            && paths_refer_to_same_file(&decoded, wp)
        {
            return true;
        }
        if paths_refer_to_same_file(Path::new(url), wp) {
            return true;
        }
    }
    let is_mpv = player.short_name().eq_ignore_ascii_case("mpv") || id_lc == "mpv";
    if is_mpv
        && let Some(fname) = wp.file_name().and_then(|n| n.to_str())
        && !fname.is_empty()
        && player.metadata.title == fname
    {
        return true;
    }
    false
}

fn paths_refer_to_same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn normalize_priority(raw: Vec<String>) -> Vec<String> {
    raw.into_iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

mod metadata;
pub use self::metadata::*;

#[cfg(test)]
mod tests;
