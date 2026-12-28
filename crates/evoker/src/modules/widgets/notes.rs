//! Checklist/notes desktop TUI widget state, atomic JSON persistence, and renderer.

use super::*;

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
    tui: &TuiConfig,
    state: &NotesWidgetState,
) -> WidgetLayout<NotesHitTarget> {
    let mut layout = WidgetLayout::default();
    let count_badge = format!("{}/{}", state.done_count(), state.items.len());
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        evoker_core::i18n::tr(evoker_core::i18n::TextKey::WidgetNotesTitle),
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
// 4. Ping / Latency Widget
// ============================================================================
