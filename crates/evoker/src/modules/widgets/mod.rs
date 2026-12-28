//! Stage 4A Desktop TUI widgets (`Layer::Bottom`, `exclusive_zone = 0`):
//! - `evoker:widget-pomodoro` — Focus/break timer with TUI progress bar and controls.
//! - `evoker:widget-notes` — Compact checklist with atomic JSON persistence and quick input.
//! - `evoker:widget-ping` — Background ICMP latency probe with average and TUI sparkline.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use crate::render::Pixmap;
use calloop::channel::Sender;
use evoker_core::{
    config::{TuiConfig, WidgetKind, WidgetsConfig},
    palette::{Palette, Rgb},
    theme::{ComponentState, Theme},
};
use serde::{Deserialize, Serialize};

use crate::render::tui_chrome::{TuiRect, TuiTitleColors, paint_tui_panel};
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::mpris::PlaybackStatus;
use crate::wayland::output::ScaleFactor;

/// Logical width shared by all desktop widgets.
pub const WIDGET_WIDTH: u32 = 276;
/// Logical height of `evoker:widget-pomodoro`.
pub const POMODORO_HEIGHT: u32 = 136;
/// Logical height of `evoker:widget-notes`.
pub const NOTES_HEIGHT: u32 = 196;
/// Logical height of `evoker:widget-ping`.
pub const PING_HEIGHT: u32 = 140;
/// Logical height of `evoker:widget-now-playing`.
pub const NOW_PLAYING_HEIGHT: u32 = 156;
/// Logical height of `evoker:widget-clock`.
pub const CLOCK_HEIGHT: u32 = 96;
/// Logical width of `evoker:widget-matrix-clock` (fits cleanly on 1366×768).
pub const MATRIX_CLOCK_WIDTH: u32 = 300;
/// Logical height of `evoker:widget-matrix-clock`.
pub const MATRIX_CLOCK_HEIGHT: u32 = 136;
/// Logical height of `evoker:widget-system`.
pub const SYSTEM_HEIGHT: u32 = 128;
/// Logical height of `evoker:widget-weather`.
pub const WEATHER_HEIGHT: u32 = 114;
/// Logical height of `evoker:widget-calendar`.
pub const CALENDAR_WIDGET_HEIGHT: u32 = 186;
/// Logical height of `evoker:widget-clipboard`.
pub const CLIPBOARD_WIDGET_HEIGHT: u32 = 172;

/// Shared logical height of the draggable `[ HEADER ]` bar on every desktop widget.
pub const HEADER_H: f32 = 24.0;
const PAD: f32 = 8.0;
const BUTTON_H: f32 = 22.0;
const ROW_H: f32 = 20.0;
const MAX_VISIBLE_NOTES: usize = 5;
const MAX_NOTE_TEXT_CHARS: usize = 120;
const MAX_PING_SAMPLES: usize = 16;

/// Background worker completions delivered over a `calloop` channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WidgetBgEvent {
    PingDone { sample: PingSample },
}

/// Physical-pixel clickable region recorded during widget rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetHitRegion<T> {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: T,
}

impl<T> WidgetHitRegion<T> {
    #[must_use]
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Hit-testing layout returned by widget draw functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetLayout<T> {
    pub regions: Vec<WidgetHitRegion<T>>,
}

impl<T> Default for WidgetLayout<T> {
    fn default() -> Self {
        Self {
            regions: Vec::new(),
        }
    }
}

impl<T: Copy> WidgetLayout<T> {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<T> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

// ============================================================================
// 1. Pomodoro Widget
// ============================================================================

mod ai;
mod calendar;
mod chrome;
mod clipboard;
mod clock;
mod lyrics;
mod notes;
mod now_playing;
mod ping;
mod pomodoro;
mod system;
mod weather;

pub use self::ai::*;
pub use self::calendar::*;
pub use self::chrome::*;
pub use self::clipboard::*;
pub use self::clock::*;
pub use self::lyrics::*;
pub use self::notes::*;
pub use self::now_playing::*;
pub use self::ping::*;
pub use self::pomodoro::*;
pub use self::system::*;
pub use self::weather::*;

#[cfg(test)]
mod tests;
