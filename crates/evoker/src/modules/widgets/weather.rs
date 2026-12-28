//! Desktop weather TUI widget (`evoker:widget-weather`).
//!
//! Reuses the daemon's cached Open-Meteo `WeatherState` with zero extra background timers;
//! clicking `[ REFRESCAR ]` triggers an on-demand refresh and clicking the body opens Calendar.

use super::*;
use crate::render::draw_text_in_band_sized;

/// Clickable targets inside `evoker:widget-weather`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherHitTarget {
    Header,
    Refresh,
    Body,
}

/// View model fed into [`draw_weather_widget`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WeatherWidgetView {
    /// Primary cached temperature+condition line (e.g. `"18°C · Nublado"` or `"SIN UBICACION"`).
    pub line1: String,
    /// Secondary details line (e.g. `"Sensación 17° · Viento 8 km/h"`).
    pub line2: String,
    /// Compact badge in header (`"LIVE"`, `"CACHÉ"`, `"OFFLINE"`, `"SIN LOC"`).
    pub status_badge: String,
    pub can_refresh: bool,
    pub is_error: bool,
    pub hovered: Option<WeatherHitTarget>,
}

/// Renders `evoker:widget-weather` onto an opaque pixmap.
pub fn draw_weather_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    view: &WeatherWidgetView,
) -> WidgetLayout<WeatherHitTarget> {
    let mut layout = WidgetLayout::default();
    let badge = (!view.status_badge.is_empty()).then_some(view.status_badge.as_str());
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetWeatherTitle),
        badge,
        !view.is_error && view.can_refresh,
    );

    let border_i32 = i32::try_from(border_px).unwrap_or(1);
    let header_hu = u32::try_from(scale.snap_px(HEADER_H).max(1)).unwrap_or(1);
    layout.regions.push(WidgetHitRegion {
        x: border_i32,
        y: border_i32,
        w: pixmap.width().saturating_sub(border_px.saturating_mul(2)),
        h: header_hu,
        target: WeatherHitTarget::Header,
    });

    let body_top = y;
    let semantic = Theme::from_palette(*palette).semantic_colors();

    // Split primary line into temperature token (large) + condition text.
    let (temp_tok, cond_tok) = if let Some((left, right)) = view.line1.split_once(' ') {
        if left.contains('°') {
            (left, right.trim_start_matches(['·', ' ']))
        } else {
            ("", view.line1.as_str())
        }
    } else if view.line1.contains('°') {
        (view.line1.as_str(), "")
    } else {
        ("", view.line1.as_str())
    };

    let main_h = u32::try_from(scale.snap_px(30.0).max(20)).unwrap_or(30);
    if !temp_tok.is_empty() {
        let temp_font = scale.snap_px(22.0).max(15) as f32;
        let tw = draw_text_in_band_sized(
            pixmap,
            text,
            inner_x,
            y,
            main_h,
            temp_font,
            temp_tok,
            palette.accent1,
        );
        if !cond_tok.is_empty() {
            let cond = truncate_chars(cond_tok, 18);
            let cx = inner_x
                .saturating_add(i32::try_from(tw).unwrap_or(0))
                .saturating_add(scale.snap_px(8.0));
            let _ = draw_text_in_band(pixmap, text, cx, y, main_h, &cond, palette.fg);
        }
    } else {
        let fallback = truncate_chars(
            if cond_tok.is_empty() {
                "Sin datos de clima"
            } else {
                cond_tok
            },
            30,
        );
        let fg = if view.is_error {
            semantic.warn
        } else {
            palette.muted
        };
        let _ = draw_text_in_band(pixmap, text, inner_x, y, main_h, &fallback, fg);
    }
    y = y
        .saturating_add(i32::try_from(main_h).unwrap_or(30))
        .saturating_add(scale.snap_px(2.0));

    let sub_h = u32::try_from(scale.snap_px(18.0).max(14)).unwrap_or(18);
    let sub = truncate_chars(
        if view.line2.trim().is_empty() {
            "Configura latitud/longitud en config.toml"
        } else {
            view.line2.trim()
        },
        34,
    );
    let _ = draw_text_in_band(pixmap, text, inner_x, y, sub_h, &sub, palette.muted);
    let body_end = y.saturating_add(i32::try_from(sub_h).unwrap_or(18));
    layout.regions.push(WidgetHitRegion {
        x: inner_x,
        y: body_top,
        w: u32::try_from(inner_w.max(1)).unwrap_or(1),
        h: u32::try_from(body_end.saturating_sub(body_top).max(1)).unwrap_or(1),
        target: WeatherHitTarget::Body,
    });

    y = body_end.saturating_add(scale.snap_px(6.0));
    let btn_h = scale.snap_px(BUTTON_H).max(16);
    let label = if view.can_refresh {
        "REFRESCAR"
    } else {
        "SIN UBICACIÓN"
    };
    let hovered = view.can_refresh && view.hovered == Some(WeatherHitTarget::Refresh);
    draw_button(
        pixmap, text, palette, border_px, inner_x, y, inner_w, btn_h, label, hovered, false,
    );
    if view.can_refresh {
        layout.regions.push(WidgetHitRegion {
            x: inner_x,
            y,
            w: u32::try_from(inner_w.max(1)).unwrap_or(1),
            h: u32::try_from(btn_h).unwrap_or(16),
            target: WeatherHitTarget::Refresh,
        });
    }

    layout
}
