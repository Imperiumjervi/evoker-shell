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
    let text_w = i32::try_from(text_engine.shape_line(label).width_px).unwrap_or(0);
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
}

impl DrawCtx {
    pub(super) fn row_colors(self, selected: bool, hovered: bool) -> StateColors {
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
