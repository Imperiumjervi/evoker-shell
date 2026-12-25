//! Shared desktop widget positioning, layout store, chrome, and button helpers.

use super::*;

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
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(parsed) = serde_json::from_str::<BTreeMap<String, WidgetPosition>>(&raw) else {
            return Self::default();
        };
        let mut positions = BTreeMap::new();
        for (k, pos) in parsed {
            let kind = match k.as_str() {
                "pomodoro" => Some(WidgetKind::Pomodoro),
                "notes" => Some(WidgetKind::Notes),
                "ping" => Some(WidgetKind::Ping),
                "now_playing" => Some(WidgetKind::NowPlaying),
                "clock" => Some(WidgetKind::Clock),
                "system" => Some(WidgetKind::System),
                "weather" => Some(WidgetKind::Weather),
                "calendar" => Some(WidgetKind::Calendar),
                "clipboard" => Some(WidgetKind::Clipboard),
                "ai" => Some(WidgetKind::Ai),
                "lyrics" => Some(WidgetKind::Lyrics),
                _ => None,
            };
            if let Some(kind) = kind {
                positions.insert(kind, pos);
            }
        }
        Self { positions }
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
pub(super) fn paint_widget_chrome(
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
pub(super) fn draw_button(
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

pub(super) fn truncate_chars(input: &str, max_chars: usize) -> String {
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
    use super::*;

    #[test]
    fn widgets_layout_store_persists_ai_widget_roundtrip() {
        let dir = std::env::temp_dir().join(format!("evoker-wlayout-ai-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("widgets-layout.json");
        let mut store = WidgetsLayoutStore::default();
        store.set(WidgetKind::Ai, WidgetPosition { x: 420, y: 180 });
        store.save_atomic(&path).expect("save layout");
        let loaded = WidgetsLayoutStore::load_from_file(&path);
        assert_eq!(
            loaded.get(WidgetKind::Ai),
            Some(WidgetPosition { x: 420, y: 180 })
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_widget_drag_does_not_oscillate() {
        // Simulate consecutive Wayland motion frames where surface-local pointer resets to grab after margin commit.
        let mut cur = WidgetPosition { x: 100, y: 100 };
        for step_dx in [10, 5, 8, -3] {
            cur = clamp_widget_pos(
                cur.x.saturating_add(step_dx),
                cur.y,
                300,
                200,
                1920,
                1080,
                28,
                28,
            );
        }
        assert_eq!(cur.x, 120);
    }
}
