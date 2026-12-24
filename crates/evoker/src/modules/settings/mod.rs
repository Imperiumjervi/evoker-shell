//! Centered TUI Settings GUI modal (`evoker:settings` — `Ajustes de Evoker Shell`).
//!
//! 100 % opaque (`r = 0`, `1 px` border, `JetBrains Mono`, zero idle timers), `680x460`
//! logical pixels (fits cleanly on `1366x768`), 5 tabs (`GENERAL`, `BARRAS`, `WIDGETS`,
//! `CAPTURA`, `ENERGÍA`), full mouse + keyboard navigation, inline text editing, atomic
//! save/reload delegation, and zero timers in rest.

use evoker_core::config::{
    AnimationsMode, BarLayout, BarModule, BarStyle, Config, FONT_SIZE_MAX, FONT_SIZE_MIN,
    IDLE_TIMEOUT_MAX_SECS, IDLE_TIMEOUT_STEP_SECS, NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K,
    NIGHT_LIGHT_TEMP_STEP_K, PaletteMode, RecAudioMode, WIDGET_PING_INTERVAL_MAX_MS,
    WIDGET_PING_INTERVAL_MIN_MS, WIDGET_POMODORO_BREAK_MAX, WIDGET_POMODORO_BREAK_MIN,
    WIDGET_POMODORO_WORK_MAX, WIDGET_POMODORO_WORK_MIN, WidgetKind,
};
use evoker_core::i18n::{SettingsKey, TextKey, tr, tr_settings};
use evoker_core::palette::{Palette, PaletteProfile, PaletteScheme};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};
use tiny_skia::Pixmap;

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:settings` in pixels.
pub const SETTINGS_WIDTH: u32 = 680;

/// Logical height of `evoker:settings` in pixels.
pub const SETTINGS_HEIGHT: u32 = 548;

/// Step size in milliseconds for `widgets.ping_interval_ms`.
pub const PING_INTERVAL_STEP_MS: u64 = 1000;

/// All supported bar modules in deterministic display/persistence order.
pub const ALL_BAR_MODULES: [BarModule; 10] = [
    BarModule::Workspaces,
    BarModule::Apps,
    BarModule::Clock,
    BarModule::Battery,
    BarModule::Launcher,
    BarModule::Metrics,
    BarModule::Volume,
    BarModule::Tray,
    BarModule::PowerProfile,
    BarModule::Power,
];

const HEADER_H: f32 = 30.0;
const TAB_BAR_H: f32 = 28.0;
const ROW_H: f32 = 28.0;
const ROW_GAP: f32 = 4.0;
const CHIP_H: f32 = 22.0;
const SECTION_H: f32 = 18.0;
const BANNER_H: f32 = 22.0;
const FOOTER_BTN_H: f32 = 28.0;
const PAD: f32 = 10.0;
const GAP: f32 = 6.0;
const STEP_BTN_W: f32 = 24.0;
const TEXT_MAX_CHARS: usize = 256;

/// The 6 top-level tabs of `Ajustes de Evoker Shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Bars,
    Widgets,
    Capture,
    Idle,
    Effects,
    System,
}

impl SettingsTab {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Bars,
        Self::Widgets,
        Self::Capture,
        Self::Idle,
        Self::Effects,
        Self::System,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::General => tr(TextKey::TabGeneral),
            Self::Bars => tr(TextKey::TabBars),
            Self::Widgets => tr(TextKey::TabWidgets),
            Self::Capture => tr(TextKey::TabCapture),
            Self::Idle => tr(TextKey::TabIdle),
            Self::Effects => tr(TextKey::TabEffects),
            Self::System => tr(TextKey::TabSystem),
        }
    }

    #[must_use]
    pub const fn row_count(self) -> usize {
        match self {
            // wallpaper.dir, palette.mode, palette.scheme, palette.profile, [REFRESCAR PALETA],
            // font_primary, font_size, animations, terminal, lock_on_startup, language, [APPS TEMATIZADAS]
            Self::General => 12,
            // layout, style, height, rail_width, margin_x, margin_y, module_gap, padding_x, compact_width_pct,
            // border_width, always_visible, show_border, accent_border, show_date, rail_compact + 20 modules
            Self::Bars => bars_tab::BARS_FIXED_ROWS + ALL_BAR_MODULES.len() * 2,
            // 10 widgets.enabled toggles + work_mins + break_mins + ping_host + ping_interval_ms
            // + ai.provider + ai.model + ai.api_key
            Self::Widgets => WidgetKind::ALL.len() + 7,
            // rec_dir, rec_audio, rec_remux_mp4
            Self::Capture => 3,
            // lock_timeout_secs, dpms_timeout_secs, suspend_timeout_secs, lock_before_sleep,
            // night_light.enabled, night_light.temperature
            Self::Idle => 6,
            // bars/popups/widgets opacity, preserve_text, compositor_blur, xray, noise, saturation
            Self::Effects => effects_tab::EFFECTS_ROW_COUNT,
            // Niri monitors, mouse/touchpad, keyboard XKB/repeat, and 8 Evoker shortcuts
            Self::System => system_tab::SYSTEM_ROW_COUNT,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::General => Self::System,
            Self::Bars => Self::General,
            Self::Widgets => Self::Bars,
            Self::Capture => Self::Widgets,
            Self::Idle => Self::Capture,
            Self::Effects => Self::Idle,
            Self::System => Self::Effects,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::General => Self::Bars,
            Self::Bars => Self::Widgets,
            Self::Widgets => Self::Capture,
            Self::Capture => Self::Idle,
            Self::Idle => Self::Effects,
            Self::Effects => Self::System,
            Self::System => Self::General,
        }
    }
}

/// Inline status/error banner displayed in the modal footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsBanner {
    pub is_error: bool,
    pub text: String,
}

/// Interactive pointer target inside `evoker:settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsHit {
    Tab(SettingsTab),
    Row(usize),
    StepDec(usize),
    StepInc(usize),
    SaveApply,
    Discard,
    Close,
}

/// Result of feeding one input event into [`SettingsState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsOutcome {
    /// Nothing changed.
    None,
    /// Visual state changed; repaint.
    Redraw,
    /// Validate, save atomically, reload daemon config, and sync widgets.
    SaveAndApply,
    /// Trigger live palette refresh.
    RefreshPalette,
    /// Open the dedicated `evoker:apps` (`Apps tematizadas`) modal.
    OpenThemedApps,
    /// Open the dedicated `evoker:monitors` visual drag-and-drop Monitor Manager.
    OpenMonitors,
    /// Open the dedicated `evoker:keybinds` Keybinds & Windows Manager.
    OpenKeybinds,
    /// Close the modal.
    Close,
}

/// Pure state machine of `evoker:settings`.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsState {
    baseline: Config,
    draft: Config,
    tab: SettingsTab,
    selected: usize,
    editing_text: bool,
    hovered: Option<SettingsHit>,
    banner: Option<SettingsBanner>,
}

impl SettingsState {
    #[must_use]
    pub fn new(active: Config) -> Self {
        Self {
            baseline: active.clone(),
            draft: active,
            tab: SettingsTab::General,
            selected: 0,
            editing_text: false,
            hovered: None,
            banner: None,
        }
    }

    #[must_use]
    pub const fn tab(&self) -> SettingsTab {
        self.tab
    }

    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub const fn is_editing_text(&self) -> bool {
        self.editing_text
    }

    #[must_use]
    pub const fn baseline(&self) -> &Config {
        &self.baseline
    }

    #[must_use]
    pub const fn draft(&self) -> &Config {
        &self.draft
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<SettingsHit> {
        self.hovered
    }

    #[must_use]
    pub const fn banner(&self) -> Option<&SettingsBanner> {
        self.banner.as_ref()
    }

    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.draft != self.baseline
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.banner = Some(SettingsBanner {
            is_error: false,
            text: text.into(),
        });
    }

    pub fn set_error(&mut self, text: impl Into<String>) {
        self.banner = Some(SettingsBanner {
            is_error: true,
            text: text.into(),
        });
    }

    /// Updates baseline + draft after a successful save & reload.
    pub fn mark_saved(&mut self, applied: Config) {
        self.baseline = applied.clone();
        self.draft = applied;
        self.editing_text = false;
        self.set_status(tr(TextKey::BannerSaved));
    }

    /// Updates pointer hover; returns `true` when it changed.
    pub fn set_hovered(&mut self, target: Option<SettingsHit>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Switches to `tab` (exiting any active text edit).
    pub fn select_tab(&mut self, tab: SettingsTab) -> SettingsOutcome {
        if self.tab == tab && !self.editing_text {
            return SettingsOutcome::None;
        }
        self.tab = tab;
        self.selected = 0;
        self.editing_text = false;
        SettingsOutcome::Redraw
    }

    pub fn move_up(&mut self) -> SettingsOutcome {
        if self.editing_text || self.selected == 0 {
            return SettingsOutcome::None;
        }
        self.selected -= 1;
        SettingsOutcome::Redraw
    }

    pub fn move_down(&mut self) -> SettingsOutcome {
        let count = self.tab.row_count();
        if self.editing_text || self.selected + 1 >= count {
            return SettingsOutcome::None;
        }
        self.selected += 1;
        SettingsOutcome::Redraw
    }

    /// `Left`: decrements stepper / cycles enum backwards, or switches to previous tab.
    pub fn press_left(&mut self) -> SettingsOutcome {
        if self.editing_text {
            return SettingsOutcome::None;
        }
        if self.step_row(self.selected, -1) {
            return SettingsOutcome::Redraw;
        }
        self.select_tab(self.tab.prev())
    }

    /// `Right`: increments stepper / cycles enum forwards, or switches to next tab.
    pub fn press_right(&mut self) -> SettingsOutcome {
        if self.editing_text {
            return SettingsOutcome::None;
        }
        if self.step_row(self.selected, 1) {
            return SettingsOutcome::Redraw;
        }
        self.select_tab(self.tab.next())
    }

    /// `Enter` or `Space`: toggles/cycles/edits the focused row, or finishes text editing.
    pub fn press_activate(&mut self) -> SettingsOutcome {
        if self.editing_text {
            self.editing_text = false;
            return SettingsOutcome::Redraw;
        }
        self.activate_row(self.selected)
    }

    /// `Esc`: exits text editing mode if active, otherwise closes the modal.
    pub fn press_escape(&mut self) -> SettingsOutcome {
        if self.editing_text {
            self.editing_text = false;
            SettingsOutcome::Redraw
        } else {
            SettingsOutcome::Close
        }
    }

    /// `Ctrl+S`: finishes text editing and triggers save + apply.
    pub fn press_save(&mut self) -> SettingsOutcome {
        self.editing_text = false;
        SettingsOutcome::SaveAndApply
    }

    /// `BackSpace` while editing a text field.
    pub fn backspace(&mut self) -> SettingsOutcome {
        if !self.editing_text {
            return SettingsOutcome::None;
        }
        if let Some(buf) = self.active_text_mut()
            && buf.pop().is_some()
        {
            self.banner = None;
            return SettingsOutcome::Redraw;
        }
        SettingsOutcome::None
    }

    /// `Ctrl+U`: clears the active text field while editing.
    pub fn clear_active_text(&mut self) -> SettingsOutcome {
        if !self.editing_text {
            return SettingsOutcome::None;
        }
        if let Some(buf) = self.active_text_mut()
            && !buf.is_empty()
        {
            buf.clear();
            self.banner = None;
            return SettingsOutcome::Redraw;
        }
        SettingsOutcome::None
    }

    /// Appends printable UTF-8 text while editing a text field.
    pub fn push_text(&mut self, text: &str) -> SettingsOutcome {
        if !self.editing_text {
            return SettingsOutcome::None;
        }
        let Some(buf) = self.active_text_mut() else {
            return SettingsOutcome::None;
        };
        let mut changed = false;
        for ch in text.chars() {
            if ch.is_control() || ch == '\0' {
                continue;
            }
            if buf.chars().count() >= TEXT_MAX_CHARS {
                break;
            }
            buf.push(ch);
            changed = true;
        }
        if changed {
            self.banner = None;
            SettingsOutcome::Redraw
        } else {
            SettingsOutcome::None
        }
    }

    /// Pointer click on `hit`.
    pub fn click(&mut self, hit: SettingsHit) -> SettingsOutcome {
        match hit {
            SettingsHit::Tab(tab) => self.select_tab(tab),
            SettingsHit::Row(idx) => {
                if idx >= self.tab.row_count() {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                if self.is_text_row(idx) {
                    self.editing_text = true;
                    SettingsOutcome::Redraw
                } else {
                    self.editing_text = false;
                    self.activate_row(idx)
                }
            }
            SettingsHit::StepDec(idx) => {
                if idx >= self.tab.row_count() {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if self.step_row(idx, -1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::StepInc(idx) => {
                if idx >= self.tab.row_count() {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if self.step_row(idx, 1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::SaveApply => self.press_save(),
            SettingsHit::Discard => {
                self.draft = self.baseline.clone();
                self.editing_text = false;
                self.set_status(tr(TextKey::BannerDiscarded));
                SettingsOutcome::Redraw
            }
            SettingsHit::Close => {
                self.editing_text = false;
                SettingsOutcome::Close
            }
        }
    }

    fn is_text_row(&self, idx: usize) -> bool {
        let wbase = WidgetKind::ALL.len();
        matches!(
            (self.tab, idx),
            (SettingsTab::General, 0 | 5 | 8) | (SettingsTab::Capture, 0)
        ) || (self.tab == SettingsTab::Widgets
            && (idx == wbase + 2 || idx == wbase + 5 || idx == wbase + 6))
            || (self.tab == SettingsTab::System && system_tab::is_system_text_row(idx))
    }

    fn active_text_mut(&mut self) -> Option<&mut String> {
        let wbase = WidgetKind::ALL.len();
        match (self.tab, self.selected) {
            (SettingsTab::General, 0) => Some(&mut self.draft.wallpaper.dir),
            (SettingsTab::General, 5) => Some(&mut self.draft.general.font_primary),
            (SettingsTab::General, 8) => Some(&mut self.draft.general.terminal),
            (SettingsTab::Widgets, i) if i == wbase + 2 => Some(&mut self.draft.widgets.ping_host),
            (SettingsTab::Widgets, i) if i == wbase + 5 => Some(&mut self.draft.ai.model),
            (SettingsTab::Widgets, i) if i == wbase + 6 => Some(&mut self.draft.ai.api_key),
            (SettingsTab::Capture, 0) => Some(&mut self.draft.capture.rec_dir),
            (SettingsTab::System, i) => system_tab::system_text_mut(&mut self.draft.system, i),
            _ => None,
        }
    }

    fn activate_row(&mut self, idx: usize) -> SettingsOutcome {
        self.banner = None;
        if self.is_text_row(idx) {
            self.editing_text = true;
            return SettingsOutcome::Redraw;
        }
        match (self.tab, idx) {
            (SettingsTab::General, 1) => {
                self.draft.palette.mode = match self.draft.palette.mode {
                    PaletteMode::Auto => PaletteMode::Fixed,
                    PaletteMode::Fixed => PaletteMode::Auto,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 2) => {
                self.draft.palette.scheme = cycle_palette_scheme(self.draft.palette.scheme, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 3) => {
                self.draft.palette.profile = cycle_palette_profile(self.draft.palette.profile, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 4) => SettingsOutcome::RefreshPalette,
            (SettingsTab::General, 7) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 9) => {
                self.draft.general.lock_on_startup = !self.draft.general.lock_on_startup;
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 10) => {
                self.draft.general.language = self.draft.general.language.cycle(1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 11) => SettingsOutcome::OpenThemedApps,
            (SettingsTab::Bars, i) => bars_tab::activate_bars_row(&mut self.draft.bars, i),
            (SettingsTab::Widgets, i) if i < WidgetKind::ALL.len() => {
                let kind = WidgetKind::ALL[i];
                toggle_widget_kind(&mut self.draft.widgets.enabled, kind);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 4 => {
                self.draft.ai.provider = self.draft.ai.provider.cycle(1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Capture, 1) => {
                self.draft.capture.rec_audio = cycle_rec_audio(self.draft.capture.rec_audio, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Capture, 2) => {
                self.draft.capture.rec_remux_mp4 = !self.draft.capture.rec_remux_mp4;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Idle, 3) => {
                self.draft.idle.lock_before_sleep = !self.draft.idle.lock_before_sleep;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Idle, 4) => {
                self.draft.night_light.enabled = !self.draft.night_light.enabled;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Effects, i) => effects_tab::activate_effects_row(
                &mut self.draft.effects,
                &mut self.draft.wallpaper,
                i,
            ),
            (SettingsTab::System, i) => system_tab::activate_system_row(&mut self.draft.system, i),
            _ => SettingsOutcome::None,
        }
    }

    fn step_row(&mut self, idx: usize, dir: i32) -> bool {
        match (self.tab, idx) {
            (SettingsTab::General, 1) => {
                self.draft.palette.mode = match self.draft.palette.mode {
                    PaletteMode::Auto => PaletteMode::Fixed,
                    PaletteMode::Fixed => PaletteMode::Auto,
                };
                self.banner = None;
                true
            }
            (SettingsTab::General, 2) => {
                self.draft.palette.scheme = cycle_palette_scheme(self.draft.palette.scheme, dir);
                self.banner = None;
                true
            }
            (SettingsTab::General, 3) => {
                self.draft.palette.profile = cycle_palette_profile(self.draft.palette.profile, dir);
                self.banner = None;
                true
            }
            (SettingsTab::General, 6) => {
                let next = step_u16(
                    self.draft.general.font_size,
                    dir,
                    FONT_SIZE_MIN,
                    FONT_SIZE_MAX,
                );
                if next != self.draft.general.font_size {
                    self.draft.general.font_size = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::General, 7) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                self.banner = None;
                true
            }
            (SettingsTab::General, 10) => {
                self.draft.general.language = self.draft.general.language.cycle(dir);
                self.banner = None;
                true
            }
            (SettingsTab::Bars, i) => {
                let (handled, changed) = bars_tab::step_bars_row(&mut self.draft.bars, i, dir);
                if changed {
                    self.banner = None;
                }
                handled
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() => {
                let next = step_u16(
                    self.draft.widgets.pomodoro_work_mins,
                    dir,
                    WIDGET_POMODORO_WORK_MIN,
                    WIDGET_POMODORO_WORK_MAX,
                );
                if next != self.draft.widgets.pomodoro_work_mins {
                    self.draft.widgets.pomodoro_work_mins = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 1 => {
                let next = step_u16(
                    self.draft.widgets.pomodoro_break_mins,
                    dir,
                    WIDGET_POMODORO_BREAK_MIN,
                    WIDGET_POMODORO_BREAK_MAX,
                );
                if next != self.draft.widgets.pomodoro_break_mins {
                    self.draft.widgets.pomodoro_break_mins = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 3 => {
                let next = step_u64(
                    self.draft.widgets.ping_interval_ms,
                    dir,
                    PING_INTERVAL_STEP_MS,
                    WIDGET_PING_INTERVAL_MIN_MS,
                    WIDGET_PING_INTERVAL_MAX_MS,
                );
                if next != self.draft.widgets.ping_interval_ms {
                    self.draft.widgets.ping_interval_ms = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 4 => {
                self.draft.ai.provider = self.draft.ai.provider.cycle(dir);
                self.banner = None;
                true
            }
            (SettingsTab::Capture, 1) => {
                self.draft.capture.rec_audio = cycle_rec_audio(self.draft.capture.rec_audio, dir);
                self.banner = None;
                true
            }
            (SettingsTab::Idle, 0) => {
                let next = step_u32(
                    self.draft.idle.lock_timeout_secs,
                    dir,
                    IDLE_TIMEOUT_STEP_SECS,
                    0,
                    IDLE_TIMEOUT_MAX_SECS,
                );
                if next != self.draft.idle.lock_timeout_secs {
                    self.draft.idle.lock_timeout_secs = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Idle, 1) => {
                let next = step_u32(
                    self.draft.idle.dpms_timeout_secs,
                    dir,
                    IDLE_TIMEOUT_STEP_SECS,
                    0,
                    IDLE_TIMEOUT_MAX_SECS,
                );
                if next != self.draft.idle.dpms_timeout_secs {
                    self.draft.idle.dpms_timeout_secs = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Idle, 2) => {
                let next = step_u32(
                    self.draft.idle.suspend_timeout_secs,
                    dir,
                    IDLE_TIMEOUT_STEP_SECS,
                    0,
                    IDLE_TIMEOUT_MAX_SECS,
                );
                if next != self.draft.idle.suspend_timeout_secs {
                    self.draft.idle.suspend_timeout_secs = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Idle, 5) => {
                let next = step_u16_by(
                    self.draft.night_light.temperature,
                    dir,
                    NIGHT_LIGHT_TEMP_STEP_K,
                    NIGHT_LIGHT_TEMP_MIN_K,
                    NIGHT_LIGHT_TEMP_MAX_K,
                );
                if next != self.draft.night_light.temperature {
                    self.draft.night_light.temperature = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Effects, i) => {
                let (handled, changed) = effects_tab::step_effects_row(
                    &mut self.draft.effects,
                    &mut self.draft.wallpaper,
                    i,
                    dir,
                );
                if changed {
                    self.banner = None;
                }
                handled
            }
            (SettingsTab::System, i) => {
                let handled = system_tab::step_system_row(&mut self.draft.system, i, dir);
                if handled {
                    self.banner = None;
                }
                handled
            }
            _ => false,
        }
    }
}

mod bars_tab;
use self::bars_tab::draw_bars_tab;

mod controls;
mod effects_tab;
mod render;
mod system_tab;
mod widgets_tab;
pub use self::controls::*;
pub use self::render::*;

#[cfg(test)]
mod tests;
