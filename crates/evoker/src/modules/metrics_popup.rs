//! Ephemeral Detailed Metrics popup (`evoker:metrics`).
//!
//! 100 % opaque TUI (`r = 0`, `1 px` border), anchored bottom-left above `bar-bottom`.
//! Displays per-core CPU usage and frequency, RAM and swap, `hwmon` temperatures, optional
//! integrated/discrete GPU stats, and battery details. Polled only while open.

use crate::render::Pixmap;
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::metrics::DetailedMetricsSnapshot;
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:metrics` in pixels.
pub const METRICS_POPUP_WIDTH: u32 = 360;

/// Logical gap above `bar-bottom`.
pub const METRICS_POPUP_BOTTOM_GAP: i32 = 4;

/// Logical gap from the left screen edge.
pub const METRICS_POPUP_LEFT_MARGIN: i32 = 6;

const MAX_DISPLAY_CORES: usize = 16;
const MAX_DISPLAY_TEMPS: usize = 4;

const HEADER_H: f32 = 24.0;
const ROW_H: f32 = 20.0;
const BAR_ROW_H: f32 = 22.0;
const FOOTER_H: f32 = 22.0;
const PAD: f32 = 8.0;

/// Clickable target inside `evoker:metrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricsHitTarget {
    OpenBtop,
}

/// Physical-pixel clickable region recorded during [`draw_metrics_popup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MetricsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: MetricsHitTarget,
}

impl MetricsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Hit-testing layout emitted by [`draw_metrics_popup`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetricsPopupLayout {
    pub regions: Vec<MetricsHitRegion>,
}

impl MetricsPopupLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<MetricsHitTarget> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Interactive state of `evoker:metrics`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetricsPopupState {
    pub snapshot: DetailedMetricsSnapshot,
    pub hovered: Option<MetricsHitTarget>,
}

impl MetricsPopupState {
    #[must_use]
    pub fn new(snapshot: DetailedMetricsSnapshot) -> Self {
        Self {
            snapshot,
            hovered: None,
        }
    }

    pub fn set_hovered(&mut self, target: Option<MetricsHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Computes logical popup height based on the active sections in `snapshot`.
    #[must_use]
    pub fn logical_height(&self) -> u32 {
        let shown_cores = self.snapshot.cores.len().min(MAX_DISPLAY_CORES);
        let core_rows = shown_cores.div_ceil(2);
        let temp_rows = self.snapshot.temps.len().min(MAX_DISPLAY_TEMPS).div_ceil(2);
        let gpu_rows = usize::from(self.snapshot.gpu.is_some());
        let bat_rows = usize::from(self.snapshot.battery.is_some());

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let h = HEADER_H
            + BAR_ROW_H // CPU total
            + (core_rows as f32) * ROW_H
            + BAR_ROW_H * 2.0 // RAM + Swap
            + (temp_rows as f32) * ROW_H
            + (gpu_rows as f32) * ROW_H
            + (bat_rows as f32) * ROW_H
            + FOOTER_H
            + 18.0;
        h.ceil() as u32
    }
}

/// Formats kilobytes as a compact GiB string (e.g. `"6.7G"`).
#[must_use]
pub fn format_kb_gib(kb: u64) -> String {
    let tenths = (u128::from(kb) * 10 + 524_288) / 1_048_576;
    let whole = tenths / 10;
    let frac = tenths % 10;
    format!("{whole}.{frac}G")
}

/// Renders `evoker:metrics` onto a 100 % opaque pixmap and returns clickable hit regions.
pub fn draw_metrics_popup(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &evoker_core::config::TuiConfig,
    state: &MetricsPopupState,
) -> MetricsPopupLayout {
    let mut layout = MetricsPopupLayout::default();
    let w = pixmap.width();
    let h = pixmap.height();
    let wi = i32::try_from(w).unwrap_or(0);
    let border_px = scale.border_width_px();
    let pad = scale.snap_px(PAD);
    let inner_x = pad;
    let inner_w = wi.saturating_sub(pad.saturating_mul(2)).max(1);

    let theme = Theme::from_palette(*palette);
    let hover_c = theme.state_colors(ComponentState::Hover);

    let header_h = scale.snap_px(HEADER_H).max(1);
    let title_bottom = crate::render::tui_chrome::paint_tui_panel(
        pixmap,
        text,
        crate::render::tui_chrome::TuiRect::new(0, 0, w, h),
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::MetricsTitle),
        None,
        tui,
        border_px,
        crate::render::tui_chrome::TuiTitleColors {
            bg: palette.bg,
            border: palette.border,
            primary_fg: palette.accent1,
            secondary_fg: palette.muted,
        },
    );
    let mut y = title_bottom
        .max(
            i32::try_from(border_px)
                .unwrap_or(1)
                .saturating_add(header_h),
        )
        .saturating_add(i32::try_from(border_px).unwrap_or(1))
        .saturating_add(2);

    let bar_row_h = scale.snap_px(BAR_ROW_H).max(1);
    let bar_row_hu = u32::try_from(bar_row_h).unwrap_or(1);
    let row_h = scale.snap_px(ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);
    let snap = &state.snapshot;

    // CPU Total row with inline bar.
    let cpu_pct = snap.cpu_total.unwrap_or(0);
    let cpu_label = match snap.cpu_total {
        Some(pct) => format!("CPU TOTAL  {pct:3}%"),
        None => "CPU TOTAL   --".to_owned(),
    };
    draw_labeled_bar(
        pixmap,
        text,
        palette,
        border_px,
        inner_x,
        y,
        inner_w,
        bar_row_h,
        &cpu_label,
        cpu_pct,
        snap.cpu_total.is_some(),
    );
    y = y.saturating_add(bar_row_h);

    // Per-core CPU grid (2 columns).
    let col_gap = scale.snap_px(8.0);
    let col_w = (inner_w.saturating_sub(col_gap) / 2).max(1);
    let shown_cores = snap.cores.len().min(MAX_DISPLAY_CORES);
    for pair_idx in (0..shown_cores).step_by(2) {
        for offset in 0..2usize {
            let idx = pair_idx + offset;
            let Some(core) = snap.cores.get(idx) else {
                continue;
            };
            let cx = if offset == 0 {
                inner_x
            } else {
                inner_x.saturating_add(col_w).saturating_add(col_gap)
            };
            let freq_str = core
                .freq_mhz
                .map_or_else(String::new, |mhz| format!(" {mhz}MHz"));
            let line = format!("C{:02} {:3}%{freq_str}", core.index, core.percent);
            let _ = draw_text_in_band(pixmap, text, cx, y, row_hu, &line, palette.muted);
        }
        y = y.saturating_add(row_h);
    }

    // RAM + Swap.
    if let Some(mem) = snap.memory {
        let ram_label = format!(
            "RAM  {:3}%  {}/{}",
            mem.ram_percent,
            format_kb_gib(mem.ram_used_kb),
            format_kb_gib(mem.ram_total_kb)
        );
        draw_labeled_bar(
            pixmap,
            text,
            palette,
            border_px,
            inner_x,
            y,
            inner_w,
            bar_row_h,
            &ram_label,
            mem.ram_percent,
            true,
        );
        y = y.saturating_add(bar_row_h);

        let (swap_label, swap_pct, swap_active) = match mem.swap_percent {
            Some(pct) => (
                format!(
                    "SWAP {:3}%  {}/{}",
                    pct,
                    format_kb_gib(mem.swap_used_kb),
                    format_kb_gib(mem.swap_total_kb)
                ),
                pct,
                true,
            ),
            None => ("SWAP INACTIVO".to_owned(), 0, false),
        };
        draw_labeled_bar(
            pixmap,
            text,
            palette,
            border_px,
            inner_x,
            y,
            inner_w,
            bar_row_h,
            &swap_label,
            swap_pct,
            swap_active,
        );
        y = y.saturating_add(bar_row_h);
    } else {
        let _ = draw_text_in_band(
            pixmap,
            text,
            inner_x,
            y,
            bar_row_hu,
            "RAM / SWAP  NO DISPONIBLE",
            palette.muted,
        );
        y = y.saturating_add(bar_row_h.saturating_mul(2));
    }

    // Temperatures (2 columns).
    let shown_temps = snap.temps.len().min(MAX_DISPLAY_TEMPS);
    for pair_idx in (0..shown_temps).step_by(2) {
        for offset in 0..2usize {
            let Some(sensor) = snap.temps.get(pair_idx + offset) else {
                continue;
            };
            let cx = if offset == 0 {
                inner_x
            } else {
                inner_x.saturating_add(col_w).saturating_add(col_gap)
            };
            let line = format!("{} {}°C", sensor.label, sensor.temp_c);
            let _ = draw_text_in_band(pixmap, text, cx, y, row_hu, &line, palette.fg);
        }
        y = y.saturating_add(row_h);
    }

    // GPU (optional).
    if let Some(gpu) = snap.gpu {
        let line = match (gpu.busy_percent, gpu.freq_mhz) {
            (Some(busy), Some(mhz)) => format!("GPU  {busy}% · {mhz} MHz"),
            (Some(busy), None) => format!("GPU  {busy}%"),
            (None, Some(mhz)) => format!("GPU  {mhz} MHz"),
            (None, None) => "GPU  --".to_owned(),
        };
        let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &line, palette.fg);
        y = y.saturating_add(row_h);
    }

    // Battery (optional).
    if let Some(bat) = snap.battery {
        let state_str = if bat.charging {
            "CARGANDO"
        } else {
            "DESCARGANDO"
        };
        let line = format!("BATERIA  {}% ({state_str})", bat.percent);
        let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &line, palette.fg);
    }

    // Footer + [BTOP] button.
    let footer_h = scale.snap_px(FOOTER_H).max(1);
    let footer_hu = u32::try_from(footer_h).unwrap_or(1);
    let footer_y = i32::try_from(h)
        .unwrap_or(0)
        .saturating_sub(footer_h)
        .saturating_sub(i32::try_from(border_px).unwrap_or(1));
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y,
        w.saturating_sub(border_px.saturating_mul(2)),
        footer_hu,
        palette.surface,
    );

    let btop_w = scale.snap_px(52.0).max(40);
    let btop_x = inner_x.saturating_add(inner_w).saturating_sub(btop_w);
    let btop_hovered = state.hovered == Some(MetricsHitTarget::OpenBtop);
    let (b_bg, b_border, b_fg) = if btop_hovered {
        (hover_c.bg, hover_c.border, hover_c.fg)
    } else {
        (palette.bg, palette.border, palette.fg)
    };
    let b_h = footer_h.saturating_sub(4).max(12);
    let b_hu = u32::try_from(b_h).unwrap_or(12);
    fill_rect(
        pixmap,
        btop_x,
        footer_y + 2,
        u32::try_from(btop_w).unwrap_or(1),
        b_hu,
        b_bg,
    );
    stroke_rect_border(
        pixmap,
        btop_x,
        footer_y + 2,
        u32::try_from(btop_w).unwrap_or(1),
        b_hu,
        border_px,
        b_border,
    );
    let _ = draw_text_in_band(pixmap, text, btop_x + 6, footer_y + 2, b_hu, "BTOP", b_fg);
    layout.regions.push(MetricsHitRegion {
        x: btop_x,
        y: footer_y + 2,
        w: u32::try_from(btop_w).unwrap_or(0),
        h: b_hu,
        target: MetricsHitTarget::OpenBtop,
    });

    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        footer_y,
        footer_hu,
        "b abrir btop · Esc cerrar",
        palette.muted,
    );

    layout
}

#[allow(clippy::too_many_arguments)]
fn draw_labeled_bar(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    border_px: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    percent: u8,
    active: bool,
) {
    let bar_w = (w / 3).max(40);
    let hu = u32::try_from(h.max(1)).unwrap_or(1);
    let _ = draw_text_in_band(
        pixmap,
        text,
        x,
        y,
        hu,
        label,
        if active { palette.fg } else { palette.muted },
    );

    let bx = x.saturating_add(w).saturating_sub(bar_w);
    let bh = (h / 2).max(6);
    let by = y.saturating_add((h.saturating_sub(bh)) / 2);
    let bwu = u32::try_from(bar_w).unwrap_or(1);
    let bhu = u32::try_from(bh).unwrap_or(6);
    fill_rect(pixmap, bx, by, bwu, bhu, palette.surface);
    if active {
        let fill_w = (u64::from(bwu) * u64::from(percent.min(100)) + 50) / 100;
        let fill_wu = u32::try_from(fill_w).unwrap_or(0).min(bwu);
        if fill_wu > 0 {
            fill_rect(pixmap, bx, by, fill_wu, bhu, palette.accent1);
        }
    }
    stroke_rect_border(pixmap, bx, by, bwu, bhu, border_px, palette.border);
}

#[cfg(test)]
mod tests {
    use evoker_core::palette::Palette;

    use super::{
        METRICS_POPUP_WIDTH, MetricsHitTarget, MetricsPopupState, draw_metrics_popup, format_kb_gib,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::sources::battery::BatteryReading;
    use crate::sources::metrics::{
        CoreMetric, DetailedMetricsSnapshot, GpuDetails, MemoryDetails, ThermalSensor,
    };
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn renders_opaque_and_hit_tests_btop_button() {
        let Some(mut text) = engine() else {
            return;
        };
        assert_eq!(format_kb_gib(16_777_216), "16.0G");

        let palette = Palette::default();
        let scale = ScaleFactor::default();
        let state = MetricsPopupState::new(DetailedMetricsSnapshot {
            cpu_total: Some(28),
            cores: vec![
                CoreMetric {
                    index: 0,
                    percent: 32,
                    freq_mhz: Some(3200),
                },
                CoreMetric {
                    index: 1,
                    percent: 24,
                    freq_mhz: Some(2900),
                },
            ],
            memory: Some(MemoryDetails {
                ram_total_kb: 16_777_216,
                ram_used_kb: 8_388_608,
                ram_percent: 50,
                swap_total_kb: 4_194_304,
                swap_used_kb: 524_288,
                swap_percent: Some(13),
            }),
            temps: vec![ThermalSensor {
                label: "Tctl".to_owned(),
                temp_c: 54,
            }],
            gpu: Some(GpuDetails {
                busy_percent: Some(18),
                freq_mhz: Some(900),
            }),
            battery: Some(BatteryReading::new(82, true)),
        });

        let (pw, ph) = scale.physical_size(METRICS_POPUP_WIDTH, state.logical_height());
        let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.bg) else {
            return;
        };
        let layout = draw_metrics_popup(
            &mut pm,
            &mut text,
            &palette,
            scale,
            &evoker_core::config::TuiConfig::default(),
            &state,
        );
        assert_opaque(&pm);

        let btop = layout
            .regions
            .iter()
            .find(|r| r.target == MetricsHitTarget::OpenBtop)
            .copied();
        assert!(btop.is_some());
        if let Some(r) = btop {
            assert_eq!(
                layout.hit_test(r.x + 2, r.y + 2),
                Some(MetricsHitTarget::OpenBtop)
            );
        }
    }
}
