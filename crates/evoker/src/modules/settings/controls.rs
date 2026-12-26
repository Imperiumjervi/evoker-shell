//! Settings GUI layout hit regions and reusable row/stepper/grid TUI controls.

use super::*;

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
    pub scroll_y: i32,
    pub max_scroll: i32,
    pub viewport_top: i32,
    pub viewport_bottom: i32,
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

pub(super) fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

pub(super) fn truncate_for_width(text_engine: &mut TextEngine, text: &str, max_w: u32) -> String {
    if text_engine.measure_line_width(text) <= max_w {
        return text.to_owned();
    }
    let mut candidate = String::with_capacity(text.len().min(64) + 2);
    let mut best_len = 0usize;
    for ch in text.chars() {
        candidate.truncate(best_len);
        candidate.push(ch);
        let next_len = candidate.len();
        candidate.push_str("..");
        if text_engine.measure_line_width(&candidate) > max_w {
            break;
        }
        best_len = next_len;
    }
    candidate.truncate(best_len);
    candidate.push_str("..");
    candidate
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_button(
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
    let text_w = i32::try_from(text_engine.measure_line_width(label)).unwrap_or(0);
    let tx = x.saturating_add((i32::try_from(w).unwrap_or(0) - text_w) / 2);
    let _ = draw_text_in_band(pixmap, text_engine, tx.max(x), y, h, label, colors.fg);
}

#[derive(Clone, Copy)]
pub(super) struct DrawCtx {
    pub(super) content_x: i32,
    pub(super) content_w: u32,
    pub(super) row_h: u32,
    pub(super) border_px: u32,
    pub(super) focus_bar_px: u32,
    pub(super) step_btn_w: u32,
    pub(super) pad_i: i32,
    pub(super) normal: StateColors,
    pub(super) hover: StateColors,
    pub(super) focus: StateColors,
    pub(super) disabled: StateColors,
    pub(super) accent: evoker_core::palette::Rgb,
    pub(super) applicable: bool,
}

impl DrawCtx {
    pub(super) fn with_applicable(mut self, applicable: bool) -> Self {
        self.applicable = applicable;
        self
    }

    pub(super) fn row_colors(self, selected: bool, hovered: bool) -> StateColors {
        if !self.applicable {
            if selected {
                StateColors {
                    fg: self.disabled.fg,
                    border: self.disabled.border,
                    ..self.focus
                }
            } else {
                self.disabled
            }
        } else if selected {
            self.focus
        } else if hovered {
            self.hover
        } else {
            self.normal
        }
    }
}

/// Formats an enum/cycle control value as `< value >`.
#[must_use]
pub(super) fn format_cycle_value(value: &str) -> String {
    format!("< {value} >")
}

/// Formats a sub-window/action trigger as `Label >`.
#[must_use]
pub(super) fn format_action_value(label: &str) -> String {
    let trimmed = label.trim().trim_matches(['[', ']']).trim();
    format!("{trimmed} >")
}

/// Formats a font file path into a readable short display name (e.g. `"JetBrains Mono"`).
#[must_use]
pub fn short_font_display_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let file = std::path::Path::new(trimmed)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed);
    let base = file.split('-').next().unwrap_or(file).replace('_', " ");
    if base.eq_ignore_ascii_case("JetBrainsMono") {
        return "JetBrains Mono".to_owned();
    }
    if base.eq_ignore_ascii_case("JetBrainsMonoNL") {
        return "JetBrains Mono NL".to_owned();
    }
    if base.eq_ignore_ascii_case("JetBrainsMonoNerdFontMono")
        || base.eq_ignore_ascii_case("JetBrainsMonoNerdFont")
    {
        return "JetBrains Mono Nerd".to_owned();
    }
    let mut out = String::with_capacity(base.len() + 4);
    let mut prev_lower = false;
    for ch in base.chars() {
        if prev_lower && ch.is_uppercase() {
            out.push(' ');
        }
        out.push(ch);
        prev_lower = ch.is_lowercase();
    }
    out
}

/// Returns the localized contextual help key for the currently focused `(tab, selected)` row.
#[must_use]
pub const fn contextual_help_key(tab: SettingsTab, selected: usize) -> SettingsKey {
    match tab {
        SettingsTab::General => match selected {
            0..=7 => SettingsKey::HelpGeneralAppearance,
            8..=10 => SettingsKey::HelpGeneralBehavior,
            _ => SettingsKey::HelpGeneralApps,
        },
        SettingsTab::Bars => match selected {
            0 => SettingsKey::HelpBarsLayout,
            1..=9 => SettingsKey::HelpBarsStyle,
            10..=14 => SettingsKey::HelpBarsBehavior,
            _ => SettingsKey::HelpBarsModules,
        },
        SettingsTab::Widgets => SettingsKey::HelpWidgets,
        SettingsTab::Capture => SettingsKey::HelpCapture,
        SettingsTab::Idle => SettingsKey::HelpIdle,
        SettingsTab::Effects => {
            if selected >= 13 {
                SettingsKey::HelpEffectsProfiles
            } else {
                SettingsKey::HelpEffects
            }
        }
        SettingsTab::System => SettingsKey::HelpSystem,
    }
}

/// Draws a lightweight uppercase section heading with a subtle right hairline divider.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_section_header(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    ctx: DrawCtx,
    y: i32,
    section_h: u32,
    title: &str,
    palette: &Palette,
) -> i32 {
    let tw = text_engine.measure_line_width(title);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        ctx.content_x,
        y,
        section_h,
        title,
        palette.accent1,
    );
    let rule_x = ctx
        .content_x
        .saturating_add(i32::try_from(tw).unwrap_or(60))
        .saturating_add(8);
    let right_edge = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0));
    if right_edge > rule_x.saturating_add(8) {
        let rule_w = u32::try_from(right_edge.saturating_sub(rule_x)).unwrap_or(0);
        let rule_y = y.saturating_add(i32::try_from(section_h / 2).unwrap_or(8));
        fill_rect(pixmap, rule_x, rule_y, rule_w, 1, palette.border);
    }
    y.saturating_add(i32::try_from(section_h).unwrap_or(17))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_key_value_row(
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
    let pad_u = u32::try_from(ctx.pad_i.max(2)).unwrap_or(4);
    let inner_avail = ctx
        .content_w
        .saturating_sub(ctx.focus_bar_px)
        .saturating_sub(pad_u.saturating_mul(2));

    let display_val = if editing {
        format!("{value}_")
    } else {
        value.to_owned()
    };
    let label_w = text_engine.measure_line_width(label);
    let reserved_label = label_w.min((inner_avail * 55) / 100);
    let val_max_w = inner_avail
        .saturating_sub(reserved_label)
        .saturating_sub(pad_u)
        .max(ctx.content_w / 2);
    let shown = truncate_for_width(text_engine, &display_val, val_max_w);
    let val_w = text_engine.measure_line_width(&shown);
    let val_w_i = i32::try_from(val_w).unwrap_or(0);
    let val_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0))
        .saturating_sub(val_w_i)
        .saturating_sub(ctx.pad_i);
    let max_label_w = u32::try_from(
        val_x
            .saturating_sub(label_x)
            .saturating_sub(ctx.pad_i)
            .max(16),
    )
    .unwrap_or(16);
    let label_shown = truncate_for_width(text_engine, label, max_label_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        label_x,
        y,
        ctx.row_h,
        &label_shown,
        colors.fg,
    );
    let val_fg = if ctx.applicable && (value == "[ON]" || value == "[x]") {
        ctx.accent
    } else {
        colors.fg
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        val_x.max(label_x),
        y,
        ctx.row_h,
        &shown,
        val_fg,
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
pub(super) fn draw_stepper_row(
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

    let btn_h = ctx.row_h.saturating_sub(4).max(12);
    let btn_y = y.saturating_add(2);
    let btn_w = ctx.step_btn_w;
    let btn_w_i = i32::try_from(btn_w).unwrap_or(24);
    let right_edge = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.content_w).unwrap_or(0))
        .saturating_sub(ctx.pad_i / 2);
    let inc_x = right_edge.saturating_sub(btn_w_i);
    let val_w = i32::try_from(text_engine.measure_line_width(value_text)).unwrap_or(0);
    let val_slot_w = val_w.max(56);
    let val_x = inc_x.saturating_sub(val_slot_w + 4);
    let dec_x = val_x.saturating_sub(btn_w_i + 4);

    let label_x = ctx
        .content_x
        .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(3))
        .saturating_add(ctx.pad_i);
    let max_label_w =
        u32::try_from(dec_x.saturating_sub(label_x).saturating_sub(4).max(16)).unwrap_or(16);
    let label_shown = truncate_for_width(text_engine, label, max_label_w);
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        label_x,
        y,
        ctx.row_h,
        &label_shown,
        colors.fg,
    );

    layout.regions.push(SettingsHitRegion {
        x: ctx.content_x,
        y,
        w: ctx.content_w,
        h: ctx.row_h,
        target: SettingsHit::Row(row_idx),
    });

    let dec_colors = if !ctx.applicable {
        ctx.disabled
    } else if hovered_hit == Some(SettingsHit::StepDec(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };
    let inc_colors = if !ctx.applicable {
        ctx.disabled
    } else if hovered_hit == Some(SettingsHit::StepInc(row_idx)) {
        ctx.hover
    } else {
        ctx.normal
    };

    draw_button(
        pixmap,
        text_engine,
        (dec_x, btn_y, btn_w, btn_h),
        "<",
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
        ">",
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
pub(super) fn draw_bar_module_grid(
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
    const COLS: usize = 4;
    let total_gaps = u32::try_from(gap_i.saturating_mul(3)).unwrap_or(12);
    let chip_w = ctx.content_w.saturating_sub(total_gaps) / 4;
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

pub(super) fn step_u16(value: u16, dir: i32, min: u16, max: u16) -> u16 {
    if dir < 0 {
        value.saturating_sub(1).clamp(min, max)
    } else {
        value.saturating_add(1).clamp(min, max)
    }
}

pub(super) fn step_u16_by(value: u16, dir: i32, step: u16, min: u16, max: u16) -> u16 {
    if dir < 0 {
        value.saturating_sub(step).clamp(min, max)
    } else {
        value.saturating_add(step).clamp(min, max)
    }
}

pub(super) fn step_u32(value: u32, dir: i32, step: u32, min: u32, max: u32) -> u32 {
    if dir < 0 {
        value.saturating_sub(step).clamp(min, max)
    } else {
        value.saturating_add(step).clamp(min, max)
    }
}

pub(super) fn step_u64(value: u64, dir: i32, step: u64, min: u64, max: u64) -> u64 {
    if dir < 0 {
        value.saturating_sub(step).clamp(min, max)
    } else {
        value.saturating_add(step).clamp(min, max)
    }
}

/// Formats an idle timeout in seconds for the `5:ENERGÍA` tab (`0` -> `"OFF"`).
#[must_use]
pub fn format_idle_timeout_label(secs: u32) -> String {
    if secs == 0 {
        "OFF".to_owned()
    } else if secs < 60 {
        format!("{secs} s")
    } else if secs.is_multiple_of(3600) {
        format!("{} h", secs / 3600)
    } else if secs.is_multiple_of(60) {
        format!("{} min", secs / 60)
    } else {
        format!("{}m {}s", secs / 60, secs % 60)
    }
}

pub(super) fn cycle_palette_scheme(current: PaletteScheme, dir: i32) -> PaletteScheme {
    const ALL: [PaletteScheme; 3] = [
        PaletteScheme::Auto,
        PaletteScheme::Dark,
        PaletteScheme::Light,
    ];
    let pos = ALL.iter().position(|&s| s == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + ALL.len() - 1) % ALL.len()
    } else {
        (pos + 1) % ALL.len()
    };
    ALL[next]
}

pub(super) fn cycle_palette_profile(current: PaletteProfile, dir: i32) -> PaletteProfile {
    let all = PaletteProfile::ALL;
    let pos = all.iter().position(|&p| p == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + all.len() - 1) % all.len()
    } else {
        (pos + 1) % all.len()
    };
    all[next]
}

pub(super) fn cycle_rec_audio(current: RecAudioMode, dir: i32) -> RecAudioMode {
    const ALL: [RecAudioMode; 3] = [RecAudioMode::None, RecAudioMode::System, RecAudioMode::Mic];
    let pos = ALL.iter().position(|&m| m == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + ALL.len() - 1) % ALL.len()
    } else {
        (pos + 1) % ALL.len()
    };
    ALL[next]
}

pub(super) fn toggle_bar_module(list: &mut Vec<BarModule>, module: BarModule) {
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

pub(super) fn toggle_widget_kind(list: &mut Vec<WidgetKind>, kind: WidgetKind) {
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

pub(super) fn cycle_bar_layout(current: BarLayout, dir: i32) -> BarLayout {
    let all = BarLayout::ALL;
    let pos = all.iter().position(|&l| l == current).unwrap_or(0);
    let next = if dir < 0 {
        (pos + all.len() - 1) % all.len()
    } else {
        (pos + 1) % all.len()
    };
    all[next]
}

#[must_use]
pub(super) fn bar_layout_label(layout: BarLayout) -> &'static str {
    match layout {
        BarLayout::Edge => tr_settings(SettingsKey::LayoutEdge),
        BarLayout::Floating => tr_settings(SettingsKey::LayoutFloating),
        BarLayout::Compact => tr_settings(SettingsKey::LayoutCompact),
        BarLayout::TopOnly => tr_settings(SettingsKey::LayoutTopOnly),
        BarLayout::BottomOnly => tr_settings(SettingsKey::LayoutBottomOnly),
        BarLayout::LeftRail => tr_settings(SettingsKey::LayoutLeftRail),
        BarLayout::RightRail => tr_settings(SettingsKey::LayoutRightRail),
        BarLayout::Custom => tr_settings(SettingsKey::LayoutCustom),
    }
}

#[must_use]
pub(super) fn bar_style_label(style: BarStyle) -> &'static str {
    match style {
        BarStyle::Modern => tr_settings(SettingsKey::StyleModern),
        BarStyle::Classic => tr_settings(SettingsKey::StyleClassic),
    }
}

#[must_use]
pub(super) fn bar_module_label(module: BarModule) -> &'static str {
    match module {
        BarModule::Workspaces => tr_settings(SettingsKey::ModWorkspaces),
        BarModule::Apps => tr_settings(SettingsKey::ModApps),
        BarModule::PinnedApps => tr_settings(SettingsKey::ModPinnedApps),
        BarModule::Clock => tr_settings(SettingsKey::ModClock),
        BarModule::Battery => tr_settings(SettingsKey::ModBattery),
        BarModule::Launcher => tr_settings(SettingsKey::ModLauncher),
        BarModule::Metrics => tr_settings(SettingsKey::ModMetrics),
        BarModule::Volume => tr_settings(SettingsKey::ModVolume),
        BarModule::Tray => tr_settings(SettingsKey::ModTray),
        BarModule::PowerProfile => tr_settings(SettingsKey::ModPowerProfile),
        BarModule::Power => tr_settings(SettingsKey::ModPower),
    }
}

#[must_use]
pub(super) fn widget_kind_label(kind: WidgetKind) -> &'static str {
    match kind {
        WidgetKind::Pomodoro => tr_settings(SettingsKey::WidgetPomodoro),
        WidgetKind::Notes => tr_settings(SettingsKey::WidgetNotes),
        WidgetKind::Ping => tr_settings(SettingsKey::WidgetPing),
        WidgetKind::NowPlaying => tr_settings(SettingsKey::WidgetNowPlaying),
        WidgetKind::Clock => tr_settings(SettingsKey::WidgetClock),
        WidgetKind::System => tr_settings(SettingsKey::WidgetSystem),
        WidgetKind::Weather => tr_settings(SettingsKey::WidgetWeather),
        WidgetKind::Calendar => tr_settings(SettingsKey::WidgetCalendar),
        WidgetKind::Clipboard => tr_settings(SettingsKey::WidgetClipboard),
        WidgetKind::Ai => tr_settings(SettingsKey::WidgetAi),
        WidgetKind::Lyrics => tr_settings(SettingsKey::WidgetLyrics),
    }
}

#[must_use]
pub(super) fn palette_mode_label(mode: PaletteMode) -> &'static str {
    match mode {
        PaletteMode::Auto => tr(TextKey::ValAuto),
        PaletteMode::Fixed => tr(TextKey::ValFixed),
    }
}

#[must_use]
pub(super) fn palette_scheme_label(scheme: PaletteScheme) -> &'static str {
    match scheme {
        PaletteScheme::Auto => tr(TextKey::ValAuto),
        PaletteScheme::Dark => tr(TextKey::ValDark),
        PaletteScheme::Light => tr(TextKey::ValLight),
    }
}

#[must_use]
pub(super) fn palette_profile_label(profile: PaletteProfile) -> &'static str {
    match profile {
        PaletteProfile::Auto => tr(TextKey::ValAuto),
        PaletteProfile::Vivid => tr(TextKey::ValVivid),
        PaletteProfile::Wide => tr(TextKey::ValWide),
        PaletteProfile::Neon => tr_settings(SettingsKey::ValNeon),
        PaletteProfile::Monochrome => tr(TextKey::ValMonochrome),
    }
}

#[must_use]
pub(super) fn animations_mode_label(mode: AnimationsMode) -> &'static str {
    match mode {
        AnimationsMode::Short => tr(TextKey::ValShort),
        AnimationsMode::Off => tr(TextKey::ValOff),
    }
}

#[must_use]
pub(super) fn rec_audio_label(mode: RecAudioMode) -> &'static str {
    match mode {
        RecAudioMode::None => tr_settings(SettingsKey::RecAudioNone),
        RecAudioMode::System => tr_settings(SettingsKey::RecAudioSystem),
        RecAudioMode::Mic => tr_settings(SettingsKey::RecAudioMic),
    }
}
