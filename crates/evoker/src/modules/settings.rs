//! Centered TUI Settings GUI modal (`evoker:settings` — `Ajustes de Evoker Shell`).
//!
//! 100 % opaque (`r = 0`, `1 px` border, `JetBrains Mono`, zero idle timers), `680x460`
//! logical pixels (fits cleanly on `1366x768`), 4 tabs (`GENERAL`, `BARRAS`, `WIDGETS`,
//! `CAPTURA`), full mouse + keyboard navigation, inline text editing, atomic save/reload
//! delegation, and zero timers in rest.

use evoker_core::config::{
    AnimationsMode, BAR_HEIGHT_MAX, BAR_HEIGHT_MIN, BarModule, Config, FONT_SIZE_MAX,
    FONT_SIZE_MIN, PaletteMode, RecAudioMode, WIDGET_PING_INTERVAL_MAX_MS,
    WIDGET_PING_INTERVAL_MIN_MS, WIDGET_POMODORO_BREAK_MAX, WIDGET_POMODORO_BREAK_MIN,
    WIDGET_POMODORO_WORK_MAX, WIDGET_POMODORO_WORK_MIN, WidgetKind,
};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};
use tiny_skia::Pixmap;

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:settings` in pixels.
pub const SETTINGS_WIDTH: u32 = 680;

/// Logical height of `evoker:settings` in pixels.
pub const SETTINGS_HEIGHT: u32 = 460;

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
const CHIP_H: f32 = 26.0;
const SECTION_H: f32 = 18.0;
const BANNER_H: f32 = 22.0;
const FOOTER_BTN_H: f32 = 28.0;
const PAD: f32 = 10.0;
const GAP: f32 = 6.0;
const STEP_BTN_W: f32 = 24.0;
const TEXT_MAX_CHARS: usize = 256;

/// The 4 top-level tabs of `Ajustes de Evoker Shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Bars,
    Widgets,
    Capture,
}

impl SettingsTab {
    pub const ALL: [Self; 4] = [Self::General, Self::Bars, Self::Widgets, Self::Capture];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "1:GENERAL",
            Self::Bars => "2:BARRAS",
            Self::Widgets => "3:WIDGETS",
            Self::Capture => "4:CAPTURA",
        }
    }

    #[must_use]
    pub const fn row_count(self) -> usize {
        match self {
            // wallpaper.dir, palette.mode, [REFRESCAR PALETA], font_primary, font_size, animations, terminal, lock_on_startup
            Self::General => 8,
            // bars.height, bars.always_visible, 10 top modules, 10 bottom modules
            Self::Bars => 2 + ALL_BAR_MODULES.len() * 2,
            // 5 widgets.enabled toggles + work_mins + break_mins + ping_host + ping_interval_ms
            Self::Widgets => WidgetKind::ALL.len() + 4,
            // rec_dir, rec_audio, rec_remux_mp4
            Self::Capture => 3,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::General => Self::Capture,
            Self::Bars => Self::General,
            Self::Widgets => Self::Bars,
            Self::Capture => Self::Widgets,
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::General => Self::Bars,
            Self::Bars => Self::Widgets,
            Self::Widgets => Self::Capture,
            Self::Capture => Self::General,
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
        self.set_status("Configuración guardada y aplicada");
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
                self.set_status("Cambios descartados");
                SettingsOutcome::Redraw
            }
            SettingsHit::Close => {
                self.editing_text = false;
                SettingsOutcome::Close
            }
        }
    }

    fn is_text_row(&self, idx: usize) -> bool {
        matches!(
            (self.tab, idx),
            (SettingsTab::General, 0 | 3 | 6)
                | (SettingsTab::Widgets, 7)
                | (SettingsTab::Capture, 0)
        )
    }

    fn active_text_mut(&mut self) -> Option<&mut String> {
        match (self.tab, self.selected) {
            (SettingsTab::General, 0) => Some(&mut self.draft.wallpaper.dir),
            (SettingsTab::General, 3) => Some(&mut self.draft.general.font_primary),
            (SettingsTab::General, 6) => Some(&mut self.draft.general.terminal),
            (SettingsTab::Widgets, 7) => Some(&mut self.draft.widgets.ping_host),
            (SettingsTab::Capture, 0) => Some(&mut self.draft.capture.rec_dir),
            _ => None,
        }
    }

    fn activate_row(&mut self, idx: usize) -> SettingsOutcome {
        self.banner = None;
        match (self.tab, idx) {
            (SettingsTab::General, 0 | 3 | 6)
            | (SettingsTab::Widgets, 7)
            | (SettingsTab::Capture, 0) => {
                self.editing_text = true;
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 1) => {
                self.draft.palette.mode = match self.draft.palette.mode {
                    PaletteMode::Auto => PaletteMode::Fixed,
                    PaletteMode::Fixed => PaletteMode::Auto,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 2) => SettingsOutcome::RefreshPalette,
            (SettingsTab::General, 5) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 7) => {
                self.draft.general.lock_on_startup = !self.draft.general.lock_on_startup;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Bars, 1) => {
                self.draft.bars.always_visible = !self.draft.bars.always_visible;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Bars, i) if (2..2 + ALL_BAR_MODULES.len()).contains(&i) => {
                let module = ALL_BAR_MODULES[i - 2];
                toggle_bar_module(&mut self.draft.bars.top, module);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Bars, i)
                if (2 + ALL_BAR_MODULES.len()..2 + ALL_BAR_MODULES.len() * 2).contains(&i) =>
            {
                let module = ALL_BAR_MODULES[i - 2 - ALL_BAR_MODULES.len()];
                toggle_bar_module(&mut self.draft.bars.bottom, module);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Widgets, i) if i < WidgetKind::ALL.len() => {
                let kind = WidgetKind::ALL[i];
                toggle_widget_kind(&mut self.draft.widgets.enabled, kind);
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
            (SettingsTab::General, 4) => {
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
            (SettingsTab::General, 5) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                self.banner = None;
                true
            }
            (SettingsTab::Bars, 0) => {
                let next = step_u16(self.draft.bars.height, dir, BAR_HEIGHT_MIN, BAR_HEIGHT_MAX);
                if next != self.draft.bars.height {
                    self.draft.bars.height = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, 5) => {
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
            (SettingsTab::Widgets, 6) => {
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
            (SettingsTab::Widgets, 8) => {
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
            (SettingsTab::Capture, 1) => {
                self.draft.capture.rec_audio = cycle_rec_audio(self.draft.capture.rec_audio, dir);
                self.banner = None;
                true
            }
            _ => false,
        }
    }
}

fn step_u16(value: u16, dir: i32, min: u16, max: u16) -> u16 {
    if dir < 0 {
        value.saturating_sub(1).clamp(min, max)
    } else {
        value.saturating_add(1).clamp(min, max)
    }
}

fn step_u64(value: u64, dir: i32, step: u64, min: u64, max: u64) -> u64 {
    if dir < 0 {
        value.saturating_sub(step).clamp(min, max)
    } else {
        value.saturating_add(step).clamp(min, max)
    }
}

fn cycle_rec_audio(current: RecAudioMode, dir: i32) -> RecAudioMode {
    const ALL: [RecAudioMode; 3] = [RecAudioMode::None, RecAudioMode::System, RecAudioMode::Mic];
    let pos = ALL.iter().position(|&m| m == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + ALL.len() - 1) % ALL.len()
    } else {
        (pos + 1) % ALL.len()
    };
    ALL[next]
}

fn toggle_bar_module(list: &mut Vec<BarModule>, module: BarModule) {
    if let Some(pos) = list.iter().position(|&m| m == module) {
        list.remove(pos);
    } else {
        list.push(module);
        let ordered: Vec<BarModule> = ALL_BAR_MODULES
            .iter()
            .copied()
            .filter(|m| list.contains(m))
            .collect();
        *list = ordered;
    }
}

fn toggle_widget_kind(list: &mut Vec<WidgetKind>, kind: WidgetKind) {
    if let Some(pos) = list.iter().position(|&k| k == kind) {
        list.remove(pos);
    } else {
        list.push(kind);
        let ordered: Vec<WidgetKind> = WidgetKind::ALL
            .iter()
            .copied()
            .filter(|k| list.contains(k))
            .collect();
        *list = ordered;
    }
}

#[must_use]
const fn bar_module_label(module: BarModule) -> &'static str {
    match module {
        BarModule::Workspaces => "workspaces",
        BarModule::Apps => "apps",
        BarModule::Clock => "clock",
        BarModule::Battery => "battery",
        BarModule::Launcher => "launcher",
        BarModule::Metrics => "metrics",
        BarModule::Volume => "volume",
        BarModule::Tray => "tray",
        BarModule::PowerProfile => "profile",
        BarModule::Power => "power",
    }
}

#[must_use]
const fn palette_mode_label(mode: PaletteMode) -> &'static str {
    match mode {
        PaletteMode::Auto => "auto",
        PaletteMode::Fixed => "fixed",
    }
}

#[must_use]
const fn animations_mode_label(mode: AnimationsMode) -> &'static str {
    match mode {
        AnimationsMode::Short => "short",
        AnimationsMode::Off => "off",
    }
}

#[must_use]
const fn rec_audio_label(mode: RecAudioMode) -> &'static str {
    match mode {
        RecAudioMode::None => "none",
        RecAudioMode::System => "system",
        RecAudioMode::Mic => "mic",
    }
}

/// Physical-pixel clickable region recorded during [`draw_settings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: SettingsHit,
}

impl SettingsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_settings`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SettingsLayout {
    pub regions: Vec<SettingsHitRegion>,
}

impl SettingsLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<SettingsHit> {
        // Reverse order so narrower controls (like stepper -/+) win over enclosing row.
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

fn truncate_for_width(text_engine: &mut TextEngine, text: &str, max_w: u32) -> String {
    if text_engine.shape_line(text).width_px <= max_w {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push_str("..");
        if text_engine.shape_line(&candidate).width_px > max_w {
            break;
        }
        out.push(ch);
    }
    out.push_str("..");
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    rect: (i32, i32, u32, u32),
    label: &str,
    colors: StateColors,
    border_px: u32,
) {
    let (x, y, w, h) = rect;
    fill_rect(pixmap, x, y, w, h, colors.bg);
    stroke_rect_border(pixmap, x, y, w, h, border_px, colors.border);
    let text_w = i32::try_from(text_engine.shape_line(label).width_px).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0) - text_w) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, colors.fg);
}

#[derive(Clone, Copy)]
struct DrawCtx {
    content_x: i32,
    content_w: u32,
    row_h: u32,
    border_px: u32,
    focus_bar_px: u32,
    step_btn_w: u32,
    pad_i: i32,
    normal: StateColors,
    hover: StateColors,
    focus: StateColors,
}

impl DrawCtx {
    fn row_colors(self, selected: bool, hovered: bool) -> StateColors {
        if selected {
            self.focus
        } else if hovered {
            self.hover
        } else {
            self.normal
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_key_value_row(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    row_idx: usize,
    y: i32,
    label: &str,
    value: &str,
    selected: bool,
    hovered: bool,
    editing: bool,
) {
    let colors = ctx.row_colors(selected, hovered);
    fill_rect(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        colors.bg,
    );
    stroke_rect_border(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        ctx.border_px,
        colors.border,
    );
    if selected {
        fill_rect(
            pixmap,
            ctx.content_x,
            y,
            ctx.focus_bar_px,
            ctx.row_h,
            colors.border,
        );
    }

    let label_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(3))
        .saturating_add(ctx.pad_i);
    let _ = draw_text_in_band(pixmap, text_engine, label_x, y, ctx.row_h, label, colors.fg);

    let display_val = if editing {
        format!("{value}_")
    } else {
        value.to_owned()
    };
    let val_max_w = ctx.content_w / 2;
    let shown = truncate_for_width(text_engine, &display_val, val_max_w);
    let val_w = i32::try_from(text_engine.shape_line(&shown).width_px).unwrap_or(0);
    let val_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0))
        .saturating_sub(val_w)
        .saturating_sub(ctx.pad_i);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        val_x.max(label_x),
        y,
        ctx.row_h,
        &shown,
        colors.fg,
    );

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: ctx.row_h,
        target: SettingsHit::Row(row_idx),
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_stepper_row(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    row_idx: usize,
    y: i32,
    label: &str,
    value_text: &str,
    selected: bool,
    hovered_hit: Option<SettingsHit>,
) {
    let row_hovered = hovered_hit == Some(SettingsHit::Row(row_idx));
    let colors = ctx.row_colors(selected, row_hovered);
    fill_rect(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        colors.bg,
    );
    stroke_rect_border(
        pixmap,
        ctx.content_x,
        y,
        ctx.content_w,
        ctx.row_h,
        ctx.border_px,
        colors.border,
    );
    if selected {
        fill_rect(
            pixmap,
            ctx.content_x,
            y,
            ctx.focus_bar_px,
            ctx.row_h,
            colors.border,
        );
    }

    let label_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(3))
        .saturating_add(ctx.pad_i);
    let _ = draw_text_in_band(pixmap, text_engine, label_x, y, ctx.row_h, label, colors.fg);

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: ctx.row_h,
        target: SettingsHit::Row(row_idx),
    });

    let btn_h = ctx.row_h.saturating_sub(4).max(12);
    let btn_y = y.saturating_add(2);
    let btn_w = ctx.step_btn_w;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(24);
    let right_edge = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0))
        .saturating_sub(ctx.pad_i / 2);
    let inc_x = right_edge.saturating_sub(btn_w_i);
    let val_w = i32::try_from(text_engine.shape_line(value_text).width_px).unwrap_or(0);
    let val_slot_w = val_w.max(56);
    let val_x = inc_x.saturating_sub(val_slot_w + 4);
    let dec_x = val_x.saturating_sub(btn_w_i + 4);

    let dec_colors = if hovered_hit == Some(SettingsHit::StepDec(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };
    let inc_colors = if hovered_hit == Some(SettingsHit::StepInc(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };

    draw_button(
        pixmap,
        text_engine,
        (dec_x, btn_y, btn_w, btn_h),
        "-",
        dec_colors,
        ctx.border_px,
    );
    let centered_val_x = val_x.saturating_add((val_slot_w - val_w) / 2);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        centered_val_x,
        y,
        ctx.row_h,
        value_text,
        colors.fg,
    );
    draw_button(
        pixmap,
        text_engine,
        (inc_x, btn_y, btn_w, btn_h),
        "+",
        inc_colors,
        ctx.border_px,
    );

    layout.regions.push(SettingsHitRegion {
        x: dec_x,
        y: btn_y,
        w: btn_w,
        h: btn_h,
        target: SettingsHit::StepDec(row_idx),
    });
    layout.regions.push(SettingsHitRegion {
        x: inc_x,
        y: btn_y,
        w: btn_w,
        h: btn_h,
        target: SettingsHit::StepInc(row_idx),
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_bar_module_grid(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    start_y: i32,
    row_idx_offset: usize,
    active_list: &[BarModule],
    selected: usize,
    hovered_hit: Option<SettingsHit>,
    chip_h: u32,
    gap_i: i32,
) -> i32 {
    const COLS: usize = 5;
    let total_gaps = u32::try_from(gap_i.saturating_mul(4)).unwrap_or(16);
    let chip_w = ctx.content_w.saturating_sub(total_gaps) / 5;
    let chip_w_i = i32::try_from(chip_w).unwrap_or(100);
    let chip_h_i = i32::try_from(chip_h).unwrap_or(24);
    let mut y = start_y;

    for (i, &module) in ALL_BAR_MODULES.iter().enumerate() {
        let col = i % COLS;
        let row = i / COLS;
        let row_idx = row_idx_offset + i;
        let cx = ctx
            .content_x
            .saturating_add(i32::try_from(col).unwrap_or(0) * (chip_w_i + gap_i));
        let cy = start_y.saturating_add(i32::try_from(row).unwrap_or(0) * (chip_h_i + gap_i));
        let enabled = active_list.contains(&module);
        let mark = if enabled { "[x]" } else { "[ ]" };
        let label = format!("{mark} {}", bar_module_label(module));
        let colors = ctx.row_colors(
            selected == row_idx,
            hovered_hit == Some(SettingsHit::Row(row_idx)),
        );
        fill_rect(pixmap, cx, cy, chip_w, chip_h, colors.bg);
        stroke_rect_border(pixmap, cx, cy, chip_w, chip_h, ctx.border_px, colors.border);
        if selected == row_idx {
            fill_rect(pixmap, cx, cy, ctx.focus_bar_px, chip_h, colors.border);
        }
        let tx = cx
            .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(3))
            .saturating_add(4);
        let shown = truncate_for_width(
            text_engine,
            &label,
            chip_w.saturating_sub(ctx.focus_bar_px + 8),
        );
        let _ = draw_text_in_band(pixmap, text_engine, tx, cy, chip_h, &shown, colors.fg);
        layout.regions.push(SettingsHitRegion {
            x: cx,
            y: cy,
            w: chip_w,
            h: chip_h,
            target: SettingsHit::Row(row_idx),
        });
        y = cy.saturating_add(chip_h_i);
    }
    y
}

/// Renders `evoker:settings` onto a 100 % opaque `Pixmap`.
#[allow(clippy::too_many_lines)]
pub fn draw_settings(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &SettingsState,
    palette: &Palette,
    scale: ScaleFactor,
) -> SettingsLayout {
    let mut layout = SettingsLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*palette);
    let normal = theme.state_colors(ComponentState::Normal);
    let hover = theme.state_colors(ComponentState::Hover);
    let focus = theme.state_colors(ComponentState::Focus);
    let error = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);
    let focus_bar_px = px_u32(scale, LIST_FOCUS_BAR_PX as f32, 2);
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let gap_i = scale.snap_px(GAP).max(3);
    let row_gap_i = scale.snap_px(ROW_GAP).max(2);
    let header_h = px_u32(scale, HEADER_H, 18);
    let tab_bar_h = px_u32(scale, TAB_BAR_H, 18);
    let row_h = px_u32(scale, ROW_H, 18);
    let chip_h = px_u32(scale, CHIP_H, 16);
    let section_h = px_u32(scale, SECTION_H, 12);
    let banner_h = px_u32(scale, BANNER_H, 14);
    let footer_btn_h = px_u32(scale, FOOTER_BTN_H, 18);
    let step_btn_w = px_u32(scale, STEP_BTN_W, 16);

    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));

    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    // Header.
    fill_rect(
        pixmap,
        border_i,
        border_i,
        inner_w,
        header_h,
        palette.surface,
    );
    let header_div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(30));
    fill_rect(
        pixmap,
        border_i,
        header_div_y,
        inner_w,
        border_px,
        palette.border,
    );
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        border_i,
        header_h,
        "[ AJUSTES DE EVOKER SHELL ]",
        palette.accent1,
    );
    let hint = if state.is_editing_text() {
        "EDITANDO: ENTER/ESC"
    } else if state.has_unsaved_changes() {
        "* MODIFICADO  CTRL+S"
    } else {
        "1-4 TABS  CTRL+S GUARDAR"
    };
    let hint_w = i32::try_from(text_engine.shape_line(hint).width_px).unwrap_or(0);
    let hint_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(hint_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        hint_x.max(content_x),
        border_i,
        header_h,
        hint,
        palette.fg,
    );

    // Tab bar (4 clickable tabs).
    let tab_y = header_div_y.saturating_add(border_i);
    let tab_w = inner_w / 4;
    let tab_w_i = i32::try_from(tab_w).unwrap_or(100);
    for (idx, tab) in SettingsTab::ALL.iter().copied().enumerate() {
        let tx = border_i.saturating_add(i32::try_from(idx).unwrap_or(0) * tab_w_i);
        let tw = if idx == 3 {
            inner_w.saturating_sub(tab_w.saturating_mul(3))
        } else {
            tab_w
        };
        let colors = if state.tab() == tab {
            focus
        } else if state.hovered() == Some(SettingsHit::Tab(tab)) {
            hover
        } else {
            normal
        };
        draw_button(
            pixmap,
            text_engine,
            (tx, tab_y, tw, tab_bar_h),
            tab.label(),
            colors,
            border_px,
        );
        layout.regions.push(SettingsHitRegion {
            x: tx,
            y: tab_y,
            w: tw,
            h: tab_bar_h,
            target: SettingsHit::Tab(tab),
        });
    }
    let tab_div_y = tab_y.saturating_add(i32::try_from(tab_bar_h).unwrap_or(28));
    fill_rect(
        pixmap,
        border_i,
        tab_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    // Content body.
    let ctx = DrawCtx {
        content_x,
        content_w,
        row_h,
        border_px,
        focus_bar_px,
        step_btn_w,
        pad_i: (pad_i / 2).max(4),
        normal,
        hover,
        focus,
    };
    let row_step = i32::try_from(row_h).unwrap_or(28).saturating_add(row_gap_i);
    let mut y = tab_div_y.saturating_add(border_i).saturating_add(pad_i);
    let sel = state.selected();
    let hov = state.hovered();
    let draft = state.draft();

    match state.tab() {
        SettingsTab::General => {
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "wallpaper.dir",
                &draft.wallpaper.dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "palette.mode",
                palette_mode_label(draft.palette.mode),
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "palette.refresh",
                "[REFRESCAR PALETA]",
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                3,
                y,
                "general.font_primary",
                &draft.general.font_primary,
                sel == 3,
                hov == Some(SettingsHit::Row(3)),
                sel == 3 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            let font_size_str = format!("{} pt", draft.general.font_size);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                4,
                y,
                "general.font_size",
                &font_size_str,
                sel == 4,
                hov,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                5,
                y,
                "general.animations",
                animations_mode_label(draft.general.animations),
                sel == 5,
                hov == Some(SettingsHit::Row(5)),
                false,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                6,
                y,
                "general.terminal",
                &draft.general.terminal,
                sel == 6,
                hov == Some(SettingsHit::Row(6)),
                sel == 6 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                7,
                y,
                "general.lock_on_startup",
                if draft.general.lock_on_startup {
                    "SI"
                } else {
                    "NO"
                },
                sel == 7,
                hov == Some(SettingsHit::Row(7)),
                false,
            );
        }
        SettingsTab::Bars => {
            let height_str = format!("{} px", draft.bars.height);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "bars.height",
                &height_str,
                sel == 0,
                hov,
            );
            y = y.saturating_add(row_step);

            let vis_str = if draft.bars.always_visible {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "bars.always_visible",
                vis_str,
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step).saturating_add(row_gap_i);

            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                content_x,
                y,
                section_h,
                "bars.top (módulos):",
                palette.fg,
            );
            y = y
                .saturating_add(i32::try_from(section_h).unwrap_or(18))
                .saturating_add(row_gap_i);
            y = draw_bar_module_grid(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                y,
                2,
                &draft.bars.top,
                sel,
                hov,
                chip_h,
                row_gap_i,
            );
            y = y.saturating_add(gap_i);

            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                content_x,
                y,
                section_h,
                "bars.bottom (módulos):",
                palette.fg,
            );
            y = y
                .saturating_add(i32::try_from(section_h).unwrap_or(18))
                .saturating_add(row_gap_i);
            let _ = draw_bar_module_grid(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                y,
                2 + ALL_BAR_MODULES.len(),
                &draft.bars.bottom,
                sel,
                hov,
                chip_h,
                row_gap_i,
            );
        }
        SettingsTab::Widgets => {
            for (idx, kind) in WidgetKind::ALL.iter().copied().enumerate() {
                let enabled = draft.widgets.enabled.contains(&kind);
                let val = if enabled { "[x]" } else { "[ ]" };
                let label = format!("widgets.enabled: {}", kind.as_str());
                draw_key_value_row(
                    pixmap,
                    text_engine,
                    &mut layout,
                    ctx,
                    idx,
                    y,
                    &label,
                    val,
                    sel == idx,
                    hov == Some(SettingsHit::Row(idx)),
                    false,
                );
                y = y.saturating_add(row_step);
            }

            let work_str = format!("{} min", draft.widgets.pomodoro_work_mins);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                5,
                y,
                "widgets.pomodoro_work_mins",
                &work_str,
                sel == 5,
                hov,
            );
            y = y.saturating_add(row_step);

            let break_str = format!("{} min", draft.widgets.pomodoro_break_mins);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                6,
                y,
                "widgets.pomodoro_break_mins",
                &break_str,
                sel == 6,
                hov,
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                7,
                y,
                "widgets.ping_host",
                &draft.widgets.ping_host,
                sel == 7,
                hov == Some(SettingsHit::Row(7)),
                sel == 7 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            let interval_str = format!("{} ms", draft.widgets.ping_interval_ms);
            draw_stepper_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                8,
                y,
                "widgets.ping_interval_ms",
                &interval_str,
                sel == 8,
                hov,
            );
        }
        SettingsTab::Capture => {
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                0,
                y,
                "capture.rec_dir",
                &draft.capture.rec_dir,
                sel == 0,
                hov == Some(SettingsHit::Row(0)),
                sel == 0 && state.is_editing_text(),
            );
            y = y.saturating_add(row_step);

            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                1,
                y,
                "capture.rec_audio",
                rec_audio_label(draft.capture.rec_audio),
                sel == 1,
                hov == Some(SettingsHit::Row(1)),
                false,
            );
            y = y.saturating_add(row_step);

            let remux_str = if draft.capture.rec_remux_mp4 {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                &mut layout,
                ctx,
                2,
                y,
                "capture.rec_remux_mp4",
                remux_str,
                sel == 2,
                hov == Some(SettingsHit::Row(2)),
                false,
            );
        }
    }

    // Footer: inline status/error banner + 3 action buttons.
    let footer_btn_y = i32::try_from(height)
        .unwrap_or(0)
        .saturating_sub(border_i)
        .saturating_sub(pad_i)
        .saturating_sub(i32::try_from(footer_btn_h).unwrap_or(28));
    let banner_y = footer_btn_y
        .saturating_sub(gap_i)
        .saturating_sub(i32::try_from(banner_h).unwrap_or(22));
    let footer_div_y = banner_y.saturating_sub(gap_i).saturating_sub(border_i);

    fill_rect(
        pixmap,
        border_i,
        footer_div_y,
        inner_w,
        border_px,
        palette.border,
    );

    if let Some(banner) = state.banner() {
        let banner_colors = if banner.is_error { error } else { focus };
        fill_rect(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            banner_colors.bg,
        );
        stroke_rect_border(
            pixmap,
            content_x,
            banner_y,
            content_w,
            banner_h,
            border_px,
            banner_colors.border,
        );
        let shown = truncate_for_width(text_engine, &banner.text, content_w.saturating_sub(12));
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            content_x.saturating_add(6),
            banner_y,
            banner_h,
            &shown,
            banner_colors.fg,
        );
    }

    let gap_u = u32::try_from(gap_i).unwrap_or(6);
    let btn_w = content_w.saturating_sub(gap_u.saturating_mul(2)) / 3;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(180);
    let buttons = [
        (SettingsHit::SaveApply, "[GUARDAR Y APLICAR]", focus),
        (SettingsHit::Discard, "[DESCARTAR]", normal),
        (SettingsHit::Close, "[CERRAR]", normal),
    ];
    for (idx, (hit, label, base_colors)) in buttons.into_iter().enumerate() {
        let bx = content_x.saturating_add(i32::try_from(idx).unwrap_or(0) * (btn_w_i + gap_i));
        let bw = if idx == 2 {
            content_w.saturating_sub((btn_w + gap_u).saturating_mul(2))
        } else {
            btn_w
        };
        let colors = if hov == Some(hit) { hover } else { base_colors };
        draw_button(
            pixmap,
            text_engine,
            (bx, footer_btn_y, bw, footer_btn_h),
            label,
            colors,
            border_px,
        );
        layout.regions.push(SettingsHitRegion {
            x: bx,
            y: footer_btn_y,
            w: bw,
            h: footer_btn_h,
            target: hit,
        });
    }

    layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::new_opaque_pixmap;

    fn engine() -> Option<TextEngine> {
        TextEngine::load_default(&mut std::io::sink()).ok()
    }

    fn assert_opaque(pixmap: &Pixmap) {
        for px in pixmap.pixels() {
            assert_eq!(px.alpha(), 255, "settings pixmap must be 100% opaque");
        }
    }

    #[test]
    fn navigation_tabs_and_rows_work() {
        let mut st = SettingsState::new(Config::default());
        assert_eq!(st.tab(), SettingsTab::General);
        assert_eq!(st.selected(), 0);
        assert_eq!(st.move_up(), SettingsOutcome::None);
        assert_eq!(st.move_down(), SettingsOutcome::Redraw);
        assert_eq!(st.selected(), 1);

        assert_eq!(st.select_tab(SettingsTab::Bars), SettingsOutcome::Redraw);
        assert_eq!(st.tab(), SettingsTab::Bars);
        assert_eq!(st.selected(), 0);

        assert_eq!(st.select_tab(SettingsTab::Capture), SettingsOutcome::Redraw);
        assert_eq!(st.move_down(), SettingsOutcome::Redraw);
        assert_eq!(st.move_down(), SettingsOutcome::Redraw);
        assert_eq!(st.move_down(), SettingsOutcome::None);
    }

    #[test]
    fn toggles_preserve_deterministic_order() {
        let mut st = SettingsState::new(Config::default());
        st.select_tab(SettingsTab::Bars);
        // Toggle bars.always_visible (row 1).
        st.move_down();
        assert!(st.draft().bars.always_visible);
        assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
        assert!(!st.draft().bars.always_visible);

        // Toggle Workspaces off then on in bars.top (row 2).
        st.move_down();
        assert!(st.draft().bars.top.contains(&BarModule::Workspaces));
        assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
        assert!(!st.draft().bars.top.contains(&BarModule::Workspaces));
        assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
        assert_eq!(st.draft().bars.top.first(), Some(&BarModule::Workspaces));

        // Toggle widgets.enabled: now_playing (row 4), ping (row 3), then pomodoro (row 0)
        // -> deterministic order [Pomodoro, Ping, NowPlaying].
        st.select_tab(SettingsTab::Widgets);
        assert_eq!(st.click(SettingsHit::Row(4)), SettingsOutcome::Redraw);
        assert_eq!(st.click(SettingsHit::Row(3)), SettingsOutcome::Redraw);
        assert_eq!(st.click(SettingsHit::Row(0)), SettingsOutcome::Redraw);
        assert_eq!(
            st.draft().widgets.enabled,
            vec![
                WidgetKind::Pomodoro,
                WidgetKind::Ping,
                WidgetKind::NowPlaying
            ]
        );
    }

    #[test]
    fn steppers_clamp_to_config_bounds() {
        let mut st = SettingsState::new(Config::default());
        // General -> font_size (row 4)
        for _ in 0..40 {
            assert_eq!(st.click(SettingsHit::StepDec(4)), SettingsOutcome::Redraw);
        }
        assert_eq!(st.draft().general.font_size, FONT_SIZE_MIN);
        for _ in 0..40 {
            assert_eq!(st.click(SettingsHit::StepInc(4)), SettingsOutcome::Redraw);
        }
        assert_eq!(st.draft().general.font_size, FONT_SIZE_MAX);

        // Bars -> height (row 0)
        st.select_tab(SettingsTab::Bars);
        for _ in 0..40 {
            st.click(SettingsHit::StepDec(0));
        }
        assert_eq!(st.draft().bars.height, BAR_HEIGHT_MIN);
        for _ in 0..40 {
            st.click(SettingsHit::StepInc(0));
        }
        assert_eq!(st.draft().bars.height, BAR_HEIGHT_MAX);

        // Widgets -> ping_interval_ms (row 8, step 1000)
        st.select_tab(SettingsTab::Widgets);
        let initial = st.draft().widgets.ping_interval_ms;
        st.click(SettingsHit::StepInc(8));
        assert_eq!(
            st.draft().widgets.ping_interval_ms,
            initial + PING_INTERVAL_STEP_MS
        );
        for _ in 0..100 {
            st.click(SettingsHit::StepDec(8));
        }
        assert_eq!(
            st.draft().widgets.ping_interval_ms,
            WIDGET_PING_INTERVAL_MIN_MS
        );
        for _ in 0..100 {
            st.click(SettingsHit::StepInc(8));
        }
        assert_eq!(
            st.draft().widgets.ping_interval_ms,
            WIDGET_PING_INTERVAL_MAX_MS
        );
    }

    #[test]
    fn text_editing_and_discard_and_save() {
        let mut st = SettingsState::new(Config::default());
        // Row 0 is wallpaper.dir
        assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
        assert!(st.is_editing_text());
        assert_eq!(st.push_text("/extra\n\0"), SettingsOutcome::Redraw);
        assert!(st.draft().wallpaper.dir.ends_with("/extra"));
        assert_eq!(st.backspace(), SettingsOutcome::Redraw);
        assert!(st.draft().wallpaper.dir.ends_with("/extr"));
        // Escape exits editing without closing modal.
        assert_eq!(st.press_escape(), SettingsOutcome::Redraw);
        assert!(!st.is_editing_text());
        // Second Escape closes modal.
        assert_eq!(st.press_escape(), SettingsOutcome::Close);
        // Discard restores baseline.
        assert!(st.has_unsaved_changes());
        assert_eq!(st.click(SettingsHit::Discard), SettingsOutcome::Redraw);
        assert!(!st.has_unsaved_changes());
        // Ctrl+S triggers SaveAndApply.
        assert_eq!(st.press_save(), SettingsOutcome::SaveAndApply);
        // Refresh palette action row (General row 2).
        assert_eq!(
            st.click(SettingsHit::Row(2)),
            SettingsOutcome::RefreshPalette
        );
    }

    #[test]
    fn draw_all_four_tabs_opaque_with_valid_hit_testing() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let (w, h) = scale.physical_size(SETTINGS_WIDTH, SETTINGS_HEIGHT);
        let mut st = SettingsState::new(Config::default());
        st.set_status("Listo");

        for tab in SettingsTab::ALL {
            st.select_tab(tab);
            let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
                return;
            };
            let layout = draw_settings(&mut pixmap, &mut text, &st, &palette, scale);
            assert_opaque(&pixmap);

            // Every tab must expose all 4 tab buttons and all 3 footer buttons within bounds.
            for expected in [
                SettingsHit::Tab(SettingsTab::General),
                SettingsHit::Tab(SettingsTab::Bars),
                SettingsHit::Tab(SettingsTab::Widgets),
                SettingsHit::Tab(SettingsTab::Capture),
                SettingsHit::SaveApply,
                SettingsHit::Discard,
                SettingsHit::Close,
            ] {
                let region = layout
                    .regions
                    .iter()
                    .find(|r| r.target == expected)
                    .expect("expected hit region");
                assert!(i64::from(region.y) + i64::from(region.h) <= i64::from(h));
                assert_eq!(layout.hit_test(region.x + 2, region.y + 2), Some(expected));
            }
        }
    }
}
