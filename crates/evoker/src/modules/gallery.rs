//! Ephemeral diagonal cascade wallpaper gallery (`evoker:gallery`):
//! pure state, 180 ms slide animation, max 7 visible cards, and 100 % opaque TUI rendering.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evoker_core::config::AnimationsMode;
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, Theme};
use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::render::{
    ChipColors, TextEngine, draw_chip_label_scaled, draw_text_in_band, fill_rect,
    stroke_rect_border,
};
use crate::sources::thumbs::ThumbnailData;
use crate::wayland::output::ScaleFactor;

/// Hard cap on simultaneously rendered cards in the cascade (`offsets -3..=+3`).
pub const MAX_VISIBLE_CARDS: usize = 7;

/// Duration of the horizontal/diagonal slide transition between cards.
pub const SLIDE_DURATION: Duration = Duration::from_millis(180);

/// Default logical overlay dimensions when output logical size is unknown.
pub const DEFAULT_GALLERY_LOGICAL_SIZE: (u32, u32) = (960, 500);

#[derive(Debug, Clone, Copy, PartialEq)]
struct SlideAnim {
    from_offset: f32,
    started_at: Instant,
}

/// One visible card slot in back-to-front painter's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GallerySlot {
    pub index: usize,
    pub offset: i8,
}

/// Interactive pointer target inside `evoker:gallery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryHitTarget {
    Card(usize),
    Prev,
    Next,
    Apply,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_gallery`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GalleryHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: GalleryHitTarget,
}

impl GalleryHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Clickable layout emitted by [`draw_gallery`] in back-to-front painter order.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GalleryLayout {
    pub regions: Vec<GalleryHitRegion>,
}

impl GalleryLayout {
    /// Resolves the frontmost interactive target containing `(px, py)`.
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<GalleryHitTarget> {
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Half-width of the in-memory thumbnail window around the active card
/// (7 visible cards + 3 cards of margin per side = at most 13 decoded thumbnails in RAM).
pub const THUMB_WINDOW_RADIUS: usize = 6;

/// Pure gallery state: wallpaper paths, active selection, in-memory thumbnail cache, and slide animation.
#[derive(Debug, Clone)]
pub struct GalleryState {
    paths: Vec<PathBuf>,
    selected: usize,
    hovered: Option<GalleryHitTarget>,
    thumbs: HashMap<usize, ThumbnailData>,
    slide: Option<SlideAnim>,
    animations: AnimationsMode,
}

impl GalleryState {
    /// Creates a new gallery state, pre-selecting `current_wallpaper` if found in `paths`.
    #[must_use]
    pub fn new(
        paths: Vec<PathBuf>,
        current_wallpaper: Option<&Path>,
        animations: AnimationsMode,
    ) -> Self {
        let selected = current_wallpaper
            .and_then(|cur| paths.iter().position(|p| p.as_path() == cur))
            .unwrap_or(0);
        Self {
            paths,
            selected,
            hovered: None,
            thumbs: HashMap::new(),
            slide: None,
            animations,
        }
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<GalleryHitTarget> {
        self.hovered
    }

    /// Updates hovered pointer target; returns `true` if hover state changed.
    pub fn set_hovered(&mut self, target: Option<GalleryHitTarget>) -> bool {
        if self.hovered == target {
            false
        } else {
            self.hovered = target;
            true
        }
    }

    #[must_use]
    pub const fn can_step_left(&self) -> bool {
        self.selected > 0 && self.paths.len() > 1
    }

    #[must_use]
    pub fn can_step_right(&self) -> bool {
        self.paths.len() > 1 && self.selected + 1 < self.paths.len()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    #[must_use]
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub fn selected_path(&self) -> Option<&Path> {
        self.paths.get(self.selected).map(PathBuf::as_path)
    }

    /// Updates animation mode (used on live config reload).
    pub fn set_animations(&mut self, animations: AnimationsMode) {
        self.animations = animations;
        if animations == AnimationsMode::Off {
            self.slide = None;
        }
    }

    /// Returns `true` when `index` falls inside `selected ± THUMB_WINDOW_RADIUS`.
    #[must_use]
    pub const fn is_within_thumb_window(&self, index: usize) -> bool {
        index.abs_diff(self.selected) <= THUMB_WINDOW_RADIUS
    }

    /// Evicts cached thumbnails outside `selected ± THUMB_WINDOW_RADIUS` to keep RAM bounded.
    pub fn prune_thumbnails_to_window(&mut self) {
        let selected = self.selected;
        self.thumbs
            .retain(|&idx, _| idx.abs_diff(selected) <= THUMB_WINDOW_RADIUS);
    }

    /// Stores a decoded thumbnail + preview palette for card `index` if within the active window.
    pub fn insert_thumbnail(&mut self, index: usize, thumb: ThumbnailData) {
        if index < self.paths.len() && self.is_within_thumb_window(index) {
            self.thumbs.insert(index, thumb);
        }
    }

    #[must_use]
    pub fn thumbnail(&self, index: usize) -> Option<&ThumbnailData> {
        self.thumbs.get(&index)
    }

    /// Releases all in-memory thumbnail pixel buffers immediately (called on gallery close).
    pub fn clear_thumbnails(&mut self) {
        self.thumbs.clear();
        self.thumbs.shrink_to_fit();
    }

    /// Moves selection one step left. Returns `true` if the selection changed.
    pub fn step_left(&mut self, now: Instant) -> bool {
        if self.selected == 0 || self.paths.len() <= 1 {
            return false;
        }
        let current_visual = self.slide_offset(now);
        self.selected -= 1;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual - 1.0).clamp(-3.0, 3.0), now);
        true
    }

    /// Moves selection one step right. Returns `true` if the selection changed.
    pub fn step_right(&mut self, now: Instant) -> bool {
        if self.paths.len() <= 1 || self.selected + 1 >= self.paths.len() {
            return false;
        }
        let current_visual = self.slide_offset(now);
        self.selected += 1;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual + 1.0).clamp(-3.0, 3.0), now);
        true
    }

    /// Selects an arbitrary valid wallpaper `index`. Returns `true` if selection changed.
    #[allow(clippy::cast_precision_loss)]
    pub fn select_index(&mut self, index: usize, now: Instant) -> bool {
        if index >= self.paths.len() || index == self.selected {
            return false;
        }
        let current_visual = self.slide_offset(now);
        let delta = if index > self.selected {
            (index - self.selected) as f32
        } else {
            -((self.selected - index) as f32)
        };
        self.selected = index;
        self.prune_thumbnails_to_window();
        self.start_slide((current_visual + delta).clamp(-3.0, 3.0), now);
        true
    }

    fn start_slide(&mut self, from_offset: f32, now: Instant) {
        if self.animations == AnimationsMode::Short {
            self.slide = Some(SlideAnim {
                from_offset,
                started_at: now,
            });
        } else {
            self.slide = None;
        }
    }

    /// Advances slide animation state; returns `true` while still animating, `false` once settled.
    pub fn tick_slide(&mut self, now: Instant) -> bool {
        if self.animations == AnimationsMode::Off {
            self.slide = None;
            return false;
        }
        let Some(anim) = self.slide else {
            return false;
        };
        let elapsed = now.saturating_duration_since(anim.started_at);
        if elapsed >= SLIDE_DURATION {
            self.slide = None;
            false
        } else {
            true
        }
    }

    /// Linear progress in `[0.0, 1.0]` (`1.0` when idle or animations are off).
    #[must_use]
    pub fn slide_progress(&self, now: Instant) -> f32 {
        if self.animations == AnimationsMode::Off {
            return 1.0;
        }
        let Some(anim) = self.slide else {
            return 1.0;
        };
        let elapsed = now.saturating_duration_since(anim.started_at);
        (elapsed.as_secs_f32() / SLIDE_DURATION.as_secs_f32()).clamp(0.0, 1.0)
    }

    /// Continuous eased visual offset in card units (`0.0` at rest).
    #[must_use]
    pub fn slide_offset(&self, now: Instant) -> f32 {
        let Some(anim) = self.slide else {
            return 0.0;
        };
        if self.animations == AnimationsMode::Off {
            return 0.0;
        }
        let t = self.slide_progress(now);
        let ease_out = 1.0 - (1.0 - t).powi(3);
        anim.from_offset * (1.0 - ease_out)
    }

    /// Returns up to [`MAX_VISIBLE_CARDS`] (7) slots around `selected` (`offsets -3..=+3`),
    /// sorted back-to-front so outer cards render behind the central selected card.
    #[must_use]
    pub fn visible_slots(&self) -> Vec<GallerySlot> {
        if self.paths.is_empty() {
            return Vec::new();
        }
        let mut slots = Vec::with_capacity(MAX_VISIBLE_CARDS);
        let painter_order: [i8; MAX_VISIBLE_CARDS] = [-3, 3, -2, 2, -1, 1, 0];
        for offset in painter_order {
            let idx_opt = if offset < 0 {
                self.selected
                    .checked_sub(usize::from(offset.unsigned_abs()))
            } else {
                self.selected
                    .checked_add(usize::from(offset.unsigned_abs()))
            };
            if let Some(index) = idx_opt
                && index < self.paths.len()
            {
                slots.push(GallerySlot { index, offset });
            }
        }
        slots
    }
}

/// Computes a responsive logical size for the centered `evoker:gallery` overlay on an output.
#[must_use]
pub fn overlay_logical_size(output_logical: Option<(u32, u32)>) -> (u32, u32) {
    let Some((out_w, out_h)) = output_logical else {
        return DEFAULT_GALLERY_LOGICAL_SIZE;
    };
    let target_w = (out_w.saturating_mul(78) / 100).clamp(480, 1080);
    let target_h = (out_h.saturating_mul(64) / 100).clamp(320, 560);
    (target_w.min(out_w.max(1)), target_h.min(out_h.max(1)))
}

/// Renders the entire `evoker:gallery` overlay onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` borders)
/// and returns its interactive pointer hit-testing layout.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn draw_gallery(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &GalleryState,
    base_palette: &Palette,
    scale: ScaleFactor,
    now: Instant,
) -> GalleryLayout {
    let mut layout = GalleryLayout::default();
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return layout;
    }

    let theme = Theme::from_palette(*base_palette);
    let hover_colors = theme.state_colors(ComponentState::Hover);
    let focus_colors = theme.state_colors(ComponentState::Focus);
    let disabled_colors = theme.state_colors(ComponentState::Disabled);

    let border_px = scale.border_width_px();
    let pad = u32::try_from(scale.snap_px(12.0).max(4)).unwrap_or(12);
    let header_h = u32::try_from(scale.snap_px(32.0).max(20)).unwrap_or(32);
    let footer_h = u32::try_from(scale.snap_px(36.0).max(24)).unwrap_or(36);

    // 1) Opaque panel background + crisp 1 px outer frame.
    fill_rect(pixmap, 0, 0, width, height, base_palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, base_palette.border);

    // 2) Header strip: `[ GALLERY ]` chip, counter, and interactive action buttons.
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        i32::try_from(border_px).unwrap_or(1),
        width.saturating_sub(border_px.saturating_mul(2)),
        header_h,
        base_palette.surface,
    );
    let header_bottom_y = i32::try_from(border_px.saturating_add(header_h)).unwrap_or(33);
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        header_bottom_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        border_px,
        base_palette.border,
    );

    let chip_h = header_h.saturating_sub(8).max(14);
    let chip_y =
        i32::try_from(border_px.saturating_add((header_h.saturating_sub(chip_h)) / 2)).unwrap_or(4);
    let chip_x = i32::try_from(pad).unwrap_or(12);
    let chip_w = draw_chip_label_scaled(
        pixmap,
        text_engine,
        (chip_x, chip_y),
        chip_h,
        "GALLERY",
        ChipColors::from_palette(base_palette),
        scale,
    );

    let counter_text = if state.is_empty() {
        "0 / 0".to_owned()
    } else {
        format!("{} / {}", state.selected_index() + 1, state.len())
    };
    let counter_x = chip_x
        .saturating_add(i32::try_from(chip_w).unwrap_or(80))
        .saturating_add(i32::try_from(pad).unwrap_or(12));
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        counter_x,
        i32::try_from(border_px).unwrap_or(1),
        header_h,
        &counter_text,
        base_palette.fg,
    );

    // Header action buttons laid out right-to-left: `[ < ] [ > ] [ APPLY ] [ X ]`.
    let btn_gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
    let btn_pad_x = u32::try_from(scale.snap_px(8.0).max(4)).unwrap_or(8);
    let buttons = [
        (GalleryHitTarget::Close, "X", true),
        (GalleryHitTarget::Apply, "APPLY", !state.is_empty()),
        (GalleryHitTarget::Next, ">", state.can_step_right()),
        (GalleryHitTarget::Prev, "<", state.can_step_left()),
    ];
    let mut right_edge = width.saturating_sub(pad);
    for (target, label, enabled) in buttons {
        let formatted = format!("[ {label} ]");
        let text_w = text_engine.shape_line(&formatted).width_px;
        let btn_w = text_w.saturating_add(btn_pad_x.saturating_mul(2));
        if right_edge <= btn_w {
            break;
        }
        let bx = i32::try_from(right_edge.saturating_sub(btn_w)).unwrap_or(0);
        if bx <= counter_x.saturating_add(56) {
            break;
        }
        let colors = if !enabled {
            ChipColors {
                chip_bg: disabled_colors.bg,
                border: disabled_colors.border,
                fg: disabled_colors.fg,
            }
        } else if state.hovered() == Some(target) {
            ChipColors {
                chip_bg: hover_colors.bg,
                border: hover_colors.border,
                fg: hover_colors.fg,
            }
        } else {
            ChipColors::from_palette(base_palette)
        };
        let drawn_w = draw_chip_label_scaled(
            pixmap,
            text_engine,
            (bx, chip_y),
            chip_h,
            label,
            colors,
            scale,
        );
        if enabled {
            layout.regions.push(GalleryHitRegion {
                x: bx,
                y: chip_y,
                w: drawn_w,
                h: chip_h,
                target,
            });
        }
        right_edge = right_edge.saturating_sub(drawn_w).saturating_sub(btn_gap);
    }

    // 3) Empty state: `[ GALLERY ]` + `NO WALLPAPERS`.
    if state.is_empty() {
        draw_empty_state(
            pixmap,
            text_engine,
            base_palette,
            scale,
            header_bottom_y,
            width,
            height,
        );
        return layout;
    }

    // 4) Diagonal cascade body (max 7 cards, back-to-front).
    let body_top = border_px.saturating_add(header_h).saturating_add(border_px);
    let body_bottom = height.saturating_sub(footer_h).saturating_sub(border_px);
    let body_h = body_bottom.saturating_sub(body_top).max(1);

    let center_x = (width as f32) * 0.5;
    let center_y = (body_top as f32) + (body_h as f32) * 0.5;

    let base_card_w = ((width as f32) * 0.42).max(120.0);
    let base_card_h = ((body_h as f32) * 0.72).max(80.0);
    let step_x = ((width as f32) * 0.135).max(32.0);
    let step_y = ((body_h as f32) * 0.055).max(6.0);
    let slide_off = state.slide_offset(now);

    let slots = state.visible_slots();
    for slot in slots {
        let eff = f32::from(slot.offset) + slide_off;
        let abs_eff = eff.abs();
        let size_factor = (1.0 - abs_eff * 0.13).clamp(0.54, 1.0);
        let card_w = (base_card_w * size_factor).round().max(48.0) as u32;
        let card_h = (base_card_h * size_factor).round().max(36.0) as u32;

        let card_cx = center_x + eff * step_x;
        let card_cy = center_y + eff * step_y;
        let card_x = (card_cx - (card_w as f32) * 0.5).round() as i32;
        let card_y = (card_cy - (card_h as f32) * 0.5).round() as i32;

        let is_selected = slot.offset == 0;
        let is_hovered = state.hovered() == Some(GalleryHitTarget::Card(slot.index));
        let (card_bg, card_border) = if is_selected {
            (focus_colors.bg, focus_colors.border)
        } else if is_hovered {
            (hover_colors.bg, hover_colors.border)
        } else {
            (base_palette.chip_bg, base_palette.border)
        };

        fill_rect(pixmap, card_x, card_y, card_w, card_h, card_bg);
        stroke_rect_border(
            pixmap,
            card_x,
            card_y,
            card_w,
            card_h,
            border_px,
            card_border,
        );
        layout.regions.push(GalleryHitRegion {
            x: card_x,
            y: card_y,
            w: card_w,
            h: card_h,
            target: GalleryHitTarget::Card(slot.index),
        });

        let inset = border_px.saturating_add(u32::try_from(scale.snap_px(4.0).max(2)).unwrap_or(4));
        let img_x = card_x.saturating_add(i32::try_from(inset).unwrap_or(5));
        let img_y = card_y.saturating_add(i32::try_from(inset).unwrap_or(5));
        let img_w = card_w.saturating_sub(inset.saturating_mul(2));
        let img_h = card_h.saturating_sub(inset.saturating_mul(2));

        if img_w > 0 && img_h > 0 {
            if let Some(thumb) = state.thumbnail(slot.index) {
                blit_thumbnail_cover(pixmap, thumb, img_x, img_y, img_w, img_h);
            } else {
                fill_rect(pixmap, img_x, img_y, img_w, img_h, base_palette.chip_bg);
                let loading = "LOADING...";
                let lw = text_engine.shape_line(loading).width_px;
                let lx =
                    img_x.saturating_add(i32::try_from(img_w.saturating_sub(lw) / 2).unwrap_or(0));
                let _ = draw_text_in_band(
                    pixmap,
                    text_engine,
                    lx,
                    img_y,
                    img_h,
                    loading,
                    base_palette.muted,
                );
            }
        }

        // Highlight central card with `[ SELECTED ]` chip (`chip_bg` + `accent1` border).
        if is_selected {
            let badge_h = u32::try_from(scale.snap_px(22.0).max(16)).unwrap_or(22);
            let badge_pad = scale.snap_px(8.0).max(4);
            let _ = draw_chip_label_scaled(
                pixmap,
                text_engine,
                (
                    card_x.saturating_add(badge_pad),
                    card_y.saturating_add(badge_pad),
                ),
                badge_h,
                "SELECTED",
                ChipColors {
                    chip_bg: base_palette.chip_bg,
                    border: base_palette.accent1,
                    fg: base_palette.fg,
                },
                scale,
            );
        }
    }

    // 5) Footer strip: clean filename + 5 opaque preview palette swatches.
    let footer_y =
        i32::try_from(height.saturating_sub(footer_h).saturating_sub(border_px)).unwrap_or(0);
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y.saturating_sub(i32::try_from(border_px).unwrap_or(1)),
        width.saturating_sub(border_px.saturating_mul(2)),
        border_px,
        base_palette.border,
    );
    fill_rect(
        pixmap,
        i32::try_from(border_px).unwrap_or(1),
        footer_y,
        width.saturating_sub(border_px.saturating_mul(2)),
        footer_h,
        base_palette.surface,
    );

    let filename = state
        .selected_path()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("UNKNOWN");
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        i32::try_from(pad).unwrap_or(12),
        footer_y,
        footer_h,
        filename,
        base_palette.fg,
    );

    let preview_palette = state
        .thumbnail(state.selected_index())
        .map_or(*base_palette, |t| t.palette);
    draw_palette_swatches(
        pixmap,
        &preview_palette,
        base_palette.border,
        scale,
        width,
        footer_y,
        footer_h,
        pad,
    );
    layout
}

fn draw_empty_state(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    body_top_y: i32,
    width: u32,
    height: u32,
) {
    let border_px = scale.border_width_px();
    let box_w = u32::try_from(scale.snap_px(280.0).max(160))
        .unwrap_or(280)
        .min(width.saturating_sub(16).max(1));
    let box_h = u32::try_from(scale.snap_px(92.0).max(56))
        .unwrap_or(92)
        .min(height.saturating_sub(16).max(1));

    let body_h = height.saturating_sub(u32::try_from(body_top_y.max(0)).unwrap_or(0));
    let box_x = i32::try_from(width.saturating_sub(box_w) / 2).unwrap_or(0);
    let box_y =
        body_top_y.saturating_add(i32::try_from(body_h.saturating_sub(box_h) / 2).unwrap_or(0));

    fill_rect(pixmap, box_x, box_y, box_w, box_h, palette.surface);
    stroke_rect_border(
        pixmap,
        box_x,
        box_y,
        box_w,
        box_h,
        border_px,
        palette.border,
    );

    let msg = "NO WALLPAPERS";
    let msg_w = text_engine.shape_line(msg).width_px;
    let msg_x = box_x.saturating_add(i32::try_from(box_w.saturating_sub(msg_w) / 2).unwrap_or(0));
    let _ = draw_text_in_band(pixmap, text_engine, msg_x, box_y, box_h, msg, palette.muted);
}

#[allow(clippy::too_many_arguments)]
fn draw_palette_swatches(
    pixmap: &mut Pixmap,
    preview: &Palette,
    border_color: Rgb,
    scale: ScaleFactor,
    panel_width: u32,
    footer_y: i32,
    footer_h: u32,
    pad: u32,
) {
    let swatches = [
        preview.bg,
        preview.surface,
        preview.accent1,
        preview.accent2,
        preview.fg,
    ];
    let border_px = scale.border_width_px();
    let swatch_size = u32::try_from(scale.snap_px(18.0).max(10))
        .unwrap_or(18)
        .min(footer_h.saturating_sub(6).max(6));
    let gap = u32::try_from(scale.snap_px(6.0).max(3)).unwrap_or(6);
    let total_w = swatch_size
        .saturating_mul(u32::try_from(swatches.len()).unwrap_or(5))
        .saturating_add(
            gap.saturating_mul(u32::try_from(swatches.len().saturating_sub(1)).unwrap_or(4)),
        );

    let start_x =
        i32::try_from(panel_width.saturating_sub(total_w).saturating_sub(pad)).unwrap_or(0);
    let swatch_y = footer_y
        .saturating_add(i32::try_from(footer_h.saturating_sub(swatch_size) / 2).unwrap_or(0));

    let step = i32::try_from(swatch_size.saturating_add(gap)).unwrap_or(24);
    for (idx, color) in swatches.iter().enumerate() {
        let sx = start_x.saturating_add(step.saturating_mul(i32::try_from(idx).unwrap_or(0)));
        fill_rect(pixmap, sx, swatch_y, swatch_size, swatch_size, *color);
        stroke_rect_border(
            pixmap,
            sx,
            swatch_y,
            swatch_size,
            swatch_size,
            border_px,
            border_color,
        );
    }
}

/// Blits an opaque RGBA [`ThumbnailData`] centered-cover into `[dst_x, dst_x + dst_w) x [dst_y, dst_y + dst_h)`
/// on `pixmap`, guaranteeing `alpha == 0xFF` and zero out-of-bounds panics.
fn blit_thumbnail_cover(
    pixmap: &mut Pixmap,
    thumb: &ThumbnailData,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
) {
    if thumb.width == 0 || thumb.height == 0 || dst_w == 0 || dst_h == 0 {
        return;
    }
    let pm_w = pixmap.width();
    let pm_h = pixmap.height();
    let pm_w_i = i32::try_from(pm_w).unwrap_or(i32::MAX);
    let pm_h_i = i32::try_from(pm_h).unwrap_or(i32::MAX);

    let x0 = dst_x.max(0);
    let y0 = dst_y.max(0);
    let x1 = dst_x
        .saturating_add(i32::try_from(dst_w).unwrap_or(0))
        .min(pm_w_i);
    let y1 = dst_y
        .saturating_add(i32::try_from(dst_h).unwrap_or(0))
        .min(pm_h_i);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let (crop_x, crop_y, crop_w, crop_h) = cover_crop_rect(thumb.width, thumb.height, dst_w, dst_h);

    let src_w_usize = thumb.width as usize;
    let pm_w_usize = pm_w as usize;
    let (src_pixels, _) = thumb.rgba.as_chunks::<4>();
    let dst_pixels = pixmap.pixels_mut();

    for py in y0..y1 {
        let local_y = u32::try_from(py - dst_y).unwrap_or(0);
        let sy = crop_y
            .saturating_add(
                u32::try_from((u64::from(local_y) * u64::from(crop_h)) / u64::from(dst_h))
                    .unwrap_or(0),
            )
            .min(thumb.height - 1);
        let src_row = (sy as usize).saturating_mul(src_w_usize);
        let dst_row = (py as usize).saturating_mul(pm_w_usize);

        for px in x0..x1 {
            let local_x = u32::try_from(px - dst_x).unwrap_or(0);
            let sx = crop_x
                .saturating_add(
                    u32::try_from((u64::from(local_x) * u64::from(crop_w)) / u64::from(dst_w))
                        .unwrap_or(0),
                )
                .min(thumb.width - 1);
            if let Some(&[r, g, b, _]) = src_pixels.get(src_row.saturating_add(sx as usize))
                && let Some(slot) = dst_pixels.get_mut(dst_row.saturating_add(px as usize))
                && let Some(opaque) = PremultipliedColorU8::from_rgba(r, g, b, 0xFF)
            {
                *slot = opaque;
            }
        }
    }
}

fn cover_crop_rect(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32, u32, u32) {
    let lhs = u64::from(src_w) * u64::from(dst_h);
    let rhs = u64::from(dst_w) * u64::from(src_h);
    if lhs > rhs {
        let desired_w =
            (u64::from(src_h) * u64::from(dst_w) + u64::from(dst_h) / 2) / u64::from(dst_h);
        let crop_w = u32::try_from(desired_w.clamp(1, u64::from(src_w))).unwrap_or(src_w);
        ((src_w - crop_w) / 2, 0, crop_w, src_h)
    } else if lhs < rhs {
        let desired_h =
            (u64::from(src_w) * u64::from(dst_h) + u64::from(dst_w) / 2) / u64::from(dst_w);
        let crop_h = u32::try_from(desired_h.clamp(1, u64::from(src_h))).unwrap_or(src_h);
        (0, (src_h - crop_h) / 2, src_w, crop_h)
    } else {
        (0, 0, src_w, src_h)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use evoker_core::config::AnimationsMode;
    use evoker_core::palette::{Palette, Rgb};

    use super::{GalleryState, MAX_VISIBLE_CARDS, SLIDE_DURATION, draw_gallery};
    use crate::render::{TextEngine, new_opaque_pixmap};
    use crate::sources::thumbs::ThumbnailData;
    use crate::wayland::output::ScaleFactor;

    fn sample_paths(count: usize) -> Vec<PathBuf> {
        (0..count)
            .map(|i| PathBuf::from(format!("/tmp/wall_{i:02}.png")))
            .collect()
    }

    fn solid_thumb(color: Rgb, w: u32, h: u32) -> ThumbnailData {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&[color.r, color.g, color.b, 0xFF]);
            rgb.extend_from_slice(&[color.r, color.g, color.b]);
        }
        let palette = Palette::from_rgb_buffer_or_fallback(&rgb, w as usize, h as usize);
        ThumbnailData {
            width: w,
            height: h,
            rgba,
            palette,
        }
    }

    #[test]
    fn visible_slots_respects_max_7_cards_across_0_1_3_7_and_20_items() {
        for count in [0_usize, 1, 3, 7, 20] {
            let paths = sample_paths(count);
            let mid = if count > 0 {
                Some(paths[count / 2].clone())
            } else {
                None
            };
            let state = GalleryState::new(paths, mid.as_deref(), AnimationsMode::Short);
            let slots = state.visible_slots();
            assert!(
                slots.len() <= MAX_VISIBLE_CARDS,
                "count={count} produced {} slots > {MAX_VISIBLE_CARDS}",
                slots.len()
            );
            match count {
                0 => assert_eq!(slots.len(), 0),
                1 => assert_eq!(slots.len(), 1),
                3 => assert_eq!(slots.len(), 3),
                7 | 20 => assert_eq!(slots.len(), MAX_VISIBLE_CARDS),
                _ => {}
            }
            if let Some(last) = slots.last() {
                assert_eq!(last.offset, 0, "selected card must paint last (on top)");
                assert_eq!(last.index, state.selected_index());
            }
        }
    }

    #[test]
    fn navigation_slide_animation_progress_180ms_and_off_mode() {
        let t0 = Instant::now();
        let mut state = GalleryState::new(sample_paths(5), None, AnimationsMode::Short);
        assert_eq!(state.selected_index(), 0);
        assert!(!state.step_left(t0));
        assert!(!state.tick_slide(t0));

        // Step right -> animates over 180 ms from 0.0 to 1.0.
        assert!(state.step_right(t0));
        assert_eq!(state.selected_index(), 1);
        assert_eq!(state.selected_path(), Some(Path::new("/tmp/wall_01.png")));
        assert!(state.tick_slide(t0));
        assert!((state.slide_progress(t0) - 0.0).abs() < 0.001);

        let t_mid = t0 + Duration::from_millis(90);
        assert!(state.tick_slide(t_mid));
        let mid_p = state.slide_progress(t_mid);
        assert!(mid_p > 0.45 && mid_p < 0.55);
        assert!(state.slide_offset(t_mid).abs() > 0.0);

        let t_end = t0 + SLIDE_DURATION;
        assert!(!state.tick_slide(t_end));
        assert!((state.slide_progress(t_end) - 1.0).abs() < 0.001);
        assert!((state.slide_offset(t_end) - 0.0).abs() < 0.001);

        // Step left back to 0.
        assert!(state.step_left(t_end));
        assert_eq!(state.selected_index(), 0);

        // AnimationsMode::Off -> zero active slide timer.
        let mut off_state = GalleryState::new(sample_paths(5), None, AnimationsMode::Off);
        assert!(off_state.step_right(t0));
        assert!(!off_state.tick_slide(t0));
        assert!((off_state.slide_progress(t0) - 1.0).abs() < 0.001);
        assert!((off_state.slide_offset(t0) - 0.0).abs() < 0.001);
    }

    #[test]
    fn opaque_render_with_selected_card_swatches_and_empty_state() {
        let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
        let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
        let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
            return;
        }

        let mut log = Vec::new();
        let mut engine = match TextEngine::load_default(&mut log) {
            Ok(e) => e,
            Err(err) => panic!("font load failed: {err}"),
        };
        let palette = Palette::default();
        let now = Instant::now();

        // 1) Empty gallery state renders cleanly and stays 100 % opaque.
        let empty = GalleryState::new(Vec::new(), None, AnimationsMode::Short);
        let mut pm_empty = match new_opaque_pixmap(640, 360, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap alloc failed: {err}"),
        };
        draw_gallery(
            &mut pm_empty,
            &mut engine,
            &empty,
            &palette,
            ScaleFactor::default(),
            now,
        );
        for px in pm_empty.pixels() {
            assert_eq!(px.alpha(), 0xFF);
        }

        // 2) Populated cascade with loaded central thumbnail + swatches renders 100 % opaque.
        let paths = sample_paths(9);
        let mut populated = GalleryState::new(
            paths,
            Some(Path::new("/tmp/wall_04.png")),
            AnimationsMode::Short,
        );
        populated.insert_thumbnail(4, solid_thumb(Rgb::new(40, 140, 210), 64, 36));
        let mut pm_full = match new_opaque_pixmap(800, 440, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap alloc failed: {err}"),
        };
        draw_gallery(
            &mut pm_full,
            &mut engine,
            &populated,
            &palette,
            ScaleFactor::from_fractional_120(150),
            now,
        );
        let mut accent_pixels = 0usize;
        for px in pm_full.pixels() {
            assert_eq!(px.alpha(), 0xFF);
            if px.red() == palette.accent1.r
                && px.green() == palette.accent1.g
                && px.blue() == palette.accent1.b
            {
                accent_pixels += 1;
            }
        }
        assert!(
            accent_pixels > 0,
            "expected accent1 border/chip pixels on selected gallery card"
        );
    }

    #[test]
    fn hit_test_prioritizes_frontmost_card_and_header_buttons() {
        use super::GalleryHitTarget;

        let primary = Path::new(evoker_core::config::FONT_PRIMARY_PATH);
        let fb_nl = Path::new(evoker_core::config::FONT_FALLBACK_NL_PATH);
        let fb_nerd = Path::new(evoker_core::config::FONT_FALLBACK_NERD_PATH);
        if !primary.is_file() && !fb_nl.is_file() && !fb_nerd.is_file() {
            return;
        }

        let mut log = Vec::new();
        let Ok(mut engine) = TextEngine::load_default(&mut log) else {
            return;
        };
        let palette = Palette::default();
        let now = Instant::now();
        let paths = sample_paths(5);
        let mut state = GalleryState::new(
            paths,
            Some(Path::new("/tmp/wall_02.png")),
            AnimationsMode::Short,
        );
        let Ok(mut pm) = new_opaque_pixmap(800, 440, palette.bg) else {
            return;
        };
        let layout = draw_gallery(
            &mut pm,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
            now,
        );
        // Center of the overlay hits the frontmost selected card (index 2).
        assert_eq!(layout.hit_test(400, 220), Some(GalleryHitTarget::Card(2)));
        // Header buttons are all enabled at index 2 of 5.
        for target in [
            GalleryHitTarget::Prev,
            GalleryHitTarget::Next,
            GalleryHitTarget::Apply,
            GalleryHitTarget::Close,
        ] {
            let region = layout.regions.iter().find(|r| r.target == target).copied();
            assert!(region.is_some(), "missing button {target:?}");
            if let Some(r) = region {
                assert_eq!(layout.hit_test(r.x + 2, r.y + 2), Some(target));
            }
        }

        // Hovering a side card changes rendered pixels and select_index moves selection.
        assert!(state.set_hovered(Some(GalleryHitTarget::Card(3))));
        assert!(!state.set_hovered(Some(GalleryHitTarget::Card(3))));
        let Ok(mut pm_hover) = new_opaque_pixmap(800, 440, palette.bg) else {
            return;
        };
        let _ = draw_gallery(
            &mut pm_hover,
            &mut engine,
            &state,
            &palette,
            ScaleFactor::default(),
            now,
        );
        assert!(pm_hover.pixels().iter().all(|p| p.alpha() == 0xFF));
        assert_ne!(pm.data(), pm_hover.data());

        assert!(state.select_index(4, now));
        assert_eq!(state.selected_index(), 4);
        assert!(!state.can_step_right());
        assert!(!state.select_index(4, now));
        assert!(!state.select_index(99, now));
    }

    #[test]
    fn thumbnail_cache_evicts_outside_active_window() {
        let now = Instant::now();
        let mut state = GalleryState::new(sample_paths(30), None, AnimationsMode::Off);
        for i in 0..30 {
            state.insert_thumbnail(i, solid_thumb(Rgb::new(10, 20, 30), 16, 16));
        }
        assert!(state.thumbnail(0).is_some());
        assert!(state.thumbnail(super::THUMB_WINDOW_RADIUS).is_some());
        assert!(state.thumbnail(super::THUMB_WINDOW_RADIUS + 1).is_none());

        assert!(state.select_index(15, now));
        assert!(state.thumbnail(0).is_none());
        assert!(state.thumbnail(6).is_none());
        state.insert_thumbnail(15, solid_thumb(Rgb::new(40, 50, 60), 16, 16));
        assert!(state.thumbnail(15).is_some());
    }
}
