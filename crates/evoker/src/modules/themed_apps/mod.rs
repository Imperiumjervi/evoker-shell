//! Ephemeral centered 2-column TUI modal (`evoker:apps` — `Apps tematizadas`) for toggling
//! opt-in Evoker app integrations (`fastfetch`, `lazy.nvim`, `rmpc`, `lazygit`, `yazi`,
//! `btop`, terminals, `GTK 3/4`, `Vesktop / Spicetify`, `Obsidian`, and browsers).
//!
//! 100 % crisp TUI (`r = 0`, `1 px` borders, `JetBrains Mono`, zero idle timers),
//! `680x448` logical pixels, keyboard (`↑/↓/←/→`, `Enter`/`Space`, `Esc`) and pointer navigable.

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

pub mod backend;
mod browsers;
mod desktop;
pub mod fastfetch;
mod generators;
mod obsidian;
mod paths;
mod render;
pub mod rmpc;
mod rmpc_layouts;
#[cfg(test)]
mod tests;

pub use backend::{
    FastfetchLogoMode, THEMED_APPS_TOTAL, ThemedAppKind, ThemedAppsPaths, ThemedAppsSnapshot,
    load_cached_palette, resume_session_apps, set_app_enabled, set_fastfetch_logo_mode,
    suspend_session_apps, suspend_session_apps_default, sync_active_optin_apps_at,
    sync_active_optin_apps_with_tui,
};
pub use render::draw_themed_apps;

/// Logical width of `evoker:apps` in pixels (matches `evoker:settings`).
pub const THEMED_APPS_WIDTH: u32 = 680;

/// Logical height of `evoker:apps` in pixels (6 rows x 2 columns + header/footer).
pub const THEMED_APPS_HEIGHT: u32 = 486;

/// 12 interactive tiles in a 2-column x 6-row grid (11 opt-in apps + Fastfetch logo style).
pub const THEMED_APPS_TILE_COUNT: usize = 12;

const HEADER_H: f32 = 32.0;
const SUBTITLE_H: f32 = 22.0;
const TILE_H: f32 = 48.0;
const GRID_GAP: f32 = 8.0;
const BANNER_H: f32 = 24.0;
const FOOTER_BTN_H: f32 = 28.0;
const PAD: f32 = 12.0;

/// Interactive pointer target inside `evoker:apps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemedAppsHit {
    Tile(usize),
    EnableAll,
    DisableAll,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_themed_apps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemedAppsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: ThemedAppsHit,
}

impl ThemedAppsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_themed_apps`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ThemedAppsLayout {
    pub regions: Vec<ThemedAppsHitRegion>,
}

impl ThemedAppsLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<ThemedAppsHit> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Inline status/error banner displayed above the modal footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemedAppsBanner {
    pub is_error: bool,
    pub text: String,
}

/// Result of feeding one keyboard or pointer event into [`ThemedAppsState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemedAppsOutcome {
    None,
    Redraw,
    SetApp(ThemedAppKind, bool),
    SetFastfetchLogo(FastfetchLogoMode),
    SetAll(bool),
    Close,
}

/// Pure, testable 2-column grid state machine for `evoker:apps`.
#[derive(Debug, Clone)]
pub struct ThemedAppsState {
    snapshot: ThemedAppsSnapshot,
    selected: usize,
    hovered: Option<ThemedAppsHit>,
    banner: Option<ThemedAppsBanner>,
}

impl ThemedAppsState {
    #[must_use]
    pub fn new(snapshot: ThemedAppsSnapshot) -> Self {
        Self {
            snapshot,
            selected: 0,
            hovered: None,
            banner: None,
        }
    }

    #[must_use]
    pub const fn snapshot(&self) -> ThemedAppsSnapshot {
        self.snapshot
    }

    pub fn set_snapshot(&mut self, snapshot: ThemedAppsSnapshot) {
        self.snapshot = snapshot;
    }

    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<ThemedAppsHit> {
        self.hovered
    }

    #[must_use]
    pub fn banner(&self) -> Option<&ThemedAppsBanner> {
        self.banner.as_ref()
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.banner = Some(ThemedAppsBanner {
            is_error: false,
            text: text.into(),
        });
    }

    pub fn set_error(&mut self, text: impl Into<String>) {
        self.banner = Some(ThemedAppsBanner {
            is_error: true,
            text: text.into(),
        });
    }

    pub fn set_hovered(&mut self, hit: Option<ThemedAppsHit>) -> bool {
        if self.hovered == hit {
            return false;
        }
        self.hovered = hit;
        true
    }

    pub fn move_up(&mut self) -> ThemedAppsOutcome {
        let next = if self.selected >= 2 {
            self.selected - 2
        } else {
            THEMED_APPS_TILE_COUNT - 2 + (self.selected % 2)
        };
        self.selected = next;
        ThemedAppsOutcome::Redraw
    }

    pub fn move_down(&mut self) -> ThemedAppsOutcome {
        let next = if self.selected + 2 < THEMED_APPS_TILE_COUNT {
            self.selected + 2
        } else {
            self.selected % 2
        };
        self.selected = next;
        ThemedAppsOutcome::Redraw
    }

    pub fn move_horizontal(&mut self) -> ThemedAppsOutcome {
        self.selected ^= 1;
        ThemedAppsOutcome::Redraw
    }

    #[must_use]
    pub fn activate_selected(&self) -> ThemedAppsOutcome {
        self.activate_tile(self.selected)
    }

    pub fn click(&mut self, hit: ThemedAppsHit) -> ThemedAppsOutcome {
        match hit {
            ThemedAppsHit::Tile(idx) => {
                if idx < THEMED_APPS_TILE_COUNT {
                    self.selected = idx;
                }
                self.activate_tile(idx)
            }
            ThemedAppsHit::EnableAll => ThemedAppsOutcome::SetAll(true),
            ThemedAppsHit::DisableAll => ThemedAppsOutcome::SetAll(false),
            ThemedAppsHit::Close => ThemedAppsOutcome::Close,
        }
    }

    #[must_use]
    fn activate_tile(&self, idx: usize) -> ThemedAppsOutcome {
        let toggle =
            |app: ThemedAppKind| ThemedAppsOutcome::SetApp(app, !self.snapshot.is_enabled(app));
        match idx {
            0 => toggle(ThemedAppKind::Fastfetch),
            1 => ThemedAppsOutcome::SetFastfetchLogo(self.snapshot.fastfetch_logo.toggle()),
            2 => toggle(ThemedAppKind::Nvim),
            3 => toggle(ThemedAppKind::Rmpc),
            4 => toggle(ThemedAppKind::Lazygit),
            5 => toggle(ThemedAppKind::Yazi),
            6 => toggle(ThemedAppKind::Btop),
            7 => toggle(ThemedAppKind::Terminals),
            8 => toggle(ThemedAppKind::Gtk),
            9 => toggle(ThemedAppKind::DesktopApps),
            10 => toggle(ThemedAppKind::Obsidian),
            11 => toggle(ThemedAppKind::Browsers),
            _ => ThemedAppsOutcome::None,
        }
    }
}
