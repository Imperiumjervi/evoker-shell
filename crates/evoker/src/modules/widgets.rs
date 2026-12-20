//! Stage 4A Desktop TUI widgets (`Layer::Bottom`, `exclusive_zone = 0`):
//! - `evoker:widget-pomodoro` — Focus/break timer with TUI progress bar and controls.
//! - `evoker:widget-notes` — Compact checklist with atomic JSON persistence and quick input.
//! - `evoker:widget-command` — Direct `argv` command runner (no shell) with bounded timeout.
//! - `evoker:widget-ping` — Background ICMP latency probe with average and TUI sparkline.

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use calloop::channel::Sender;
use evoker_core::{
    config::{WidgetKind, WidgetsConfig},
    palette::{Palette, Rgb},
    theme::{ComponentState, Theme},
};
use serde::{Deserialize, Serialize};
use tiny_skia::Pixmap;

use crate::modules::bar_common::Painter;
use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::mpris::PlaybackStatus;
use crate::wayland::output::ScaleFactor;

/// Logical width shared by all five desktop widgets.
pub const WIDGET_WIDTH: u32 = 276;
/// Logical height of `evoker:widget-pomodoro`.
pub const POMODORO_HEIGHT: u32 = 136;
/// Logical height of `evoker:widget-notes`.
pub const NOTES_HEIGHT: u32 = 196;
/// Logical height of `evoker:widget-command`.
pub const COMMAND_HEIGHT: u32 = 148;
/// Logical height of `evoker:widget-ping`.
pub const PING_HEIGHT: u32 = 140;
/// Logical height of `evoker:widget-now-playing`.
pub const NOW_PLAYING_HEIGHT: u32 = 132;

/// Shared logical height of the draggable `[ HEADER ]` bar on every desktop widget.
pub const HEADER_H: f32 = 24.0;
const PAD: f32 = 8.0;
const BUTTON_H: f32 = 22.0;
const ROW_H: f32 = 20.0;
const MAX_VISIBLE_NOTES: usize = 5;
const MAX_NOTE_TEXT_CHARS: usize = 120;
const MAX_COMMAND_OUTPUT_BYTES: usize = 4096;
const MAX_COMMAND_LINES: usize = 3;
const MAX_PING_SAMPLES: usize = 16;

/// Background worker completions delivered over a `calloop` channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WidgetBgEvent {
    CommandDone {
        exit_code: Option<i32>,
        timed_out: bool,
        duration_ms: u64,
        output_lines: Vec<String>,
        error: Option<String>,
    },
    PingDone {
        sample: PingSample,
    },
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

    fn advance_phase(&mut self, completed_naturally: bool) {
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
    state: &PomodoroWidgetState,
) -> WidgetLayout<PomodoroHitTarget> {
    let mut layout = WidgetLayout::default();
    let accent_frame = state.running || state.phase_notice.is_some();
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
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

/// Single persisted note/task item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteItem {
    pub text: String,
    pub done: bool,
}

/// Clickable regions inside `evoker:widget-notes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesHitTarget {
    ToggleItem(usize),
    RemoveItem(usize),
    ClearDone,
    InputArea,
}

/// State and atomic JSON persistence for `evoker:widget-notes`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NotesWidgetState {
    pub items: Vec<NoteItem>,
    pub draft: String,
    pub focused: bool,
    pub hovered: Option<NotesHitTarget>,
}

impl NotesWidgetState {
    /// Loads notes from `path`, returning an empty list if the file does not exist.
    pub fn load_from_file(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(raw) => {
                let items: Vec<NoteItem> = serde_json::from_str(&raw).unwrap_or_default();
                Ok(Self {
                    items,
                    ..Self::default()
                })
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }

    /// Atomically persists notes to `path` (`write temp` + `rename`).
    pub fn save_to_file(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = serde_json::to_string_pretty(&self.items)
            .map_err(|err| io::Error::other(err.to_string()))?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("widgets-notes.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
        fs::write(&tmp_path, payload)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }

    pub fn add(&mut self, text: impl Into<String>) -> bool {
        let trimmed = text.into().trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        self.items.push(NoteItem {
            text: truncate_chars(&trimmed, MAX_NOTE_TEXT_CHARS),
            done: false,
        });
        true
    }

    pub fn toggle(&mut self, index: usize) -> bool {
        let Some(item) = self.items.get_mut(index) else {
            return false;
        };
        item.done = !item.done;
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        true
    }

    pub fn clear_done(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|item| !item.done);
        before.saturating_sub(self.items.len())
    }

    #[must_use]
    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|i| i.done).count()
    }

    pub fn push_draft_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if self.draft.chars().count() < MAX_NOTE_TEXT_CHARS {
                self.draft.push(ch);
                changed = true;
            }
        }
        changed
    }

    pub fn pop_draft_char(&mut self) -> bool {
        self.draft.pop().is_some()
    }

    pub fn commit_draft(&mut self) -> bool {
        let text = std::mem::take(&mut self.draft);
        self.add(text)
    }

    pub fn set_hovered(&mut self, target: Option<NotesHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Renders `evoker:widget-notes` onto an opaque pixmap.
pub fn draw_notes_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    state: &NotesWidgetState,
) -> WidgetLayout<NotesHitTarget> {
    let mut layout = WidgetLayout::default();
    let count_badge = format!("{}/{}", state.done_count(), state.items.len());
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        "[ NOTAS ]",
        Some(&count_badge),
        state.focused,
    );

    let row_h = scale.snap_px(ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);
    let del_w = scale.snap_px(20.0).max(16);
    let del_wu = u32::try_from(del_w).unwrap_or(16);
    let gap = scale.snap_px(4.0).max(2);
    let item_w = inner_w.saturating_sub(del_w).saturating_sub(gap).max(1);
    let item_wu = u32::try_from(item_w).unwrap_or(1);
    let theme = Theme::from_palette(*palette);
    let hover_c = theme.state_colors(ComponentState::Hover);

    if state.items.is_empty() {
        let _ = draw_text_in_band(
            pixmap,
            text,
            inner_x,
            y,
            row_hu,
            "Sin notas · escribe abajo",
            palette.muted,
        );
        y = y.saturating_add(row_h.saturating_mul(i32::try_from(MAX_VISIBLE_NOTES).unwrap_or(5)));
    } else {
        for idx in 0..MAX_VISIBLE_NOTES {
            if let Some(item) = state.items.get(idx) {
                let row_hovered = state.hovered == Some(NotesHitTarget::ToggleItem(idx));
                if row_hovered {
                    fill_rect(pixmap, inner_x, y, item_wu, row_hu, hover_c.bg);
                }
                let check = if item.done { "[x]" } else { "[ ]" };
                let label = format!("#{idx} {check} {}", truncate_chars(&item.text, 22));
                let fg = if item.done { palette.muted } else { palette.fg };
                let _ = draw_text_in_band(pixmap, text, inner_x + 2, y, row_hu, &label, fg);
                layout.regions.push(WidgetHitRegion {
                    x: inner_x,
                    y,
                    w: item_wu,
                    h: row_hu,
                    target: NotesHitTarget::ToggleItem(idx),
                });

                let dx = inner_x.saturating_add(item_w).saturating_add(gap);
                let del_hovered = state.hovered == Some(NotesHitTarget::RemoveItem(idx));
                fill_rect(
                    pixmap,
                    dx,
                    y,
                    del_wu,
                    row_hu,
                    if del_hovered {
                        hover_c.bg
                    } else {
                        palette.chip_bg
                    },
                );
                let _ = draw_text_in_band(
                    pixmap,
                    text,
                    dx + scale.snap_px(6.0),
                    y,
                    row_hu,
                    "x",
                    if del_hovered {
                        palette.accent1
                    } else {
                        palette.muted
                    },
                );
                layout.regions.push(WidgetHitRegion {
                    x: dx,
                    y,
                    w: del_wu,
                    h: row_hu,
                    target: NotesHitTarget::RemoveItem(idx),
                });
            }
            y = y.saturating_add(row_h);
        }
    }

    y = y.saturating_add(scale.snap_px(4.0));

    // Footer: quick input box + [LIMPIAR] button.
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let btn_hu = u32::try_from(btn_h).unwrap_or(1);
    let clear_w = scale.snap_px(72.0).max(52);
    let input_w = inner_w.saturating_sub(clear_w).saturating_sub(gap).max(1);
    let input_wu = u32::try_from(input_w).unwrap_or(1);

    let input_border = if state.focused {
        palette.accent1
    } else {
        palette.border
    };
    fill_rect(pixmap, inner_x, y, input_wu, btn_hu, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        input_wu,
        btn_hu,
        border_px,
        input_border,
    );
    let prompt = if state.draft.is_empty() {
        if state.focused {
            "> _".to_owned()
        } else {
            "+ nueva nota...".to_owned()
        }
    } else {
        format!("> {}_", truncate_chars(&state.draft, 18))
    };
    let prompt_fg = if state.draft.is_empty() && !state.focused {
        palette.muted
    } else {
        palette.fg
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x.saturating_add(scale.snap_px(5.0)),
        y,
        btn_hu,
        &prompt,
        prompt_fg,
    );
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y,
        w: input_wu,
        h: btn_hu,
        target: NotesHitTarget::InputArea,
    });

    let cx = inner_x.saturating_add(input_w).saturating_add(gap);
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        cx,
        y,
        clear_w,
        btn_h,
        "LIMPIAR",
        state.hovered == Some(NotesHitTarget::ClearDone),
        state.done_count() > 0,
    );
    layout.regions.push(WidgetHitRegion {
        x: cx,
        y,
        w: u32::try_from(clear_w).unwrap_or(1),
        h: btn_hu,
        target: NotesHitTarget::ClearDone,
    });

    layout
}

// ============================================================================
// 3. Command / Snippet Widget
// ============================================================================

/// Execution state of `evoker:widget-command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandRunStatus {
    Idle,
    Running,
    Ok(i32),
    Error(String),
}

/// Clickable button inside `evoker:widget-command`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandHitTarget {
    Run,
}

/// State of `evoker:widget-command`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandWidgetState {
    pub argv: Vec<String>,
    pub timeout_secs: u64,
    pub status: CommandRunStatus,
    pub output_lines: Vec<String>,
    pub last_duration_ms: Option<u64>,
    pub last_exit_code: Option<i32>,
    pub hovered: Option<CommandHitTarget>,
}

impl CommandWidgetState {
    #[must_use]
    pub fn from_config(cfg: &WidgetsConfig) -> Self {
        Self {
            argv: cfg.command_argv.clone(),
            timeout_secs: cfg.command_timeout_secs,
            status: CommandRunStatus::Idle,
            output_lines: Vec::new(),
            last_duration_ms: None,
            last_exit_code: None,
            hovered: None,
        }
    }

    pub fn reconfigure(&mut self, cfg: &WidgetsConfig) {
        self.argv.clone_from(&cfg.command_argv);
        self.timeout_secs = cfg.command_timeout_secs;
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        matches!(self.status, CommandRunStatus::Running)
    }

    pub fn mark_running(&mut self) {
        self.status = CommandRunStatus::Running;
    }

    pub fn apply_result(
        &mut self,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_ms: u64,
        output_lines: Vec<String>,
        error: Option<String>,
    ) {
        self.last_duration_ms = Some(duration_ms);
        self.last_exit_code = exit_code;
        self.output_lines = output_lines;
        if let Some(err) = error {
            self.status = CommandRunStatus::Error(err);
        } else if timed_out {
            self.status = CommandRunStatus::Error("TIMEOUT".to_owned());
        } else if exit_code == Some(0) {
            self.status = CommandRunStatus::Ok(0);
        } else {
            let code = exit_code.unwrap_or(-1);
            self.status = CommandRunStatus::Error(format!("EXIT {code}"));
        }
    }

    pub fn set_hovered(&mut self, target: Option<CommandHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Spawns an ephemeral worker thread to run `argv` directly (no shell) with bounded timeout.
pub fn spawn_command_run(argv: Vec<String>, timeout: Duration, tx: Sender<WidgetBgEvent>) {
    let _ = thread::Builder::new()
        .name("evoker-wcmd".to_owned())
        .spawn(move || {
            let start = Instant::now();
            let Some((program, args)) = argv.split_first() else {
                let _ = tx.send(WidgetBgEvent::CommandDone {
                    exit_code: None,
                    timed_out: false,
                    duration_ms: 0,
                    output_lines: Vec::new(),
                    error: Some("empty argv".to_owned()),
                });
                return;
            };

            let mut child = match Command::new(program)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(child) => child,
                Err(err) => {
                    let _ = tx.send(WidgetBgEvent::CommandDone {
                        exit_code: None,
                        timed_out: false,
                        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(0),
                        output_lines: Vec::new(),
                        error: Some(truncate_chars(&err.to_string(), 32)),
                    });
                    return;
                }
            };

            let mut timed_out = false;
            let exit_code = loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => {
                        if start.elapsed() >= timeout {
                            timed_out = true;
                            let _ = child.kill();
                            let _ = child.wait();
                            break None;
                        }
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => break None,
                }
            };

            let mut combined = String::new();
            if let Some(mut stdout) = child.stdout.take() {
                let mut buf = Vec::new();
                let _ = stdout
                    .by_ref()
                    .take(MAX_COMMAND_OUTPUT_BYTES as u64)
                    .read_to_end(&mut buf);
                combined.push_str(&String::from_utf8_lossy(&buf));
            }
            if combined.trim().is_empty()
                && let Some(mut stderr) = child.stderr.take()
            {
                let mut buf = Vec::new();
                let _ = stderr
                    .by_ref()
                    .take(MAX_COMMAND_OUTPUT_BYTES as u64)
                    .read_to_end(&mut buf);
                combined.push_str(&String::from_utf8_lossy(&buf));
            }

            let output_lines = combined
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .take(MAX_COMMAND_LINES)
                .map(|line| truncate_chars(line, 34))
                .collect();

            let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(0);
            let _ = tx.send(WidgetBgEvent::CommandDone {
                exit_code,
                timed_out,
                duration_ms,
                output_lines,
                error: None,
            });
        });
}

/// Renders `evoker:widget-command` onto an opaque pixmap.
pub fn draw_command_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    state: &CommandWidgetState,
) -> WidgetLayout<CommandHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = match &state.status {
        CommandRunStatus::Idle => "LISTO".to_owned(),
        CommandRunStatus::Running => "EJECUTANDO...".to_owned(),
        CommandRunStatus::Ok(code) => format!("OK ({code})"),
        CommandRunStatus::Error(msg) => format!("ERR · {}", truncate_chars(msg, 12)),
    };
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        "[ COMANDO ]",
        Some(&badge),
        state.is_running(),
    );

    let row_h = scale.snap_px(18.0).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);

    let cmd_preview = format!("$ {}", truncate_chars(&state.argv.join(" "), 31));
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        row_hu,
        &cmd_preview,
        palette.accent1,
    );
    y = y.saturating_add(row_h).saturating_add(scale.snap_px(2.0));

    // Up to 3 lines of output.
    for i in 0..MAX_COMMAND_LINES {
        if let Some(line) = state.output_lines.get(i) {
            let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, line, palette.fg);
        } else if i == 0 && state.output_lines.is_empty() {
            let placeholder = if state.is_running() {
                "Ejecutando comando..."
            } else {
                "(sin salida aun)"
            };
            let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, placeholder, palette.muted);
        }
        y = y.saturating_add(row_h);
    }

    y = y.saturating_add(scale.snap_px(4.0));
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let dur_w = scale.snap_px(110.0).max(60);
    let dur_label = match (state.last_exit_code, state.last_duration_ms) {
        (Some(code), Some(ms)) => format!("RC:{code}  {ms}ms"),
        (None, Some(ms)) => format!("{ms}ms"),
        _ => format!("MAX {}s", state.timeout_secs),
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        u32::try_from(btn_h).unwrap_or(1),
        &dur_label,
        palette.muted,
    );

    let run_w = inner_w
        .saturating_sub(dur_w)
        .saturating_sub(scale.snap_px(4.0))
        .max(64);
    let rx = inner_x.saturating_add(inner_w).saturating_sub(run_w);
    let label = if state.is_running() {
        "EJECUTANDO..."
    } else {
        "EJECUTAR"
    };
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        rx,
        y,
        run_w,
        btn_h,
        label,
        state.hovered == Some(CommandHitTarget::Run),
        state.is_running(),
    );
    layout.regions.push(WidgetHitRegion {
        x: rx,
        y,
        w: u32::try_from(run_w).unwrap_or(1),
        h: u32::try_from(btn_h).unwrap_or(1),
        target: CommandHitTarget::Run,
    });

    layout
}

// ============================================================================
// 4. Ping / Latency Widget
// ============================================================================

/// Single ICMP latency probe result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingSample {
    Ok(u32),
    Offline,
}

/// Clickable button inside `evoker:widget-ping`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingHitTarget {
    ProbeNow,
}

/// State of `evoker:widget-ping`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingWidgetState {
    pub host: String,
    pub interval_ms: u64,
    pub samples: VecDeque<PingSample>,
    pub in_flight: bool,
    pub hovered: Option<PingHitTarget>,
}

impl PingWidgetState {
    #[must_use]
    pub fn from_config(cfg: &WidgetsConfig) -> Self {
        Self {
            host: cfg.ping_host.clone(),
            interval_ms: cfg.ping_interval_ms,
            samples: VecDeque::with_capacity(MAX_PING_SAMPLES),
            in_flight: false,
            hovered: None,
        }
    }

    pub fn reconfigure(&mut self, cfg: &WidgetsConfig) {
        if self.host != cfg.ping_host {
            self.host.clone_from(&cfg.ping_host);
            self.samples.clear();
        }
        self.interval_ms = cfg.ping_interval_ms;
    }

    pub fn push_sample(&mut self, sample: PingSample) {
        if self.samples.len() >= MAX_PING_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.in_flight = false;
    }

    #[must_use]
    pub fn last_sample(&self) -> Option<PingSample> {
        self.samples.back().copied()
    }

    #[must_use]
    pub fn last_ms(&self) -> Option<u32> {
        match self.last_sample() {
            Some(PingSample::Ok(ms)) => Some(ms),
            _ => None,
        }
    }

    #[must_use]
    pub fn average_ms(&self) -> Option<u32> {
        let mut sum: u64 = 0;
        let mut count: u64 = 0;
        for sample in &self.samples {
            if let PingSample::Ok(ms) = sample {
                sum = sum.saturating_add(u64::from(*ms));
                count += 1;
            }
        }
        sum.saturating_add(count / 2)
            .checked_div(count)
            .and_then(|avg| u32::try_from(avg).ok())
    }

    pub fn set_hovered(&mut self, target: Option<PingHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Parses `ping -n -c 1 -W 1` stdout into a [`PingSample`].
#[must_use]
pub fn parse_ping_output(stdout: &str, success: bool) -> PingSample {
    if !success {
        return PingSample::Offline;
    }
    for token in stdout.split_whitespace() {
        let value_part = token
            .strip_prefix("time=")
            .or_else(|| token.strip_prefix("tiempo="));
        let Some(raw) = value_part else {
            continue;
        };
        let cleaned = raw.trim_end_matches("ms");
        if let Ok(ms_f) = cleaned.parse::<f64>()
            && ms_f.is_finite()
            && ms_f >= 0.0
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rounded = ms_f.round() as u32;
            return PingSample::Ok(rounded);
        }
    }
    PingSample::Offline
}

/// Runs one background ICMP probe (`ping -n -c 1 -W 1 -- <host>`, no shell) without blocking Wayland.
pub fn spawn_ping_probe(host: String, tx: Sender<WidgetBgEvent>) {
    let _ = thread::Builder::new()
        .name("evoker-wping".to_owned())
        .spawn(move || {
            let output = Command::new("ping")
                .env("LC_ALL", "C")
                .args(["-n", "-c", "1", "-W", "1", "--", &host])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            let sample = match output {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    parse_ping_output(&stdout, out.status.success())
                }
                Err(_) => PingSample::Offline,
            };
            let _ = tx.send(WidgetBgEvent::PingDone { sample });
        });
}

/// Renders `evoker:widget-ping` onto an opaque pixmap.
pub fn draw_ping_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    state: &PingWidgetState,
) -> WidgetLayout<PingHitTarget> {
    let mut layout = WidgetLayout::default();
    let host_badge = truncate_chars(&state.host, 18);
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        "[ PING ]",
        Some(&host_badge),
        state.in_flight,
    );

    let row_h = scale.snap_px(ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);

    let (curr_label, curr_color) = match state.last_sample() {
        Some(PingSample::Ok(ms)) => (format!("{ms} ms"), palette.accent2),
        Some(PingSample::Offline) => ("OFFLINE".to_owned(), palette.muted),
        None => ("-- ms".to_owned(), palette.muted),
    };
    let avg_label = match state.average_ms() {
        Some(avg) => format!("AVG {avg} ms"),
        None => "AVG --".to_owned(),
    };
    let headline = format!("{curr_label}   {avg_label}");
    let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &headline, curr_color);
    y = y.saturating_add(row_h).saturating_add(scale.snap_px(4.0));

    // Mini TUI bar history (up to 16 samples).
    let chart_h = scale.snap_px(42.0).max(16);
    let chart_hu = u32::try_from(chart_h).unwrap_or(16);
    let inner_wu = u32::try_from(inner_w).unwrap_or(1);
    fill_rect(pixmap, inner_x, y, inner_wu, chart_hu, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        inner_wu,
        chart_hu,
        border_px,
        palette.border,
    );

    let pad_in = i32::try_from(border_px).unwrap_or(1).saturating_add(3);
    let usable_w = inner_w.saturating_sub(pad_in.saturating_mul(2)).max(1);
    let usable_h = chart_h.saturating_sub(pad_in.saturating_mul(2)).max(1);
    let slots = i32::try_from(MAX_PING_SAMPLES).unwrap_or(16);
    let bar_gap = scale.snap_px(2.0).max(1);
    let bar_w = ((usable_w.saturating_sub(bar_gap.saturating_mul(slots - 1))) / slots).max(2);
    let bar_wu = u32::try_from(bar_w).unwrap_or(2);

    let max_ms = state
        .samples
        .iter()
        .filter_map(|s| match s {
            PingSample::Ok(ms) => Some(*ms),
            PingSample::Offline => None,
        })
        .max()
        .unwrap_or(50)
        .max(20);

    let start_slot = MAX_PING_SAMPLES.saturating_sub(state.samples.len());
    for (i, sample) in state.samples.iter().enumerate() {
        let slot = i32::try_from(start_slot + i).unwrap_or(0);
        let bx = inner_x
            .saturating_add(pad_in)
            .saturating_add(slot.saturating_mul(bar_w.saturating_add(bar_gap)));
        match sample {
            PingSample::Ok(ms) => {
                let bh = ((u64::from(*ms) * u64::try_from(usable_h).unwrap_or(1))
                    / u64::from(max_ms))
                .max(3);
                let bh_i32 = i32::try_from(bh).unwrap_or(3).min(usable_h);
                let by = y
                    .saturating_add(pad_in)
                    .saturating_add(usable_h.saturating_sub(bh_i32));
                fill_rect(
                    pixmap,
                    bx,
                    by,
                    bar_wu,
                    u32::try_from(bh_i32).unwrap_or(3),
                    palette.accent1,
                );
            }
            PingSample::Offline => {
                let by = y
                    .saturating_add(pad_in)
                    .saturating_add(usable_h.saturating_sub(3));
                fill_rect(pixmap, bx, by, bar_wu, 3, palette.muted);
            }
        }
    }
    y = y.saturating_add(chart_h).saturating_add(scale.snap_px(6.0));

    // Footer: interval + [SONDEAR] button.
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let interval_label = format!("{}s", state.interval_ms / 1000);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        u32::try_from(btn_h).unwrap_or(1),
        &format!("INT {interval_label}"),
        palette.muted,
    );
    let probe_w = scale.snap_px(96.0).max(72);
    let px = inner_x.saturating_add(inner_w).saturating_sub(probe_w);
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        px,
        y,
        probe_w,
        btn_h,
        if state.in_flight { "..." } else { "SONDEAR" },
        state.hovered == Some(PingHitTarget::ProbeNow),
        state.in_flight,
    );
    layout.regions.push(WidgetHitRegion {
        x: px,
        y,
        w: u32::try_from(probe_w).unwrap_or(1),
        h: u32::try_from(btn_h).unwrap_or(1),
        target: PingHitTarget::ProbeNow,
    });

    layout
}

// ============================================================================
// 5. Now Playing Widget (`evoker:widget-now-playing`, reuses MPRIS state)
// ============================================================================

/// Clickable targets inside `evoker:widget-now-playing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowPlayingHitTarget {
    Header,
    Prev,
    PlayPause,
    Next,
}

/// Lightweight view model fed from `MprisState::active_player()` into `draw_now_playing_widget`.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlayingView {
    pub title: String,
    pub artist: String,
    pub status: PlaybackStatus,
    pub progress: f32,
    pub can_prev: bool,
    pub can_next: bool,
    pub has_player: bool,
    pub hovered: Option<NowPlayingHitTarget>,
}

impl Default for NowPlayingView {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            status: PlaybackStatus::Stopped,
            progress: 0.0,
            can_prev: false,
            can_next: false,
            has_player: false,
            hovered: None,
        }
    }
}

/// Renders `evoker:widget-now-playing` onto an opaque pixmap.
pub fn draw_now_playing_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    view: &NowPlayingView,
) -> WidgetLayout<NowPlayingHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = if !view.has_player {
        "SIN MEDIA"
    } else {
        match view.status {
            PlaybackStatus::Playing => "PLAY",
            PlaybackStatus::Paused => "PAUSA",
            PlaybackStatus::Stopped => "STOP",
        }
    };
    let is_playing = view.has_player && view.status == PlaybackStatus::Playing;
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        "[ NOW PLAYING ]",
        Some(badge),
        is_playing,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: NowPlayingHitTarget::Header,
    });

    // Title row.
    let title_h = scale.snap_px(18.0).max(1);
    let title_hu = u32::try_from(title_h).unwrap_or(1);
    let (title_text, title_fg) = if !view.has_player || view.title.trim().is_empty() {
        ("Sin reproducción".to_owned(), palette.muted)
    } else {
        (truncate_chars(view.title.trim(), 30), palette.fg)
    };
    let _ = draw_text_in_band(pixmap, text, inner_x, y, title_hu, &title_text, title_fg);
    y = y.saturating_add(title_h).saturating_add(scale.snap_px(2.0));

    // Artist row.
    let artist_h = scale.snap_px(16.0).max(1);
    let artist_hu = u32::try_from(artist_h).unwrap_or(1);
    let artist_text = if !view.has_player {
        "MPRIS inactivo".to_owned()
    } else if view.artist.trim().is_empty() {
        "—".to_owned()
    } else {
        truncate_chars(view.artist.trim(), 32)
    };
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        artist_hu,
        &artist_text,
        palette.muted,
    );
    y = y
        .saturating_add(artist_h)
        .saturating_add(scale.snap_px(6.0));

    // TUI progress bar (100% opaque, sharp corners).
    let bar_h = scale.snap_px(10.0).max(4);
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
    let clamped_progress = if view.progress.is_finite() {
        view.progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track_inner_w = inner_wu.saturating_sub(border_px.saturating_mul(2));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fill_wu = ((f64::from(track_inner_w) * f64::from(clamped_progress)).round() as u32)
        .min(track_inner_w);
    if fill_wu > 0 {
        fill_rect(
            pixmap,
            inner_x.saturating_add(border_i32),
            y.saturating_add(border_i32),
            fill_wu,
            bar_hu.saturating_sub(border_px.saturating_mul(2)).max(1),
            palette.accent1,
        );
    }
    y = y.saturating_add(bar_h).saturating_add(scale.snap_px(8.0));

    // Three clickable transport buttons: [PREV] [PLAY/PAUSE] [NEXT].
    let gap = scale.snap_px(4.0).max(2);
    let btn_w = (inner_w.saturating_sub(gap.saturating_mul(2)) / 3).max(1);
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let buttons = [
        (NowPlayingHitTarget::Prev, "PREV", false, view.can_prev),
        (
            NowPlayingHitTarget::PlayPause,
            if is_playing { "PAUSE" } else { "PLAY" },
            is_playing,
            view.has_player,
        ),
        (NowPlayingHitTarget::Next, "NEXT", false, view.can_next),
    ];
    for (idx, (target, label, active, enabled)) in buttons.into_iter().enumerate() {
        let idx_i32 = i32::try_from(idx).unwrap_or(0);
        let bx = inner_x.saturating_add(idx_i32.saturating_mul(btn_w.saturating_add(gap)));
        let hovered = enabled && view.hovered == Some(target);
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
// Free Positioning & Atomic Layout Persistence (`widgets-layout.json`)
// ============================================================================

/// Persisted top-left logical position of a desktop widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetPosition {
    pub x: i32,
    pub y: i32,
}

/// Persisted map of desktop widget positions (`<state_dir>/widgets-layout.json`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WidgetsLayoutStore {
    pub positions: BTreeMap<WidgetKind, WidgetPosition>,
}

impl WidgetsLayoutStore {
    /// Loads saved widget positions from `path`, falling back to empty defaults on missing or invalid JSON.
    #[must_use]
    pub fn load_from_file(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// Atomically persists widget positions to `path` (`write temp` + `rename`).
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let payload =
            serde_json::to_string_pretty(self).map_err(|err| io::Error::other(err.to_string()))?;
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("widgets-layout.json");
        let tmp_path =
            path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
        if let Err(err) = fs::write(&tmp_path, payload.as_bytes()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    #[must_use]
    pub fn get(&self, kind: WidgetKind) -> Option<WidgetPosition> {
        self.positions.get(&kind).copied()
    }

    pub fn set(&mut self, kind: WidgetKind, pos: WidgetPosition) {
        self.positions.insert(kind, pos);
    }
}

/// Clamps a widget's logical `(x, y)` inside the output bounds while respecting top/bottom bar insets.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn clamp_widget_pos(
    x: i32,
    y: i32,
    widget_w: u32,
    widget_h: u32,
    out_w: u32,
    out_h: u32,
    top_inset: i32,
    bottom_inset: i32,
) -> WidgetPosition {
    let min_x = 0;
    let max_x = i32::try_from(out_w)
        .unwrap_or(i32::MAX)
        .saturating_sub(i32::try_from(widget_w).unwrap_or(0))
        .max(min_x);
    let min_y = top_inset.max(0);
    let max_y = i32::try_from(out_h)
        .unwrap_or(i32::MAX)
        .saturating_sub(bottom_inset.max(0))
        .saturating_sub(i32::try_from(widget_h).unwrap_or(0))
        .max(min_y);
    WidgetPosition {
        x: x.clamp(min_x, max_x),
        y: y.clamp(min_y, max_y),
    }
}

/// Returns `true` when surface-local logical `y` falls within a widget's draggable header band.
#[must_use]
pub fn is_widget_header_y(local_y: f64) -> bool {
    local_y >= 0.0 && local_y <= f64::from(HEADER_H) + 2.0
}
// ============================================================================

/// Paints the shared 100% opaque TUI widget frame + `[ HEADER ]` band using [`Painter`].
/// Returns `(inner_x, inner_w, body_start_y, border_px)`.
fn paint_widget_chrome(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    title: &str,
    right_badge: Option<&str>,
    accent_border: bool,
) -> (i32, i32, i32, u32) {
    {
        let mut painter = Painter::new(pixmap, text, palette, scale);
        painter.paint_frame();
    }
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let border_i32 = i32::try_from(border_px).unwrap_or(1);

    if accent_border {
        stroke_rect_border(pixmap, 0, 0, w, h, border_px, palette.accent1);
    }

    let pad = scale.snap_px(PAD).max(2);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);

    let header_h = scale.snap_px(HEADER_H).max(1);
    let header_hu = u32::try_from(header_h).unwrap_or(1);
    fill_rect(
        pixmap,
        border_i32,
        border_i32,
        w.saturating_sub(border_px.saturating_mul(2)),
        header_hu,
        palette.surface,
    );
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        border_i32,
        header_hu,
        title,
        palette.accent1,
    );
    if let Some(badge) = right_badge {
        let shaped = text.shape_line(badge);
        let bw = i32::try_from(shaped.width_px).unwrap_or(0);
        let bx = inner_x
            .saturating_add(inner_w)
            .saturating_sub(bw)
            .max(inner_x);
        let _ = draw_text_in_band(
            pixmap,
            text,
            bx,
            border_i32,
            header_hu,
            badge,
            palette.muted,
        );
    }

    let sep_y = border_i32.saturating_add(header_h);
    fill_rect(pixmap, 0, sep_y, w, border_px, palette.border);
    let body_y = sep_y
        .saturating_add(border_i32)
        .saturating_add(scale.snap_px(6.0));
    (inner_x, inner_w, body_y, border_px)
}

#[allow(clippy::too_many_arguments)]
fn draw_button(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    border_px: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
    active: bool,
) {
    let theme = Theme::from_palette(*palette);
    let state = if active {
        ComponentState::Focus
    } else if hovered {
        ComponentState::Hover
    } else {
        ComponentState::Normal
    };
    let colors = theme.state_colors(state);
    let wu = u32::try_from(w).unwrap_or(1);
    let hu = u32::try_from(h).unwrap_or(1);
    let bg: Rgb = if hovered || active {
        colors.bg
    } else {
        palette.chip_bg
    };
    fill_rect(pixmap, x, y, wu, hu, bg);
    stroke_rect_border(pixmap, x, y, wu, hu, border_px, colors.border);
    let shaped = text.shape_line(label);
    let tw = i32::try_from(shaped.width_px).unwrap_or(0);
    let tx = x.saturating_add((w - tw) / 2).max(x + 2);
    let _ = draw_text_in_band(pixmap, text, tx, y, hu, label, colors.fg);
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use evoker_core::{
        config::{WidgetKind, WidgetsConfig},
        palette::Palette,
    };
    use tiny_skia::Pixmap;

    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::sources::mpris::PlaybackStatus;
    use crate::wayland::output::ScaleFactor;

    use super::{
        COMMAND_HEIGHT, CommandHitTarget, CommandWidgetState, NOTES_HEIGHT, NOW_PLAYING_HEIGHT,
        NotesHitTarget, NotesWidgetState, NowPlayingHitTarget, NowPlayingView, PING_HEIGHT,
        POMODORO_HEIGHT, PingHitTarget, PingSample, PingWidgetState, PomodoroHitTarget,
        PomodoroPhase, PomodoroWidgetState, WIDGET_WIDTH, WidgetPosition, WidgetsLayoutStore,
        clamp_widget_pos, draw_command_widget, draw_notes_widget, draw_now_playing_widget,
        draw_ping_widget, draw_pomodoro_widget, is_widget_header_y, parse_ping_output,
    };

    #[test]
    fn pomodoro_state_machine_tick_pause_and_transition() {
        let mut p = PomodoroWidgetState::new(1, 1);
        assert_eq!(p.phase, PomodoroPhase::Focus);
        assert_eq!(p.remaining_secs, 60);
        assert!(!p.running);

        // Tick while paused is a no-op.
        assert!(!p.tick_one_sec());
        assert_eq!(p.remaining_secs, 60);

        p.start();
        assert!(p.running);
        for _ in 0..59 {
            assert!(!p.tick_one_sec());
        }
        assert_eq!(p.remaining_secs, 1);

        // Final second transitions Focus -> Break and increments cycles.
        assert!(p.tick_one_sec());
        assert_eq!(p.phase, PomodoroPhase::Break);
        assert_eq!(p.cycles, 1);
        assert_eq!(p.remaining_secs, 60);
        assert!(p.phase_notice.is_some());

        p.pause();
        assert!(!p.running);
        p.skip();
        assert_eq!(p.phase, PomodoroPhase::Focus);
        assert_eq!(p.remaining_secs, 60);
        p.reset();
        assert_eq!(p.remaining_secs, 60);
    }

    #[test]
    fn notes_atomic_persistence_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = std::env::temp_dir().join(format!("evoker-notes-test-{nanos}"));
        let file = dir.join("widgets-notes.json");

        // Missing file loads empty without error.
        let mut notes = NotesWidgetState::load_from_file(&file)?;
        assert!(notes.items.is_empty());

        assert!(notes.add("revisar clippy"));
        assert!(notes.add("subir etapa 4a"));
        assert!(notes.toggle(0));
        notes.save_to_file(&file)?;

        let mut reloaded = NotesWidgetState::load_from_file(&file)?;
        assert_eq!(reloaded.items.len(), 2);
        assert!(reloaded.items[0].done);
        assert_eq!(reloaded.items[1].text, "subir etapa 4a");
        assert_eq!(reloaded.clear_done(), 1);
        assert_eq!(reloaded.items.len(), 1);
        reloaded.save_to_file(&file)?;

        let final_state = NotesWidgetState::load_from_file(&file)?;
        assert_eq!(final_state.items.len(), 1);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn parse_ping_output_handles_ok_and_offline() {
        let sample_ok = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=18.4 ms\n";
        assert_eq!(parse_ping_output(sample_ok, true), PingSample::Ok(18));

        let sample_round_up = "64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=18.6 ms";
        assert_eq!(parse_ping_output(sample_round_up, true), PingSample::Ok(19));

        assert_eq!(parse_ping_output(sample_ok, false), PingSample::Offline);
        assert_eq!(
            parse_ping_output("100% packet loss", true),
            PingSample::Offline
        );
    }

    #[test]
    fn widgets_render_opaque_and_hit_test_without_panic() {
        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default_fixed();
        let scale = ScaleFactor::default();

        // 1. Pomodoro
        let mut pix = Pixmap::new(WIDGET_WIDTH, POMODORO_HEIGHT).expect("pixmap");
        let pomo = PomodoroWidgetState::new(25, 5);
        let pomo_layout = draw_pomodoro_widget(&mut pix, &mut text, &palette, scale, &pomo);
        assert_opaque(&pix);
        assert_eq!(pomo_layout.regions.len(), 3);
        let first = pomo_layout.regions[0];
        assert_eq!(
            pomo_layout.hit_test(first.x + 2, first.y + 2),
            Some(PomodoroHitTarget::Toggle)
        );

        // 2. Notes
        let mut pix = Pixmap::new(WIDGET_WIDTH, NOTES_HEIGHT).expect("pixmap");
        let mut notes = NotesWidgetState::default();
        notes.add("probar widgets");
        notes.toggle(0);
        let notes_layout = draw_notes_widget(&mut pix, &mut text, &palette, scale, &notes);
        assert_opaque(&pix);
        assert!(
            notes_layout
                .regions
                .iter()
                .any(|r| r.target == NotesHitTarget::ToggleItem(0))
        );
        assert!(
            notes_layout
                .regions
                .iter()
                .any(|r| r.target == NotesHitTarget::ClearDone)
        );

        // 3. Command
        let mut pix = Pixmap::new(WIDGET_WIDTH, COMMAND_HEIGHT).expect("pixmap");
        let mut cmd = CommandWidgetState::from_config(&WidgetsConfig::default());
        cmd.apply_result(Some(0), false, 12, vec!["Linux 6.12.0".to_owned()], None);
        let cmd_layout = draw_command_widget(&mut pix, &mut text, &palette, scale, &cmd);
        assert_opaque(&pix);
        let run_btn = cmd_layout.regions[0];
        assert_eq!(
            cmd_layout.hit_test(run_btn.x + 2, run_btn.y + 2),
            Some(CommandHitTarget::Run)
        );

        // 4. Ping
        let mut pix = Pixmap::new(WIDGET_WIDTH, PING_HEIGHT).expect("pixmap");
        let mut ping = PingWidgetState::from_config(&WidgetsConfig::default());
        ping.push_sample(PingSample::Ok(18));
        ping.push_sample(PingSample::Offline);
        ping.push_sample(PingSample::Ok(22));
        let ping_layout = draw_ping_widget(&mut pix, &mut text, &palette, scale, &ping);
        assert_opaque(&pix);
        let probe_btn = ping_layout.regions[0];
        assert_eq!(
            ping_layout.hit_test(probe_btn.x + 2, probe_btn.y + 2),
            Some(PingHitTarget::ProbeNow)
        );

        // 5. Now Playing (active track + empty state)
        let mut pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
        let active_view = NowPlayingView {
            title: "Bohemian Rhapsody (Remastered 2011)".to_owned(),
            artist: "Queen".to_owned(),
            status: PlaybackStatus::Playing,
            progress: 0.42,
            can_prev: true,
            can_next: true,
            has_player: true,
            hovered: Some(NowPlayingHitTarget::PlayPause),
        };
        let np_layout = draw_now_playing_widget(&mut pix, &mut text, &palette, scale, &active_view);
        assert_opaque(&pix);
        for target in [
            NowPlayingHitTarget::Header,
            NowPlayingHitTarget::Prev,
            NowPlayingHitTarget::PlayPause,
            NowPlayingHitTarget::Next,
        ] {
            let region = np_layout
                .regions
                .iter()
                .find(|r| r.target == target)
                .expect("now playing hit region");
            assert_eq!(np_layout.hit_test(region.x + 2, region.y + 2), Some(target));
        }

        let mut empty_pix = Pixmap::new(WIDGET_WIDTH, NOW_PLAYING_HEIGHT).expect("pixmap");
        let empty_layout = draw_now_playing_widget(
            &mut empty_pix,
            &mut text,
            &palette,
            scale,
            &NowPlayingView::default(),
        );
        assert_opaque(&empty_pix);
        assert!(
            empty_layout
                .regions
                .iter()
                .any(|r| r.target == NowPlayingHitTarget::Header)
        );
    }

    #[test]
    fn clamp_widget_pos_respects_output_and_bar_insets() {
        // Inside bounds -> unchanged.
        assert_eq!(
            clamp_widget_pos(100, 80, 276, 132, 1920, 1080, 28, 28),
            WidgetPosition { x: 100, y: 80 }
        );
        // Negative / overlapping top bar -> clamped to (0, top_inset).
        assert_eq!(
            clamp_widget_pos(-40, 5, 276, 132, 1920, 1080, 28, 28),
            WidgetPosition { x: 0, y: 28 }
        );
        // Past right/bottom edges -> clamped inside visible area above bottom bar.
        assert_eq!(
            clamp_widget_pos(5000, 5000, 276, 132, 1920, 1080, 28, 28),
            WidgetPosition {
                x: 1920 - 276,
                y: 1080 - 28 - 132
            }
        );
        assert!(is_widget_header_y(12.0));
        assert!(!is_widget_header_y(60.0));
    }

    #[test]
    fn widgets_layout_store_atomic_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "evoker-widgets-layout-test-{}-{nanos}",
            std::process::id()
        ));
        let file = dir.join("widgets-layout.json");

        // Missing file loads empty without error.
        let mut store = WidgetsLayoutStore::load_from_file(&file);
        assert!(store.positions.is_empty());

        store.set(WidgetKind::Pomodoro, WidgetPosition { x: 24, y: 48 });
        store.set(WidgetKind::NowPlaying, WidgetPosition { x: 320, y: 96 });
        store.save_atomic(&file)?;

        let reloaded = WidgetsLayoutStore::load_from_file(&file);
        assert_eq!(reloaded, store);
        assert_eq!(
            reloaded.get(WidgetKind::NowPlaying),
            Some(WidgetPosition { x: 320, y: 96 })
        );

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
