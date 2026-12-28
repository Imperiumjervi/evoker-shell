//! Pomodoro desktop TUI widget state and renderer.

use super::*;

/// Active Pomodoro phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroPhase {
    Focus,
    Break,
}

impl PomodoroPhase {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Break => "break",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Focus => "FOCO",
            Self::Break => "DESCANSO",
        }
    }
}

/// Clickable buttons inside `evoker:widget-pomodoro`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PomodoroHitTarget {
    Toggle,
    Reset,
    Skip,
}

/// Pure state machine for the Pomodoro desktop widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PomodoroWidgetState {
    pub work_secs: u32,
    pub break_secs: u32,
    pub remaining_secs: u32,
    pub phase: PomodoroPhase,
    pub running: bool,
    pub cycles: u32,
    pub phase_notice: Option<&'static str>,
    pub hovered: Option<PomodoroHitTarget>,
}

impl PomodoroWidgetState {
    #[must_use]
    pub fn new(work_mins: u16, break_mins: u16) -> Self {
        let work_secs = u32::from(work_mins.max(1)).saturating_mul(60);
        let break_secs = u32::from(break_mins.max(1)).saturating_mul(60);
        Self {
            work_secs,
            break_secs,
            remaining_secs: work_secs,
            phase: PomodoroPhase::Focus,
            running: false,
            cycles: 0,
            phase_notice: None,
            hovered: None,
        }
    }

    pub fn reconfigure(&mut self, work_mins: u16, break_mins: u16) {
        self.work_secs = u32::from(work_mins.max(1)).saturating_mul(60);
        self.break_secs = u32::from(break_mins.max(1)).saturating_mul(60);
        let max_phase = self.phase_total_secs();
        if !self.running || self.remaining_secs > max_phase {
            self.remaining_secs = max_phase;
        }
    }

    #[must_use]
    pub const fn phase_total_secs(&self) -> u32 {
        match self.phase {
            PomodoroPhase::Focus => self.work_secs,
            PomodoroPhase::Break => self.break_secs,
        }
    }

    pub fn start(&mut self) {
        self.running = true;
        self.phase_notice = None;
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    pub fn toggle(&mut self) {
        if self.running {
            self.pause();
        } else {
            self.start();
        }
    }

    pub fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.phase_total_secs();
        self.phase_notice = None;
    }

    pub fn skip(&mut self) {
        self.running = false;
        self.advance_phase(false);
    }

    /// Advances the timer by 1 second when running. Returns `true` if a phase finished.
    pub fn tick_one_sec(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            return false;
        }
        self.advance_phase(true);
        true
    }

    pub(super) fn advance_phase(&mut self, completed_naturally: bool) {
        match self.phase {
            PomodoroPhase::Focus => {
                if completed_naturally {
                    self.cycles = self.cycles.saturating_add(1);
                    self.phase_notice = Some("! FOCO COMPLETADO -> DESCANSO");
                } else {
                    self.phase_notice = None;
                }
                self.phase = PomodoroPhase::Break;
                self.remaining_secs = self.break_secs;
            }
            PomodoroPhase::Break => {
                self.phase_notice = if completed_naturally {
                    Some("! DESCANSO FIN -> FOCO")
                } else {
                    None
                };
                self.phase = PomodoroPhase::Focus;
                self.remaining_secs = self.work_secs;
            }
        }
    }

    pub fn set_hovered(&mut self, target: Option<PomodoroHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    #[must_use]
    pub fn formatted_time(&self) -> String {
        let mins = self.remaining_secs / 60;
        let secs = self.remaining_secs % 60;
        format!("{mins:02}:{secs:02}")
    }

    #[must_use]
    pub fn progress_percent(&self) -> u8 {
        let total = self.phase_total_secs().max(1);
        let elapsed = total.saturating_sub(self.remaining_secs);
        let pct = (u64::from(elapsed) * 100) / u64::from(total);
        u8::try_from(pct.min(100)).unwrap_or(100)
    }
}

/// Renders `evoker:widget-pomodoro` onto an opaque pixmap.
pub fn draw_pomodoro_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    state: &PomodoroWidgetState,
) -> WidgetLayout<PomodoroHitTarget> {
    let mut layout = WidgetLayout::default();
    let accent_frame = state.running || state.phase_notice.is_some();
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        "[ POMODORO ]",
        Some(if state.running { "ACTIVO" } else { "PAUSA" }),
        accent_frame,
    );

    let row_h = scale.snap_px(ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);

    // Phase + cycle counter + MM:SS.
    let status_line = format!(
        "{}  {}   #{}",
        state.phase.label(),
        state.formatted_time(),
        state.cycles
    );
    let time_color = if state.phase == PomodoroPhase::Focus {
        palette.accent1
    } else {
        palette.accent2
    };
    let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &status_line, time_color);
    y = y.saturating_add(row_h).saturating_add(scale.snap_px(2.0));

    // Progress bar (100% opaque TUI bar).
    let bar_h = scale.snap_px(12.0).max(4);
    let bar_hu = u32::try_from(bar_h).unwrap_or(4);
    let inner_wu = u32::try_from(inner_w).unwrap_or(1);
    fill_rect(pixmap, inner_x, y, inner_wu, bar_hu, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        inner_wu,
        bar_hu,
        border_px,
        palette.border,
    );
    let fill_w = (u64::from(inner_wu.saturating_sub(border_px.saturating_mul(2)))
        * u64::from(state.progress_percent()))
        / 100;
    let fill_wu = u32::try_from(fill_w).unwrap_or(0);
    if fill_wu > 0 {
        fill_rect(
            pixmap,
            inner_x.saturating_add(i32::try_from(border_px).unwrap_or(1)),
            y.saturating_add(i32::try_from(border_px).unwrap_or(1)),
            fill_wu,
            bar_hu.saturating_sub(border_px.saturating_mul(2)).max(1),
            time_color,
        );
    }
    y = y.saturating_add(bar_h).saturating_add(scale.snap_px(6.0));

    // Optional notice or hint row.
    let hint = state
        .phase_notice
        .unwrap_or("CLICK O `evoker ctl widget pomodoro`");
    let hint_color = if state.phase_notice.is_some() {
        palette.accent2
    } else {
        palette.muted
    };
    let hint_h = scale.snap_px(16.0).max(1);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        u32::try_from(hint_h).unwrap_or(1),
        &truncate_chars(hint, 32),
        hint_color,
    );
    y = y.saturating_add(hint_h).saturating_add(scale.snap_px(6.0));

    // Three clickable TUI buttons: INICIAR/PAUSAR, REINICIAR, SALTAR.
    let gap = scale.snap_px(4.0).max(2);
    let btn_w = (inner_w.saturating_sub(gap.saturating_mul(2)) / 3).max(1);
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let buttons = [
        (
            PomodoroHitTarget::Toggle,
            if state.running { "PAUSAR" } else { "INICIAR" },
            state.running,
        ),
        (PomodoroHitTarget::Reset, "REINICIAR", false),
        (PomodoroHitTarget::Skip, "SALTAR", false),
    ];
    for (idx, (target, label, active)) in buttons.into_iter().enumerate() {
        let idx_i32 = i32::try_from(idx).unwrap_or(0);
        let bx = inner_x.saturating_add(idx_i32.saturating_mul(btn_w.saturating_add(gap)));
        let hovered = state.hovered == Some(target);
        draw_button(
            pixmap, text, palette, border_px, bx, y, btn_w, btn_h, label, hovered, active,
        );
        layout.regions.push(WidgetHitRegion {
            x: bx,
            y,
            w: u32::try_from(btn_w).unwrap_or(1),
            h: u32::try_from(btn_h).unwrap_or(1),
            target,
        });
    }

    layout
}

// ============================================================================
// 2. Notes / Todo Widget
// ============================================================================
