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

use crate::render::Pixmap;
use evoker_core::i18n::{TextKey, tr};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};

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
    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => tr(TextKey::PowerLock),
            Self::Logout => tr(TextKey::PowerLogout),
            Self::Suspend => tr(TextKey::PowerSuspend),
            Self::Reboot => tr(TextKey::PowerReboot),
            Self::PowerOff => tr(TextKey::PowerOff),
        }
    }

    /// `true` for destructive actions that require inline `ENTER`/`ESC` confirmation.
    #[must_use]
    pub const fn requires_confirmation(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::PowerOff)
    }

    /// Static confirmation prompt shown in the inline confirmation panel.
    #[must_use]
    pub fn confirm_prompt(self) -> &'static str {
        match self {
            Self::Logout => tr(TextKey::ConfirmLogout),
            Self::Reboot => tr(TextKey::ConfirmReboot),
            Self::PowerOff => tr(TextKey::ConfirmPowerOff),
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

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
