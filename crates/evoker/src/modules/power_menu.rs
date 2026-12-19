//! Ephemeral modal `Energía y sesión` (`evoker:power`): `Bloquear`, `Cerrar sesión (niri)`,
//! `Suspender`, `Reiniciar` and `Apagar` with a pure, testable inline confirmation state machine,
//! a one-shot resource summary (`CPU`, `RAM`, `GPU`, `TMP`, `BAT`; no periodic timers) and the
//! `B` shortcut that opens `btop` in `general.terminal`.
//!
//! 100 % opaque (`r = 0`, `1 px` border), centered on the active output, keyboard
//! (`↑/↓`, `Enter`, `Esc`, `B`) and `wl_pointer` (hover + click) navigable.

use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};
use tiny_skia::Pixmap;

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::metrics::{
    CpuTimes, cpu_usage_percent, parse_proc_meminfo, parse_proc_stat, read_gpu_busy_percent,
    read_hwmon_temp_c,
};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:power` in pixels.
pub const POWER_MENU_WIDTH: u32 = 420;

/// Logical height of `evoker:power` in pixels.
pub const POWER_MENU_HEIGHT: u32 = 384;

/// Short blocking gap between the two `/proc/stat` reads of the one-shot CPU sample.
const CPU_SAMPLE_GAP: Duration = Duration::from_millis(30);

const HEADER_H: f32 = 32.0;
const ROW_H: f32 = 32.0;
const CONFIRM_H: f32 = 78.0;
const SUMMARY_H: f32 = 24.0;
const BTOP_H: f32 = 30.0;
const PAD: f32 = 10.0;
const GAP: f32 = 8.0;

/// The 5 power/session actions in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMenuAction {
    Lock,
    Logout,
    Suspend,
    Reboot,
    PowerOff,
}

impl PowerMenuAction {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Logout,
        Self::Suspend,
        Self::Reboot,
        Self::PowerOff,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lock => "Bloquear sesión",
            Self::Logout => "Cerrar sesión (niri)",
            Self::Suspend => "Suspender equipo",
            Self::Reboot => "Reiniciar equipo",
            Self::PowerOff => "Apagar equipo",
        }
    }

    /// `true` for destructive actions that require inline `ENTER`/`ESC` confirmation.
    #[must_use]
    pub const fn requires_confirmation(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::PowerOff)
    }

    /// Static confirmation prompt shown in the inline confirmation panel.
    #[must_use]
    pub const fn confirm_prompt(self) -> &'static str {
        match self {
            Self::Logout => "¿CERRAR SESIÓN?",
            Self::Reboot => "¿REINICIAR EQUIPO?",
            Self::PowerOff => "¿CONFIRMAR APAGADO?",
            Self::Lock | Self::Suspend => "",
        }
    }

    /// `true` when the confirmation uses the static alert block (shutdown only).
    #[must_use]
    pub const fn uses_alert_block(self) -> bool {
        matches!(self, Self::PowerOff)
    }
}

/// Interactive pointer target inside `evoker:power`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMenuHit {
    Action(usize),
    Confirm,
    Cancel,
    Btop,
}

/// Result of feeding one input event into [`PowerMenuState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMenuOutcome {
    /// Nothing changed.
    None,
    /// Visual state changed; repaint.
    Redraw,
    /// Run the action and close the modal.
    Execute(PowerMenuAction),
    /// Launch `btop` in the configured terminal and close the modal.
    OpenBtop,
    /// Close the modal.
    Close,
}

/// One-shot resource summary rendered in the modal footer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResourceSummary {
    pub cpu: Option<u8>,
    pub ram: Option<u8>,
    pub gpu: Option<u8>,
    pub temp_c: Option<i32>,
    pub battery: Option<String>,
}

impl ResourceSummary {
    /// Builds the summary from raw readings (pure, testable).
    #[must_use]
    pub fn from_raw(
        cpu_prev: Option<CpuTimes>,
        cpu_curr: Option<CpuTimes>,
        ram: Option<u8>,
        temp_c: Option<i32>,
        gpu: Option<u8>,
        battery: Option<&str>,
    ) -> Self {
        let cpu = match (cpu_prev, cpu_curr) {
            (Some(prev), Some(curr)) => Some(cpu_usage_percent(prev, curr)),
            _ => None,
        };
        Self {
            cpu,
            ram,
            gpu,
            temp_c,
            battery: battery
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        }
    }

    /// Takes a single reading of `/proc`, `hwmon` and DRM (no timers; every failure degrades to `--`).
    #[must_use]
    pub fn sample(battery: Option<&str>) -> Self {
        let first = read_cpu_times();
        thread::sleep(CPU_SAMPLE_GAP);
        let second = read_cpu_times();
        let ram = fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| parse_proc_meminfo(&s));
        let temp = read_hwmon_temp_c(Path::new("/sys/class/hwmon"));
        let gpu = read_gpu_busy_percent(Path::new("/sys/class/drm"));
        Self::from_raw(first, second, ram, temp, gpu, battery)
    }

    /// Footer text, e.g. `CPU 12%  RAM 40%  GPU 3%  TMP 55C  BAT 84%+` (`GPU`/`BAT` omitted if absent).
    #[must_use]
    pub fn text(&self) -> String {
        fn pct(label: &str, v: Option<u8>) -> String {
            v.map_or_else(|| format!("{label} --"), |p| format!("{label} {p}%"))
        }
        let mut parts = vec![pct("CPU", self.cpu), pct("RAM", self.ram)];
        if let Some(gpu) = self.gpu {
            parts.push(format!("GPU {gpu}%"));
        }
        parts.push(
            self.temp_c
                .map_or_else(|| "TMP --".to_owned(), |t| format!("TMP {t}C")),
        );
        if let Some(ref bat) = self.battery {
            parts.push(bat.clone());
        }
        parts.join("  ")
    }
}

fn read_cpu_times() -> Option<CpuTimes> {
    fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|s| parse_proc_stat(&s))
}

/// Builds the detached `btop` argv: `<terminal...> [-e] btop` (`None` for an empty terminal).
#[must_use]
pub fn btop_argv(terminal: &str) -> Option<Vec<String>> {
    let mut argv: Vec<String> = terminal.split_whitespace().map(str::to_owned).collect();
    if argv.is_empty() {
        return None;
    }
    if !argv.iter().any(|a| a == "-e" || a == "--") {
        argv.push("-e".to_owned());
    }
    argv.push("btop".to_owned());
    Some(argv)
}

/// Pure state machine of the modal (selection, hover, inline confirmation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerMenuState {
    selected: usize,
    hovered: Option<PowerMenuHit>,
    pending: Option<PowerMenuAction>,
    summary: ResourceSummary,
}

impl PowerMenuState {
    #[must_use]
    pub fn new(summary: ResourceSummary) -> Self {
        Self {
            selected: 0,
            hovered: None,
            pending: None,
            summary,
        }
    }

    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub fn selected_action(&self) -> PowerMenuAction {
        PowerMenuAction::ALL[self.selected.min(PowerMenuAction::ALL.len() - 1)]
    }

    /// Action awaiting inline confirmation, if any.
    #[must_use]
    pub const fn pending(&self) -> Option<PowerMenuAction> {
        self.pending
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<PowerMenuHit> {
        self.hovered
    }

    #[must_use]
    pub const fn summary(&self) -> &ResourceSummary {
        &self.summary
    }

    pub fn move_up(&mut self) -> PowerMenuOutcome {
        if self.pending.is_some() || self.selected == 0 {
            return PowerMenuOutcome::None;
        }
        self.selected -= 1;
        PowerMenuOutcome::Redraw
    }

    pub fn move_down(&mut self) -> PowerMenuOutcome {
        if self.pending.is_some() || self.selected + 1 >= PowerMenuAction::ALL.len() {
            return PowerMenuOutcome::None;
        }
        self.selected += 1;
        PowerMenuOutcome::Redraw
    }

    /// `Enter`: confirms a pending action or activates (or arms confirmation for) the selection.
    pub fn press_enter(&mut self) -> PowerMenuOutcome {
        if let Some(action) = self.pending.take() {
            return PowerMenuOutcome::Execute(action);
        }
        let action = self.selected_action();
        if action.requires_confirmation() {
            self.pending = Some(action);
            self.hovered = None;
            PowerMenuOutcome::Redraw
        } else {
            PowerMenuOutcome::Execute(action)
        }
    }

    /// `Esc`: cancels a pending confirmation, otherwise closes the modal.
    pub fn press_escape(&mut self) -> PowerMenuOutcome {
        if self.pending.take().is_some() {
            PowerMenuOutcome::Redraw
        } else {
            PowerMenuOutcome::Close
        }
    }

    /// `B`: opens `btop` (ignored while a confirmation is pending).
    pub fn press_b(&mut self) -> PowerMenuOutcome {
        if self.pending.is_some() {
            PowerMenuOutcome::None
        } else {
            PowerMenuOutcome::OpenBtop
        }
    }

    /// Pointer click on `hit` (rows are inert while a confirmation is pending).
    pub fn click(&mut self, hit: PowerMenuHit) -> PowerMenuOutcome {
        match hit {
            PowerMenuHit::Action(idx) => {
                if self.pending.is_some() || idx >= PowerMenuAction::ALL.len() {
                    return PowerMenuOutcome::None;
                }
                self.selected = idx;
                self.press_enter()
            }
            PowerMenuHit::Confirm => match self.pending.take() {
                Some(action) => PowerMenuOutcome::Execute(action),
                None => PowerMenuOutcome::None,
            },
            PowerMenuHit::Cancel => {
                if self.pending.take().is_some() {
                    PowerMenuOutcome::Redraw
                } else {
                    PowerMenuOutcome::None
                }
            }
            PowerMenuHit::Btop => self.press_b(),
        }
    }

    /// Updates pointer hover; returns `true` when it changed.
    pub fn set_hovered(&mut self, target: Option<PowerMenuHit>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Physical-pixel clickable region recorded during [`draw_power_menu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerMenuHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: PowerMenuHit,
}

impl PowerMenuHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_power_menu`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PowerMenuLayout {
    pub regions: Vec<PowerMenuHitRegion>,
}

impl PowerMenuLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<PowerMenuHit> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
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

/// Renders `evoker:power` onto a 100 % opaque `Pixmap`.
#[allow(clippy::too_many_lines)]
pub fn draw_power_menu(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &PowerMenuState,
    palette: &Palette,
    scale: ScaleFactor,
) -> PowerMenuLayout {
    let mut layout = PowerMenuLayout::default();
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
    let inner_w = width.saturating_sub(border_px.saturating_mul(2));
    let pad = px_u32(scale, PAD, 4);
    let pad_i = i32::try_from(pad).unwrap_or(10);
    let gap_i = scale.snap_px(GAP).max(3);
    let header_h = px_u32(scale, HEADER_H, 18);
    let row_h = px_u32(scale, ROW_H, 18);
    let confirm_h = px_u32(scale, CONFIRM_H, 40);
    let summary_h = px_u32(scale, SUMMARY_H, 14);
    let btop_h = px_u32(scale, BTOP_H, 18);
    let content_x = border_i.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(pad.saturating_mul(2));
    let content_w_i = i32::try_from(content_w).unwrap_or(0);
    let pending = state.pending();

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
    let div_y = border_i.saturating_add(i32::try_from(header_h).unwrap_or(32));
    fill_rect(pixmap, border_i, div_y, inner_w, border_px, palette.border);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        border_i,
        header_h,
        "ENERGÍA Y SESIÓN",
        palette.fg,
    );

    // Action rows.
    let focus_bar_w = px_u32(scale, f32::from(LIST_FOCUS_BAR_PX), 2);
    let text_x = content_x.saturating_add(scale.snap_px(10.0).max(5));
    let mut y = div_y.saturating_add(border_i).saturating_add(gap_i);
    for (idx, action) in PowerMenuAction::ALL.iter().copied().enumerate() {
        let is_pending_row = pending == Some(action);
        let is_selected = idx == state.selected_index();
        let is_hovered = pending.is_none() && state.hovered() == Some(PowerMenuHit::Action(idx));
        let colors = if is_pending_row {
            Some(if action.uses_alert_block() {
                error
            } else {
                focus
            })
        } else if pending.is_none() && is_selected {
            Some(focus)
        } else if is_hovered {
            Some(hover)
        } else {
            None
        };
        if let Some(c) = colors {
            fill_rect(pixmap, content_x, y, content_w, row_h, c.bg);
            stroke_rect_border(pixmap, content_x, y, content_w, row_h, border_px, c.border);
            if let Some(bar) = c.focus_bar.filter(|_| !is_pending_row) {
                fill_rect(pixmap, content_x, y, focus_bar_w, row_h, bar);
            }
        }
        if pending.is_none() {
            layout.regions.push(PowerMenuHitRegion {
                x: content_x,
                y,
                w: content_w,
                h: row_h,
                target: PowerMenuHit::Action(idx),
            });
        }
        let fg = match (pending, colors) {
            (Some(_), _) if !is_pending_row => palette.muted,
            (_, Some(c)) => c.fg,
            _ => palette.fg,
        };
        let _ = draw_text_in_band(pixmap, text_engine, text_x, y, row_h, action.label(), fg);
        if action.requires_confirmation() {
            let tag = "· CONFIRMA";
            let tag_w = i32::try_from(text_engine.shape_line(tag).width_px).unwrap_or(0);
            let tag_x = content_x
                .saturating_add(content_w_i)
                .saturating_sub(tag_w)
                .saturating_sub(scale.snap_px(8.0).max(4));
            let _ = draw_text_in_band(pixmap, text_engine, tag_x, y, row_h, tag, palette.muted);
        }
        y = y.saturating_add(i32::try_from(row_h).unwrap_or(32));
    }
    y = y.saturating_add(gap_i);

    // Inline confirmation panel / hints (fixed height: no resize on confirmation).
    match pending {
        Some(action) => {
            let alert = action.uses_alert_block();
            let accent = if alert { error } else { focus };
            fill_rect(pixmap, content_x, y, content_w, confirm_h, palette.bg);
            stroke_rect_border(
                pixmap,
                content_x,
                y,
                content_w,
                confirm_h,
                border_px,
                accent.border,
            );
            let title_h = confirm_h / 2;
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                text_x,
                y,
                title_h,
                action.confirm_prompt(),
                accent.fg,
            );
            let btn_gap = scale.snap_px(8.0).max(3);
            let btn_pad = scale.snap_px(6.0).max(3);
            let btn_w =
                u32::try_from((content_w_i - btn_pad * 2 - btn_gap).max(2) / 2).unwrap_or(1);
            let btn_h = confirm_h
                .saturating_sub(title_h)
                .saturating_sub(u32::try_from(btn_pad).unwrap_or(3));
            let btn_y = y.saturating_add(i32::try_from(title_h).unwrap_or(0));
            let confirm_x = content_x.saturating_add(btn_pad);
            let cancel_x = confirm_x
                .saturating_add(i32::try_from(btn_w).unwrap_or(0))
                .saturating_add(btn_gap);
            let confirm_colors = if state.hovered() == Some(PowerMenuHit::Confirm) {
                focus
            } else if alert {
                error
            } else {
                normal
            };
            let cancel_colors = if state.hovered() == Some(PowerMenuHit::Cancel) {
                hover
            } else {
                normal
            };
            draw_button(
                pixmap,
                text_engine,
                (confirm_x, btn_y, btn_w, btn_h),
                "ENTER · CONFIRMAR",
                confirm_colors,
                border_px,
            );
            draw_button(
                pixmap,
                text_engine,
                (cancel_x, btn_y, btn_w, btn_h),
                "ESC · CANCELAR",
                cancel_colors,
                border_px,
            );
            layout.regions.push(PowerMenuHitRegion {
                x: confirm_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                target: PowerMenuHit::Confirm,
            });
            layout.regions.push(PowerMenuHitRegion {
                x: cancel_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
                target: PowerMenuHit::Cancel,
            });
        }
        None => {
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                text_x,
                y,
                confirm_h,
                "↑/↓ MOVER  ENTER ELEGIR  ESC CERRAR",
                palette.muted,
            );
        }
    }
    y = y
        .saturating_add(i32::try_from(confirm_h).unwrap_or(78))
        .saturating_add(gap_i);

    // Resource summary (single reading at open).
    fill_rect(pixmap, border_i, y, inner_w, border_px, palette.border);
    let summary_y = y.saturating_add(border_i);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        summary_y,
        summary_h,
        &state.summary().text(),
        palette.fg,
    );
    y = summary_y
        .saturating_add(i32::try_from(summary_h).unwrap_or(24))
        .saturating_add(scale.snap_px(4.0).max(2));

    // `btop` button.
    let btop_hovered = pending.is_none() && state.hovered() == Some(PowerMenuHit::Btop);
    let btop_colors = if pending.is_some() {
        theme.state_colors(ComponentState::Disabled)
    } else if btop_hovered {
        hover
    } else {
        normal
    };
    draw_button(
        pixmap,
        text_engine,
        (content_x, y, content_w, btop_h),
        "[ B · ABRIR BTOP EN TERMINAL ]",
        btop_colors,
        border_px,
    );
    if pending.is_none() {
        layout.regions.push(PowerMenuHitRegion {
            x: content_x,
            y,
            w: content_w,
            h: btop_h,
            target: PowerMenuHit::Btop,
        });
    }
    layout
}

#[cfg(test)]
mod tests {
    use evoker_core::palette::Palette;

    use super::{
        POWER_MENU_HEIGHT, POWER_MENU_WIDTH, PowerMenuAction, PowerMenuHit, PowerMenuOutcome,
        PowerMenuState, ResourceSummary, btop_argv, draw_power_menu,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::metrics::CpuTimes;
    use crate::wayland::output::ScaleFactor;

    fn menu() -> PowerMenuState {
        PowerMenuState::new(ResourceSummary::default())
    }

    fn select(state: &mut PowerMenuState, action: PowerMenuAction) {
        while state.selected_action() != action {
            let _ = state.move_down();
        }
    }

    #[test]
    fn lock_and_suspend_execute_without_confirmation() {
        let mut state = menu();
        assert_eq!(
            state.press_enter(),
            PowerMenuOutcome::Execute(PowerMenuAction::Lock)
        );
        select(&mut state, PowerMenuAction::Suspend);
        assert_eq!(
            state.press_enter(),
            PowerMenuOutcome::Execute(PowerMenuAction::Suspend)
        );
        assert_eq!(state.pending(), None);
    }

    #[test]
    fn destructive_actions_require_enter_to_confirm_and_esc_to_cancel() {
        for action in [
            PowerMenuAction::Logout,
            PowerMenuAction::Reboot,
            PowerMenuAction::PowerOff,
        ] {
            let mut state = menu();
            select(&mut state, action);
            assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
            assert_eq!(state.pending(), Some(action));
            // Esc cancels the confirmation without closing the modal.
            assert_eq!(state.press_escape(), PowerMenuOutcome::Redraw);
            assert_eq!(state.pending(), None);
            // Second Enter arms again; third confirms.
            assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
            assert_eq!(state.press_enter(), PowerMenuOutcome::Execute(action));
            assert_eq!(state.pending(), None);
        }
    }

    #[test]
    fn escape_closes_only_when_idle_and_navigation_is_locked_while_pending() {
        let mut state = menu();
        assert_eq!(state.press_escape(), PowerMenuOutcome::Close);
        assert_eq!(state.move_up(), PowerMenuOutcome::None);
        select(&mut state, PowerMenuAction::PowerOff);
        assert_eq!(state.move_down(), PowerMenuOutcome::None);
        assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
        let before = state.selected_index();
        assert_eq!(state.move_up(), PowerMenuOutcome::None);
        assert_eq!(state.selected_index(), before);
        assert_eq!(state.press_b(), PowerMenuOutcome::None);
    }

    #[test]
    fn b_shortcut_opens_btop_when_idle() {
        let mut state = menu();
        assert_eq!(state.press_b(), PowerMenuOutcome::OpenBtop);
        assert_eq!(state.click(PowerMenuHit::Btop), PowerMenuOutcome::OpenBtop);
    }

    #[test]
    fn pointer_clicks_follow_the_same_confirmation_flow() {
        let mut state = menu();
        // Row 4 = PowerOff.
        assert_eq!(
            state.click(PowerMenuHit::Action(4)),
            PowerMenuOutcome::Redraw
        );
        assert_eq!(state.pending(), Some(PowerMenuAction::PowerOff));
        // Rows are inert while pending.
        assert_eq!(state.click(PowerMenuHit::Action(0)), PowerMenuOutcome::None);
        assert_eq!(state.click(PowerMenuHit::Cancel), PowerMenuOutcome::Redraw);
        assert_eq!(state.pending(), None);
        assert_eq!(state.click(PowerMenuHit::Confirm), PowerMenuOutcome::None);
        assert_eq!(
            state.click(PowerMenuHit::Action(4)),
            PowerMenuOutcome::Redraw
        );
        assert_eq!(
            state.click(PowerMenuHit::Confirm),
            PowerMenuOutcome::Execute(PowerMenuAction::PowerOff)
        );
        assert_eq!(
            state.click(PowerMenuHit::Action(99)),
            PowerMenuOutcome::None
        );
    }

    #[test]
    fn only_destructive_actions_require_confirmation_and_shutdown_has_alert_block() {
        assert!(!PowerMenuAction::Lock.requires_confirmation());
        assert!(!PowerMenuAction::Suspend.requires_confirmation());
        assert!(PowerMenuAction::Logout.requires_confirmation());
        assert!(PowerMenuAction::Reboot.requires_confirmation());
        assert!(PowerMenuAction::PowerOff.requires_confirmation());
        assert!(PowerMenuAction::PowerOff.uses_alert_block());
        assert!(!PowerMenuAction::Reboot.uses_alert_block());
        assert_eq!(
            PowerMenuAction::PowerOff.confirm_prompt(),
            "¿CONFIRMAR APAGADO?"
        );
    }

    #[test]
    fn hover_changes_are_reported_once() {
        let mut state = menu();
        assert!(state.set_hovered(Some(PowerMenuHit::Btop)));
        assert!(!state.set_hovered(Some(PowerMenuHit::Btop)));
        assert!(state.set_hovered(None));
    }

    #[test]
    fn summary_formats_available_metrics_and_degrades_cleanly() {
        let prev = CpuTimes {
            idle: 100,
            total: 200,
        };
        let curr = CpuTimes {
            idle: 150,
            total: 300,
        };
        let full = ResourceSummary::from_raw(
            Some(prev),
            Some(curr),
            Some(40),
            Some(55),
            Some(7),
            Some("BAT 84%+"),
        );
        assert_eq!(full.text(), "CPU 50%  RAM 40%  GPU 7%  TMP 55C  BAT 84%+");
        let bare = ResourceSummary::from_raw(None, None, None, None, None, None);
        assert_eq!(bare.text(), "CPU --  RAM --  TMP --");
    }

    #[test]
    fn btop_argv_inserts_exec_flag_once() {
        assert_eq!(
            btop_argv("alacritty"),
            Some(vec![
                "alacritty".to_owned(),
                "-e".to_owned(),
                "btop".to_owned()
            ])
        );
        assert_eq!(
            btop_argv("kitty --"),
            Some(vec!["kitty".to_owned(), "--".to_owned(), "btop".to_owned()])
        );
        assert_eq!(btop_argv("   "), None);
    }

    #[test]
    fn draw_is_opaque_and_layout_matches_confirmation_state() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
            let (w, h) = scale.physical_size(POWER_MENU_WIDTH, POWER_MENU_HEIGHT);
            let mut idle = menu();
            let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
                return;
            };
            let layout = draw_power_menu(&mut pixmap, &mut text, &idle, &palette, scale);
            assert_opaque(&pixmap);
            // 5 rows + btop button.
            assert_eq!(layout.regions.len(), 6);
            let btop = layout.regions[5];
            assert_eq!(btop.target, PowerMenuHit::Btop);
            assert!(i64::from(btop.y) + i64::from(btop.h) <= i64::from(h));
            assert_eq!(
                layout.hit_test(btop.x + 2, btop.y + 2),
                Some(PowerMenuHit::Btop)
            );

            select(&mut idle, PowerMenuAction::PowerOff);
            let _ = idle.press_enter();
            let Ok(mut pending_pm) = new_opaque_pixmap(w, h, palette.bg) else {
                return;
            };
            let pending_layout =
                draw_power_menu(&mut pending_pm, &mut text, &idle, &palette, scale);
            assert_opaque(&pending_pm);
            assert_eq!(pending_layout.regions.len(), 2);
            assert_eq!(pending_layout.regions[0].target, PowerMenuHit::Confirm);
            assert_eq!(pending_layout.regions[1].target, PowerMenuHit::Cancel);
            assert_ne!(pixmap.data(), pending_pm.data());
        }
    }
}
