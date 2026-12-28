//! Centered TUI Settings GUI modal (`evoker:settings` — `Ajustes de Evoker Shell`).
//!
//! 100 % opaque (`r = 0`, `1 px` border, `JetBrains Mono`, zero idle timers), `680x460`
//! logical pixels (fits cleanly on `1366x768`), 5 tabs (`GENERAL`, `BARRAS`, `WIDGETS`,
//! `CAPTURA`, `ENERGÍA`), full mouse + keyboard navigation, inline text editing, atomic
//! save/reload delegation, and zero timers in rest.

use crate::render::Pixmap;
use evoker_core::config::{
    AnimationsMode, BarAppearanceMode, BarLayout, BarModule, BarSeparatorStyle, BarStyle,
    BarTarget, Config, FONT_SIZE_MAX, FONT_SIZE_MIN, IDLE_TIMEOUT_MAX_SECS, IDLE_TIMEOUT_STEP_SECS,
    NIGHT_LIGHT_TEMP_MAX_K, NIGHT_LIGHT_TEMP_MIN_K, NIGHT_LIGHT_TEMP_STEP_K, PaletteMode,
    RecAudioMode, TuiFrameStyle, TuiTitleStyle, WIDGET_PING_INTERVAL_MAX_MS,
    WIDGET_PING_INTERVAL_MIN_MS, WIDGET_POMODORO_BREAK_MAX, WIDGET_POMODORO_BREAK_MIN,
    WIDGET_POMODORO_WORK_MAX, WIDGET_POMODORO_WORK_MIN, WidgetKind,
};
use evoker_core::i18n::{SettingsKey, TextKey, tr, tr_settings};
use evoker_core::palette::{Palette, PaletteProfile, PaletteScheme};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:settings` in pixels (left sidebar + spacious scrollable right panel).
pub const SETTINGS_WIDTH: u32 = 860;

/// Computes logical `(width, height)` for `evoker:settings` clamped safely inside the active monitor.
#[must_use]
pub fn settings_logical_size(output_logical: Option<(u32, u32)>, tab: SettingsTab) -> (u32, u32) {
    let pref_h = tab.preferred_height();
    let Some((ow, oh)) = output_logical else {
        return (SETTINGS_WIDTH, pref_h);
    };
    let max_w = ow.saturating_sub(32).max(560).min(ow.max(320));
    let max_h = oh.saturating_sub(48).max(320).min(oh.max(240));
    (SETTINGS_WIDTH.min(max_w), pref_h.min(max_h))
}

/// Default logical height of `evoker:settings` (runtime resizes per tab via [`SettingsTab::preferred_height`]).
#[cfg(test)]
pub const SETTINGS_HEIGHT: u32 = 560;

/// Step size in milliseconds for `widgets.ping_interval_ms`.
pub const PING_INTERVAL_STEP_MS: u64 = 1000;

/// All supported bar modules in deterministic display/persistence order.
pub const ALL_BAR_MODULES: [BarModule; 11] = [
    BarModule::Workspaces,
    BarModule::Apps,
    BarModule::PinnedApps,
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
const ROW_H: f32 = 25.0;
const ROW_GAP: f32 = 3.0;
const SECTION_H: f32 = 17.0;
const BANNER_H: f32 = 22.0;
const FOOTER_BTN_H: f32 = 28.0;
const PAD: f32 = 10.0;
const GAP: f32 = 6.0;
const STEP_BTN_W: f32 = 24.0;
const TEXT_MAX_CHARS: usize = 256;

/// The 8 top-level tabs of `Ajustes de Evoker Shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Bars,
    Widgets,
    Capture,
    Idle,
    Effects,
    System,
    Profiles,
}

impl SettingsTab {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Bars,
        Self::Widgets,
        Self::Capture,
        Self::Idle,
        Self::Effects,
        Self::System,
        Self::Profiles,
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
            Self::Profiles => tr(TextKey::TabProfiles),
        }
    }

    #[must_use]
    pub const fn row_count(self) -> usize {
        match self {
            // Apariencia: wallpaper.dir, palette.mode, palette.scheme, palette.profile, palette.accent,
            //   [REFRESCAR PALETA], font_primary, font_size
            // Comportamiento: animations, lock_on_startup, language
            // Apps: terminal, [APPS TEMATIZADAS]
            Self::General => 13,
            // layout..rail_compact (15) + bar target selector (1) + 11 module zone/order rows
            Self::Bars => bars_tab::BARS_ROW_COUNT,
            // 11 widgets.enabled toggles + work_mins + break_mins + ping_host + ping_interval_ms
            // + ai.provider + ai.model + ai.api_key
            Self::Widgets => WidgetKind::ALL.len() + 7,
            // rec_dir, rec_audio, rec_remux_mp4
            Self::Capture => 3,
            // lock_timeout_secs, dpms_timeout_secs, suspend_timeout_secs, lock_before_sleep,
            // night_light.enabled, night_light.temperature
            Self::Idle => 6,
            // bars/popups/widgets opacity, preserve_text, compositor_blur, xray, noise, saturation, live wp
            Self::Effects => effects_tab::EFFECTS_ROW_COUNT,
            // Niri monitors, mouse/touchpad, keyboard XKB/repeat, and shortcuts
            Self::System => system_tab::SYSTEM_ROW_COUNT,
            // Base rows (name, save current, include wallpaper); dynamic list appended by state
            Self::Profiles => profiles_tab::PROFILES_FIXED_ROWS,
        }
    }

    /// Tight content-fitted logical window height for `self` (always tall enough for the 8-item sidebar).
    #[must_use]
    pub const fn preferred_height(self) -> u32 {
        match self {
            Self::General => 540,
            Self::Bars => 572,
            Self::Widgets => 520,
            Self::Capture => 372,
            Self::Idle => 404,
            Self::Effects => 532,
            Self::System => 528,
            Self::Profiles => 540,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::General => Self::Profiles,
            Self::Bars => Self::General,
            Self::Widgets => Self::Bars,
            Self::Capture => Self::Widgets,
            Self::Idle => Self::Capture,
            Self::Effects => Self::Idle,
            Self::System => Self::Effects,
            Self::Profiles => Self::System,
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
            Self::System => Self::Profiles,
            Self::Profiles => Self::General,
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
    OrderPrev(usize),
    OrderNext(usize),
    TuiFrame(TuiFrameStyle),
    TuiTitle(TuiTitleStyle),
    BarAppearance(BarAppearanceMode),
    BarSeparator(BarSeparatorStyle),
    ProfileAction(ProfileAction),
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
    /// Preview the fullscreen TUI greeter live using the current unsaved draft config.
    PreviewGreeter,
    /// Apply the currently selected saved profile live (preserving user secrets).
    ApplySelectedProfile,
    /// Save the current visual config + palette snapshot under `profile_name`.
    SaveCurrentProfile,
    /// Overwrite the currently selected saved profile with current visual adjustments.
    UpdateSelectedProfile,
    /// Export the currently selected saved profile to `.evoker-rice.tar.gz`.
    ExportSelectedProfile,
    /// Delete the currently selected saved profile.
    DeleteSelectedProfile,
    /// Live audio control command emitted from `7: SYSTEM` Audio Control subsection.
    AudioAction(SettingsAudioAction),
    /// Close the modal.
    Close,
}

/// Live audio control actions dispatched from `7: SYSTEM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAudioAction {
    AdjustOutput(i8),
    ToggleOutputMute,
    CycleOutput(i32),
    AdjustMic(i8),
    ToggleMicMute,
    CycleInput(i32),
}

/// Read-only live audio snapshot displayed in `7: SYSTEM`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SettingsAudioSnapshot {
    pub output_percent: Option<u8>,
    pub output_muted: bool,
    pub mic_percent: Option<u8>,
    pub mic_muted: bool,
    pub output_device: String,
    pub input_device: String,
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
    profiles: Vec<String>,
    selected_profile: usize,
    profile_name: String,
    export_with_wallpaper: bool,
    bars_target: BarTarget,
    audio: SettingsAudioSnapshot,
    scroll_y: i32,
    max_scroll: i32,
    follow_selected: bool,
}

impl SettingsState {
    #[must_use]
    pub fn new(active: Config) -> Self {
        let bars_target = active.bars.active_bar_target();
        Self {
            baseline: active.clone(),
            draft: active,
            tab: SettingsTab::General,
            selected: 0,
            editing_text: false,
            hovered: None,
            banner: None,
            profiles: Vec::new(),
            selected_profile: 0,
            profile_name: String::new(),
            export_with_wallpaper: false,
            bars_target,
            audio: SettingsAudioSnapshot::default(),
            scroll_y: 0,
            max_scroll: 0,
            follow_selected: true,
        }
    }

    #[must_use]
    pub const fn bars_target(&self) -> BarTarget {
        self.bars_target
    }

    #[must_use]
    pub fn audio_snapshot(&self) -> &SettingsAudioSnapshot {
        &self.audio
    }

    pub fn set_audio_snapshot(&mut self, snap: SettingsAudioSnapshot) -> bool {
        if self.audio == snap {
            return false;
        }
        self.audio = snap;
        true
    }

    #[must_use]
    pub fn profile_name(&self) -> &str {
        &self.profile_name
    }

    pub fn clear_profile_name(&mut self) {
        self.profile_name.clear();
    }

    #[must_use]
    pub const fn export_with_wallpaper(&self) -> bool {
        self.export_with_wallpaper
    }

    #[must_use]
    pub fn profiles(&self) -> &[String] {
        &self.profiles
    }

    #[must_use]
    pub const fn selected_profile_index(&self) -> usize {
        self.selected_profile
    }

    #[must_use]
    pub fn current_row_count(&self) -> usize {
        if self.tab == SettingsTab::Profiles {
            profiles_tab::PROFILES_FIXED_ROWS + self.profiles.len()
        } else {
            self.tab.row_count()
        }
    }

    /// Populates the available saved profile slugs shown in `8:PERFILES`.
    pub fn set_profiles(&mut self, slugs: Vec<String>, select: Option<&str>) {
        self.profiles = slugs;
        if let Some(target) = select
            && let Some(pos) = self.profiles.iter().position(|s| s == target)
        {
            self.selected_profile = pos;
        } else if self.selected_profile >= self.profiles.len() {
            self.selected_profile = self.profiles.len().saturating_sub(1);
        }
    }

    /// Currently highlighted saved profile slug, if any exists.
    #[must_use]
    pub fn selected_profile(&self) -> Option<&str> {
        self.profiles.get(self.selected_profile).map(String::as_str)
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
    pub const fn scroll_y(&self) -> i32 {
        self.scroll_y
    }

    #[must_use]
    pub const fn follow_selected(&self) -> bool {
        self.follow_selected
    }

    /// Scrolls the right-hand panel vertically by `delta_px` (mouse wheel).
    pub fn scroll_by(&mut self, delta_px: i32) -> bool {
        let next = self
            .scroll_y
            .saturating_add(delta_px)
            .clamp(0, self.max_scroll.max(0));
        self.follow_selected = false;
        if next == self.scroll_y {
            return false;
        }
        self.scroll_y = next;
        true
    }

    /// Synchronizes clamped scroll bounds computed during [`draw_settings`].
    pub fn sync_scroll_from_layout(&mut self, applied_scroll: i32, max_scroll: i32) {
        self.scroll_y = applied_scroll.max(0);
        self.max_scroll = max_scroll.max(0);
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
        self.bars_target = applied.bars.active_bar_target();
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

    /// Switches to `tab` (exiting any active text edit and resetting scroll to top).
    pub fn select_tab(&mut self, tab: SettingsTab) -> SettingsOutcome {
        if self.tab == tab && !self.editing_text {
            return SettingsOutcome::None;
        }
        self.tab = tab;
        self.selected = 0;
        self.scroll_y = 0;
        self.max_scroll = 0;
        self.follow_selected = true;
        self.editing_text = false;
        SettingsOutcome::Redraw
    }

    pub fn move_up(&mut self) -> SettingsOutcome {
        if self.editing_text || self.selected == 0 {
            return SettingsOutcome::None;
        }
        self.selected -= 1;
        if self.tab == SettingsTab::Profiles && self.selected >= profiles_tab::PROFILES_FIXED_ROWS {
            self.selected_profile = self.selected - profiles_tab::PROFILES_FIXED_ROWS;
        }
        self.follow_selected = true;
        SettingsOutcome::Redraw
    }

    pub fn move_down(&mut self) -> SettingsOutcome {
        let count = self.current_row_count();
        if self.editing_text || self.selected + 1 >= count {
            return SettingsOutcome::None;
        }
        self.selected += 1;
        if self.tab == SettingsTab::Profiles && self.selected >= profiles_tab::PROFILES_FIXED_ROWS {
            self.selected_profile = self.selected - profiles_tab::PROFILES_FIXED_ROWS;
        }
        self.follow_selected = true;
        SettingsOutcome::Redraw
    }

    /// `Left`: decrements stepper / cycles enum backwards, or switches to previous tab.
    pub fn press_left(&mut self) -> SettingsOutcome {
        if self.editing_text {
            return SettingsOutcome::None;
        }
        if let Some(act) = system_tab::step_system_audio_action(self.tab, self.selected, -1) {
            return SettingsOutcome::AudioAction(act);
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
        if let Some(act) = system_tab::step_system_audio_action(self.tab, self.selected, 1) {
            return SettingsOutcome::AudioAction(act);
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
        let count = self.current_row_count();
        match hit {
            SettingsHit::Tab(tab) => self.select_tab(tab),
            SettingsHit::Row(idx) => {
                if idx >= count {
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
                if idx >= count {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if let Some(act) = system_tab::step_system_audio_action(self.tab, idx, -1) {
                    return SettingsOutcome::AudioAction(act);
                }
                if self.step_row(idx, -1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::StepInc(idx) => {
                if idx >= count {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if let Some(act) = system_tab::step_system_audio_action(self.tab, idx, 1) {
                    return SettingsOutcome::AudioAction(act);
                }
                if self.step_row(idx, 1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::OrderPrev(idx) => {
                if idx >= count {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if self.reorder_row(idx, -1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::OrderNext(idx) => {
                if idx >= count {
                    return SettingsOutcome::None;
                }
                self.selected = idx;
                self.editing_text = false;
                if self.reorder_row(idx, 1) {
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            SettingsHit::TuiFrame(style) => {
                self.selected = effects_tab::TUI_FRAME_ROW;
                self.editing_text = false;
                self.draft.tui.frame_style = style;
                self.banner = None;
                SettingsOutcome::Redraw
            }
            SettingsHit::TuiTitle(style) => {
                self.selected = effects_tab::TUI_TITLE_ROW;
                self.editing_text = false;
                self.draft.tui.title_style = style;
                self.banner = None;
                SettingsOutcome::Redraw
            }
            SettingsHit::BarAppearance(mode) => {
                self.selected = bars_tab::BARS_APPEARANCE_ROW;
                self.editing_text = false;
                self.draft.bars.appearance_mode = mode;
                self.banner = None;
                SettingsOutcome::Redraw
            }
            SettingsHit::BarSeparator(style) => {
                self.selected = bars_tab::BARS_SEPARATOR_ROW;
                self.editing_text = false;
                self.draft.bars.separator_style = style;
                self.banner = None;
                SettingsOutcome::Redraw
            }
            SettingsHit::ProfileAction(action) => {
                self.editing_text = false;
                if self.selected_profile().is_none() {
                    return SettingsOutcome::None;
                }
                match action {
                    ProfileAction::Apply => SettingsOutcome::ApplySelectedProfile,
                    ProfileAction::Update => SettingsOutcome::UpdateSelectedProfile,
                    ProfileAction::Export => SettingsOutcome::ExportSelectedProfile,
                    ProfileAction::Delete => SettingsOutcome::DeleteSelectedProfile,
                }
            }
            SettingsHit::SaveApply => self.press_save(),
            SettingsHit::Discard => {
                self.draft = self.baseline.clone();
                self.bars_target = self.draft.bars.active_bar_target();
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

    /// Right-click on any `< value >` or stepper row steps backward (`-1`).
    pub fn right_click(&mut self, hit: SettingsHit) -> SettingsOutcome {
        let idx = match hit {
            SettingsHit::Row(i) | SettingsHit::StepDec(i) | SettingsHit::StepInc(i) => i,
            _ => return SettingsOutcome::None,
        };
        if idx >= self.current_row_count() {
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
}

mod actions;
mod bars_tab;
mod bars_tui_section;
use self::bars_tab::draw_bars_tab;

mod controls;
mod effects_tab;
mod profiles_tab;
mod render;
mod system_tab;
mod tui_previews;
mod viewport;
mod widgets_tab;
pub use self::controls::*;
pub use self::profiles_tab::ProfileAction;
pub use self::render::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_tui;
