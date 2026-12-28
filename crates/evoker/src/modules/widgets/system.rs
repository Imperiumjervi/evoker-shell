//! Compact system monitor desktop TUI widget (`evoker:widget-system`, Boceto 5 style).
//!
//! Zero extra threads or timers: reuses the daemon's existing metrics, battery, audio, and
//! power-profile state and opens `evoker:metrics` on click.

use super::*;

/// Clickable targets inside `evoker:widget-system`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemHitTarget {
    Header,
    Body,
}

/// View model fed into [`draw_system_widget`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemWidgetView {
    /// CPU usage percentage (`0..=100`), parsed from live metrics.
    pub cpu_pct: Option<u8>,
    /// RAM display label (e.g. `"3.2G"` or `"42%"`).
    pub ram_label: Option<String>,
    /// RAM usage percentage (`0..=100`) when available.
    pub ram_pct: Option<u8>,
    /// Optional temperature string (e.g. `"46°"`).
    pub temp_label: Option<String>,
    /// Optional battery string (e.g. `"BAT 86%"`).
    pub battery_label: Option<String>,
    /// Current volume string (e.g. `"VOL 72%"` or `"VOL MUTE"`).
    pub volume_label: String,
    /// Optional power-profile badge (`"BAL"`, `"PRF"`, `"PWR"`).
    pub power_profile: Option<String>,
    pub hovered: Option<SystemHitTarget>,
}

impl SystemWidgetView {
    /// Parses the daemon's existing compact status labels into a structured view.
    #[must_use]
    pub fn from_live_labels(
        metrics_raw: Option<&str>,
        ram_pct: Option<u8>,
        battery: Option<&str>,
        volume: &str,
        power_profile: Option<&str>,
        hovered: Option<SystemHitTarget>,
    ) -> Self {
        let mut cpu_pct = None;
        let mut ram_label = None;
        let mut temp_label = None;
        if let Some(raw) = metrics_raw {
            let tokens: Vec<&str> = raw.split_whitespace().collect();
            for pair in tokens.windows(2) {
                match pair[0] {
                    "CPU" => {
                        cpu_pct = pair[1].trim_end_matches('%').parse::<u8>().ok();
                    }
                    "RAM" => {
                        ram_label = Some(pair[1].to_owned());
                    }
                    "TMP" | "TEMP" => {
                        temp_label = Some(pair[1].to_owned());
                    }
                    _ => {}
                }
            }
        }
        Self {
            cpu_pct,
            ram_label,
            ram_pct,
            temp_label,
            battery_label: battery.map(str::to_owned),
            volume_label: volume.to_owned(),
            power_profile: power_profile.map(str::to_owned),
            hovered,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_meter_row(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    border_px: u32,
    scale: ScaleFactor,
    x: i32,
    y: i32,
    w: i32,
    row_h: u32,
    label: &str,
    value: &str,
    pct: Option<u8>,
    bar_color: Rgb,
) {
    let label_w = scale.snap_px(36.0).max(28);
    let val_w = scale.snap_px(48.0).max(36);
    let gap = scale.snap_px(6.0).max(4);
    let _ = draw_text_in_band(pixmap, text, x, y, row_h, label, palette.muted);

    let bar_x = x.saturating_add(label_w);
    let bar_w = w
        .saturating_sub(label_w)
        .saturating_sub(val_w)
        .saturating_sub(gap)
        .max(24);
    let bar_wu = u32::try_from(bar_w).unwrap_or(24);
    let bar_h = u32::try_from(scale.snap_px(8.0).max(4)).unwrap_or(8);
    let bar_y = y.saturating_add(i32::try_from(row_h.saturating_sub(bar_h) / 2).unwrap_or(0));
    fill_rect(pixmap, bar_x, bar_y, bar_wu, bar_h, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        bar_x,
        bar_y,
        bar_wu,
        bar_h,
        border_px,
        palette.border,
    );

    if let Some(p) = pct {
        let clamped = u32::from(p.min(100));
        let inner_w = bar_wu.saturating_sub(border_px.saturating_mul(2));
        let fill_w = (inner_w.saturating_mul(clamped)) / 100;
        if fill_w > 0 {
            let b_i = i32::try_from(border_px).unwrap_or(1);
            fill_rect(
                pixmap,
                bar_x.saturating_add(b_i),
                bar_y.saturating_add(b_i),
                fill_w,
                bar_h.saturating_sub(border_px.saturating_mul(2)).max(1),
                bar_color,
            );
        }
    }

    let shown_val = truncate_chars(value, 7);
    let vw = i32::try_from(text.measure_line_width(&shown_val)).unwrap_or(0);
    let vx = x.saturating_add(w).saturating_sub(vw);
    let _ = draw_text_in_band(pixmap, text, vx, y, row_h, &shown_val, palette.fg);
}

/// Renders `evoker:widget-system` onto an opaque pixmap (`r = 0`, crisp borders + live bars).
pub fn draw_system_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &SystemWidgetView,
) -> WidgetLayout<SystemHitTarget> {
    let mut layout = WidgetLayout::default();
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetSystemTitle),
        view.power_profile.as_deref(),
        view.hovered == Some(SystemHitTarget::Body),
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: SystemHitTarget::Header,
    });

    let body_top = y;
    let body_h = pixmap
        .height()
        .saturating_sub(u32::try_from(body_top.max(0)).unwrap_or(0))
        .saturating_sub(border_px)
        .max(1);
    let inner_wu = u32::try_from(inner_w.max(1)).unwrap_or(1);
    let semantic = Theme::from_palette(*palette).semantic_colors();

    let row_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
    let row_gap = scale.snap_px(4.0).max(2);
    let row_step = i32::try_from(row_h).unwrap_or(22).saturating_add(row_gap);

    let cpu_val = view
        .cpu_pct
        .map_or_else(|| "--".to_owned(), |p| format!("{p}%"));
    let cpu_color = match view.cpu_pct {
        Some(p) if p >= 85 => semantic.danger,
        Some(p) if p >= 65 => semantic.warn,
        _ => palette.accent1,
    };
    draw_meter_row(
        pixmap,
        text,
        palette,
        border_px,
        scale,
        inner_x,
        y,
        inner_w,
        row_h,
        "CPU",
        &cpu_val,
        view.cpu_pct,
        cpu_color,
    );
    y = y.saturating_add(row_step);

    let ram_val = view.ram_label.as_deref().unwrap_or("--");
    let ram_color = match view.ram_pct {
        Some(p) if p >= 85 => semantic.danger,
        Some(p) if p >= 70 => semantic.warn,
        _ => palette.accent2,
    };
    draw_meter_row(
        pixmap,
        text,
        palette,
        border_px,
        scale,
        inner_x,
        y,
        inner_w,
        row_h,
        "RAM",
        ram_val,
        view.ram_pct,
        ram_color,
    );
    y = y
        .saturating_add(row_step)
        .saturating_add(scale.snap_px(2.0));

    // Bottom status summary line (BAT · VOL · TMP).
    let mut parts: Vec<String> = Vec::new();
    if let Some(ref bat) = view.battery_label
        && !bat.trim().is_empty()
    {
        parts.push(bat.trim().to_owned());
    }
    if !view.volume_label.trim().is_empty() {
        parts.push(view.volume_label.trim().to_owned());
    }
    if let Some(ref tmp) = view.temp_label {
        parts.push(format!("TMP {tmp}"));
    }
    let summary = if parts.is_empty() {
        "Métricas en espera".to_owned()
    } else {
        truncate_chars(&parts.join(" · "), 34)
    };
    let summary_fg = if view.volume_label.contains("MUTE") {
        semantic.warn
    } else {
        palette.muted
    };
    let _ = draw_text_in_band(pixmap, text, inner_x, y, row_h, &summary, summary_fg);

    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y: body_top,
        w: inner_wu,
        h: body_h,
        target: SystemHitTarget::Body,
    });

    layout
}
