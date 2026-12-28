//! Ephemeral Now Playing popup (`evoker:media`): TUI 100 % opaque (`r = 0`, `1 px` border),
//! cover art (`file://` / `https://`, resized to `cover_max_px`, freed on close), monotonic
//! progress bar, capability-aware playback controls, and shortcut to `evoker:lyrics`.

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::mpris::{
    CoverImage, PlaybackStatus, PlayerSnapshot, format_duration_mmss, truncate_utf8_chars,
};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:media` in pixels.
pub const MEDIA_POPUP_WIDTH: u32 = 368;

/// Logical height of `evoker:media` in pixels.
pub const MEDIA_POPUP_HEIGHT: u32 = 212;

/// Logical gap above `bar-bottom` (or the bottom screen edge when hidden).
pub const MEDIA_POPUP_BOTTOM_GAP: i32 = 6;

const HEADER_H: f32 = 26.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 10.0;
const BUTTON_H: f32 = 28.0;
const PROGRESS_H: f32 = 10.0;
const COVER_BOX_MAX: f32 = 84.0;

/// Interactive buttons inside `evoker:media`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaControl {
    Prev,
    PlayPause,
    Next,
    Lyrics,
}

const ALL_CONTROLS: [MediaControl; 4] = [
    MediaControl::Prev,
    MediaControl::PlayPause,
    MediaControl::Next,
    MediaControl::Lyrics,
];

/// Enabled mask computed from the active MPRIS player's capabilities and lyrics config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MediaControlMask {
    pub prev: bool,
    pub play_pause: bool,
    pub next: bool,
    pub lyrics: bool,
}

impl MediaControlMask {
    #[must_use]
    pub fn from_player(player: Option<&PlayerSnapshot>, lyrics_enabled: bool) -> Self {
        let Some(p) = player else {
            return Self::default();
        };
        Self {
            prev: p.capabilities.can_go_previous,
            play_pause: p.capabilities.can_play_pause(p.status),
            next: p.capabilities.can_go_next,
            lyrics: lyrics_enabled && p.metadata.has_title(),
        }
    }

    #[must_use]
    pub const fn is_enabled(self, control: MediaControl) -> bool {
        match control {
            MediaControl::Prev => self.prev,
            MediaControl::PlayPause => self.play_pause,
            MediaControl::Next => self.next,
            MediaControl::Lyrics => self.lyrics,
        }
    }
}

/// Pure keyboard focus and pointer hover state for `evoker:media`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MediaPopupState {
    focused: Option<MediaControl>,
    hovered: Option<MediaControl>,
}

impl MediaPopupState {
    #[must_use]
    pub fn new(mask: MediaControlMask) -> Self {
        Self {
            focused: default_focus(mask),
            hovered: None,
        }
    }

    #[must_use]
    pub const fn focused(&self) -> Option<MediaControl> {
        self.focused
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<MediaControl> {
        self.hovered
    }

    /// Ensures focus/hover remain valid after player capabilities change.
    pub fn sync_mask(&mut self, mask: MediaControlMask) -> bool {
        let mut changed = false;
        if self.focused.is_none_or(|c| !mask.is_enabled(c)) {
            let next = default_focus(mask);
            if self.focused != next {
                self.focused = next;
                changed = true;
            }
        }
        if let Some(h) = self.hovered
            && !mask.is_enabled(h)
        {
            self.hovered = None;
            changed = true;
        }
        changed
    }

    /// Moves keyboard focus left to the previous enabled button.
    pub fn move_left(&mut self, mask: MediaControlMask) -> bool {
        let Some(curr) = self.focused else {
            self.focused = default_focus(mask);
            return self.focused.is_some();
        };
        let Some(idx) = ALL_CONTROLS.iter().position(|&c| c == curr) else {
            return false;
        };
        if let Some(&prev) = ALL_CONTROLS[..idx]
            .iter()
            .rev()
            .find(|&&c| mask.is_enabled(c))
        {
            self.focused = Some(prev);
            return true;
        }
        false
    }

    /// Moves keyboard focus right to the next enabled button.
    pub fn move_right(&mut self, mask: MediaControlMask) -> bool {
        let Some(curr) = self.focused else {
            self.focused = default_focus(mask);
            return self.focused.is_some();
        };
        let Some(idx) = ALL_CONTROLS.iter().position(|&c| c == curr) else {
            return false;
        };
        if let Some(&next) = ALL_CONTROLS[idx + 1..]
            .iter()
            .find(|&&c| mask.is_enabled(c))
        {
            self.focused = Some(next);
            return true;
        }
        false
    }

    /// Activates the focused button on `Enter`/`Space`.
    #[must_use]
    pub const fn activate(&self, mask: MediaControlMask) -> Option<MediaControl> {
        match self.focused {
            Some(c) if mask.is_enabled(c) => Some(c),
            _ => None,
        }
    }

    /// Updates keyboard focus explicitly (e.g. on pointer click); disabled buttons are ignored.
    pub fn set_focused(&mut self, control: MediaControl, mask: MediaControlMask) -> bool {
        if !mask.is_enabled(control) || self.focused == Some(control) {
            return false;
        }
        self.focused = Some(control);
        true
    }

    /// Updates pointer hover; disabled buttons are ignored.
    pub fn set_hovered(&mut self, target: Option<MediaControl>, mask: MediaControlMask) -> bool {
        let target = target.filter(|&c| mask.is_enabled(c));
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

fn default_focus(mask: MediaControlMask) -> Option<MediaControl> {
    if mask.play_pause {
        Some(MediaControl::PlayPause)
    } else {
        ALL_CONTROLS.into_iter().find(|&c| mask.is_enabled(c))
    }
}

/// Physical-pixel clickable region recorded during [`draw_media_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub control: MediaControl,
}

impl MediaHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Physical-pixel clickable progress bar region recorded during [`draw_media_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaProgressBarRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl MediaProgressBarRect {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }

    /// Computes a seek target in microseconds from a physical X coordinate inside the bar.
    #[must_use]
    pub fn seek_us_at(self, px: i32, length_us: u64) -> Option<u64> {
        if self.w == 0 || length_us == 0 {
            return None;
        }
        let rel = i64::from(px).saturating_sub(i64::from(self.x));
        let clamped = u64::try_from(rel.clamp(0, i64::from(self.w))).unwrap_or(0);
        let target =
            u64::try_from((u128::from(clamped) * u128::from(length_us)) / u128::from(self.w))
                .unwrap_or(length_us);
        Some(target.min(length_us))
    }
}

/// Clickable layout emitted by [`draw_media_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MediaPopupLayout {
    pub regions: Vec<MediaHitRegion>,
    pub progress_bar: Option<MediaProgressBarRect>,
}

impl MediaPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<MediaControl> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.control)
    }

    /// Hit-tests the progress bar and returns the target seek position in microseconds.
    #[must_use]
    pub fn hit_test_seek_us(&self, px: i32, py: i32, length_us: u64) -> Option<u64> {
        let bar = self.progress_bar?;
        if !bar.contains(px, py) {
            return None;
        }
        bar.seek_us_at(px, length_us)
    }
}

/// Data needed to paint one frame of `evoker:media`.
pub struct MediaPopupView<'a> {
    pub player: Option<&'a PlayerSnapshot>,
    pub position_us: u64,
    pub cover: Option<&'a CoverImage>,
    pub lyrics_enabled: bool,
    pub state: &'a MediaPopupState,
    pub visualizer: &'a [u8],
}

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
