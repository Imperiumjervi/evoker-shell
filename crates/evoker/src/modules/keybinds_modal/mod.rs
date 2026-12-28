//! Full-catalog, searchable, scrollable Keybinds & Windows Manager (`evoker:keybinds`).
//!
//! Displays ALL Evoker Shell binds, Niri window/workspace binds, custom user binds, and every
//! bind discovered from `~/.config/niri/config.kdl` & included `.kdl` files, with `[+ NUEVO ATAJO]`
//! custom shortcut creation, inline 3-field editing, search, category filters, and atomic Niri sync.

use crate::render::Pixmap;
use evoker_core::config::{CustomBindConfig, SystemConfig};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, StateColors, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::sources::niri_binds_parser::DiscoveredBind;
use crate::wayland::output::ScaleFactor;

mod render;
#[cfg(test)]
mod tests;

pub use render::draw_keybinds_modal;

/// Logical width of `evoker:keybinds` in pixels.
pub const KEYBINDS_WIDTH: u32 = 720;
/// Logical height of `evoker:keybinds` in pixels.
pub const KEYBINDS_HEIGHT: u32 = 532;

pub(crate) const VISIBLE_ROWS: usize = 9;
const MAX_FIELD_CHARS: usize = 128;

mod catalog;
pub use self::catalog::*;

/// Which text input currently owns keyboard focus inside `evoker:keybinds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTarget {
    None,
    Search,
    Key,
    Label,
    Action,
}

/// Interactive pointer target inside `evoker:keybinds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindsHit {
    Category(BindCategory),
    SearchBox,
    Row(usize),
    DeleteCustom(usize),
    EditKey,
    EditLabel,
    EditAction,
    AddCustom,
    SaveApply,
    ResetDefaults,
    Close,
}

/// Physical-pixel clickable region recorded during [`draw_keybinds_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeybindsHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: KeybindsHit,
}

impl KeybindsHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }
}

/// Rendered hit-map for `evoker:keybinds`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct KeybindsLayout {
    pub regions: Vec<KeybindsHitRegion>,
}

impl KeybindsLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<KeybindsHit> {
        self.regions
            .iter()
            .rev()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

/// Inline status/error banner shown above the footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindsBanner {
    pub is_error: bool,
    pub text: String,
}

/// Action returned from [`KeybindsState`] to Wayland.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeybindsOutcome {
    None,
    Redraw,
    SaveApply,
    Close,
}

/// Pure, testable state machine for the full-catalog `evoker:keybinds` modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindsState {
    baseline: SystemConfig,
    draft: SystemConfig,
    discovered: Vec<DiscoveredBind>,
    category: BindCategory,
    search: String,
    selected: usize,
    scroll: usize,
    edit: EditTarget,
    editing_source: Option<BindSource>,
    hovered: Option<KeybindsHit>,
    banner: Option<KeybindsBanner>,
}

impl KeybindsState {
    #[must_use]
    pub fn new(system: SystemConfig, discovered: Vec<DiscoveredBind>) -> Self {
        Self {
            baseline: system.clone(),
            draft: system,
            discovered,
            category: BindCategory::All,
            search: String::new(),
            selected: 0,
            scroll: 0,
            edit: EditTarget::None,
            editing_source: None,
            hovered: None,
            banner: None,
        }
    }

    #[must_use]
    pub const fn draft(&self) -> &SystemConfig {
        &self.draft
    }

    #[must_use]
    pub const fn category(&self) -> BindCategory {
        self.category
    }

    #[must_use]
    pub fn search(&self) -> &str {
        &self.search
    }

    #[must_use]
    pub const fn selected(&self) -> usize {
        self.selected
    }

    #[must_use]
    pub const fn scroll(&self) -> usize {
        self.scroll
    }

    #[must_use]
    pub const fn edit_target(&self) -> EditTarget {
        self.edit
    }

    #[must_use]
    pub const fn is_editing(&self) -> bool {
        !matches!(self.edit, EditTarget::None)
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<KeybindsHit> {
        self.hovered
    }

    #[must_use]
    pub fn banner(&self) -> Option<&KeybindsBanner> {
        self.banner.as_ref()
    }

    #[must_use]
    pub fn has_unsaved_changes(&self) -> bool {
        self.draft != self.baseline
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.banner = Some(KeybindsBanner {
            is_error: false,
            text: text.into(),
        });
    }

    pub fn set_error(&mut self, text: impl Into<String>) {
        self.banner = Some(KeybindsBanner {
            is_error: true,
            text: text.into(),
        });
    }

    fn clear_edit(&mut self) {
        self.edit = EditTarget::None;
        self.editing_source = None;
    }

    pub fn mark_saved(&mut self, applied: SystemConfig, status: impl Into<String>) {
        self.baseline = applied.clone();
        self.draft = applied;
        self.clear_edit();
        self.set_status(status);
    }

    pub fn set_hovered(&mut self, hit: Option<KeybindsHit>) -> bool {
        if self.hovered == hit {
            return false;
        }
        self.hovered = hit;
        true
    }

    fn clamp_selection(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
            self.scroll = 0;
            return;
        }
        if self.selected >= len {
            self.selected = len - 1;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + VISIBLE_ROWS {
            self.scroll = self.selected + 1 - VISIBLE_ROWS;
        }
        let max_scroll = len.saturating_sub(VISIBLE_ROWS);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    pub fn select_category(&mut self, cat: BindCategory) -> KeybindsOutcome {
        self.category = cat;
        self.selected = 0;
        self.scroll = 0;
        self.clear_edit();
        KeybindsOutcome::Redraw
    }

    pub fn move_up(&mut self) -> KeybindsOutcome {
        if self.is_editing() {
            return KeybindsOutcome::None;
        }
        let len = self.visible_rows().len();
        if len == 0 || self.selected == 0 {
            return KeybindsOutcome::None;
        }
        self.selected -= 1;
        self.clamp_selection(len);
        KeybindsOutcome::Redraw
    }

    pub fn move_down(&mut self) -> KeybindsOutcome {
        if self.is_editing() {
            return KeybindsOutcome::None;
        }
        let len = self.visible_rows().len();
        if self.selected + 1 >= len {
            return KeybindsOutcome::None;
        }
        self.selected += 1;
        self.clamp_selection(len);
        KeybindsOutcome::Redraw
    }

    pub fn page_move(&mut self, delta: isize) -> KeybindsOutcome {
        if self.is_editing() {
            return KeybindsOutcome::None;
        }
        let len = self.visible_rows().len();
        if len == 0 {
            return KeybindsOutcome::None;
        }
        let next = self.selected.saturating_add_signed(delta).min(len - 1);
        if next == self.selected {
            return KeybindsOutcome::None;
        }
        self.selected = next;
        self.clamp_selection(len);
        KeybindsOutcome::Redraw
    }

    pub fn scroll_rows(&mut self, delta: isize) -> bool {
        let len = self.visible_rows().len();
        let max_scroll = len.saturating_sub(VISIBLE_ROWS);
        let next = self.scroll.saturating_add_signed(delta).min(max_scroll);
        if next == self.scroll {
            return false;
        }
        self.scroll = next;
        true
    }

    pub fn start_search(&mut self) -> KeybindsOutcome {
        self.edit = EditTarget::Search;
        self.editing_source = None;
        self.banner = None;
        KeybindsOutcome::Redraw
    }

    /// Adds a brand-new custom shortcut and opens the 3-field inline editor on `Tecla`.
    pub fn add_custom_bind(&mut self) -> KeybindsOutcome {
        self.draft.custom_binds.push(CustomBindConfig {
            key: "Mod+".to_owned(),
            label: "Atajo personalizado".to_owned(),
            action: String::new(),
        });
        let new_idx = self.draft.custom_binds.len() - 1;
        if !matches!(self.category, BindCategory::All | BindCategory::Custom) {
            self.category = BindCategory::All;
        }
        self.search.clear();
        let rows = self.visible_rows();
        if let Some(pos) = rows
            .iter()
            .position(|r| r.source == BindSource::Custom(new_idx))
        {
            self.selected = pos;
        }
        self.clamp_selection(rows.len());
        self.edit = EditTarget::Key;
        self.editing_source = Some(BindSource::Custom(new_idx));
        self.set_status("Edita Tecla, Nombre y Comando (Tab cambia de campo, Ctrl+S guarda)");
        KeybindsOutcome::Redraw
    }

    /// Deletes custom bind `custom_idx`.
    pub fn delete_custom_bind(&mut self, custom_idx: usize) -> KeybindsOutcome {
        if custom_idx >= self.draft.custom_binds.len() {
            return KeybindsOutcome::None;
        }
        self.draft.custom_binds.remove(custom_idx);
        self.clear_edit();
        let len = self.visible_rows().len();
        self.clamp_selection(len);
        self.set_status("Atajo personalizado eliminado (pulsa GUARDAR Y APLICAR)");
        KeybindsOutcome::Redraw
    }

    /// Promotes a discovered Niri bind into an editable custom override if needed, and starts editing `target`.
    fn begin_edit_field(&mut self, target: EditTarget) -> KeybindsOutcome {
        let rows = self.visible_rows();
        let Some(row) = self.selected_row(&rows) else {
            return KeybindsOutcome::None;
        };
        match row.source {
            BindSource::Builtin(bi) => {
                self.edit = EditTarget::Key;
                self.editing_source = Some(BindSource::Builtin(bi));
                self.banner = None;
                KeybindsOutcome::Redraw
            }
            BindSource::Custom(ci) => {
                self.edit = target;
                self.editing_source = Some(BindSource::Custom(ci));
                self.banner = None;
                KeybindsOutcome::Redraw
            }
            BindSource::Discovered(di) => {
                if let Some(d) = self.discovered.get(di).cloned() {
                    self.draft.custom_binds.push(CustomBindConfig {
                        key: d.key,
                        label: d.label,
                        action: d.action,
                    });
                    let new_ci = self.draft.custom_binds.len() - 1;
                    if !matches!(self.category, BindCategory::All | BindCategory::Custom) {
                        self.category = BindCategory::All;
                    }
                    let new_rows = self.visible_rows();
                    if let Some(pos) = new_rows
                        .iter()
                        .position(|r| r.source == BindSource::Custom(new_ci))
                    {
                        self.selected = pos;
                        self.clamp_selection(new_rows.len());
                    }
                    self.edit = target;
                    self.editing_source = Some(BindSource::Custom(new_ci));
                    self.set_status(evoker_core::i18n::tr_es_en_pt(
                        "Atajo copiado a PROPIOS para editarlo y sobrescribirlo en Niri",
                        "Shortcut copied to CUSTOM to edit and override in Niri",
                        "Atalho copiado para PRÓPRIOS para editar e sobrescrever no Niri",
                    ));
                    KeybindsOutcome::Redraw
                } else {
                    KeybindsOutcome::None
                }
            }
        }
    }

    pub fn press_enter(&mut self) -> KeybindsOutcome {
        match self.edit {
            EditTarget::None => self.begin_edit_field(EditTarget::Key),
            EditTarget::Search | EditTarget::Key | EditTarget::Label | EditTarget::Action => {
                self.clear_edit();
                let len = self.visible_rows().len();
                self.clamp_selection(len);
                KeybindsOutcome::Redraw
            }
        }
    }

    pub fn press_tab(&mut self) -> KeybindsOutcome {
        match self.edit {
            EditTarget::None => {
                let idx = BindCategory::ALL
                    .iter()
                    .position(|&c| c == self.category)
                    .unwrap_or(0);
                self.select_category(BindCategory::ALL[(idx + 1) % BindCategory::ALL.len()])
            }
            EditTarget::Search => {
                self.clear_edit();
                KeybindsOutcome::Redraw
            }
            EditTarget::Key => {
                if matches!(self.editing_source, Some(BindSource::Custom(_))) {
                    self.edit = EditTarget::Label;
                    KeybindsOutcome::Redraw
                } else {
                    self.clear_edit();
                    KeybindsOutcome::Redraw
                }
            }
            EditTarget::Label => {
                self.edit = EditTarget::Action;
                KeybindsOutcome::Redraw
            }
            EditTarget::Action => {
                self.edit = EditTarget::Key;
                KeybindsOutcome::Redraw
            }
        }
    }

    pub fn press_escape(&mut self) -> KeybindsOutcome {
        if self.is_editing() {
            self.clear_edit();
            let len = self.visible_rows().len();
            self.clamp_selection(len);
            KeybindsOutcome::Redraw
        } else if !self.search.is_empty() {
            self.search.clear();
            self.selected = 0;
            self.scroll = 0;
            KeybindsOutcome::Redraw
        } else {
            KeybindsOutcome::Close
        }
    }

    pub fn press_save(&mut self) -> KeybindsOutcome {
        self.clear_edit();
        KeybindsOutcome::SaveApply
    }

    fn active_buffer_mut(&mut self) -> Option<&mut String> {
        match self.edit {
            EditTarget::None => None,
            EditTarget::Search => Some(&mut self.search),
            EditTarget::Key | EditTarget::Label | EditTarget::Action => {
                let source = self.editing_source.or_else(|| {
                    let rows = self.visible_rows();
                    self.selected_row(&rows).map(|r| r.source)
                })?;
                match (source, self.edit) {
                    (BindSource::Builtin(bi), EditTarget::Key) => self.builtin_key_mut(bi),
                    (BindSource::Custom(ci), EditTarget::Key) => {
                        self.draft.custom_binds.get_mut(ci).map(|c| &mut c.key)
                    }
                    (BindSource::Custom(ci), EditTarget::Label) => {
                        self.draft.custom_binds.get_mut(ci).map(|c| &mut c.label)
                    }
                    (BindSource::Custom(ci), EditTarget::Action) => {
                        self.draft.custom_binds.get_mut(ci).map(|c| &mut c.action)
                    }
                    _ => None,
                }
            }
        }
    }

    pub fn backspace(&mut self) -> KeybindsOutcome {
        let is_search = self.edit == EditTarget::Search;
        if let Some(buf) = self.active_buffer_mut()
            && buf.pop().is_some()
        {
            if is_search {
                self.selected = 0;
                self.scroll = 0;
            }
            self.banner = None;
            return KeybindsOutcome::Redraw;
        }
        KeybindsOutcome::None
    }

    pub fn push_text(&mut self, text: &str) -> KeybindsOutcome {
        let is_search = self.edit == EditTarget::Search;
        let Some(buf) = self.active_buffer_mut() else {
            return KeybindsOutcome::None;
        };
        let mut changed = false;
        for ch in text.chars() {
            if ch.is_control() || ch == '\0' {
                continue;
            }
            if buf.chars().count() >= MAX_FIELD_CHARS {
                break;
            }
            buf.push(ch);
            changed = true;
        }
        if changed {
            if is_search {
                self.selected = 0;
                self.scroll = 0;
            }
            self.banner = None;
            KeybindsOutcome::Redraw
        } else {
            KeybindsOutcome::None
        }
    }

    pub fn reset_defaults(&mut self) -> KeybindsOutcome {
        self.draft.reset_keybinds_to_default();
        self.clear_edit();
        let len = self.visible_rows().len();
        self.clamp_selection(len);
        self.set_status(evoker_core::i18n::tr_es_en_pt(
            "Atajos base restablecidos (pulsa GUARDAR Y APLICAR)",
            "Base shortcuts reset (press SAVE & APPLY)",
            "Atalhos base redefinidos (pressione SALVAR E APLICAR)",
        ));
        KeybindsOutcome::Redraw
    }

    pub fn click(&mut self, hit: KeybindsHit) -> KeybindsOutcome {
        match hit {
            KeybindsHit::Category(cat) => self.select_category(cat),
            KeybindsHit::SearchBox => self.start_search(),
            KeybindsHit::Row(vis_idx) => {
                let len = self.visible_rows().len();
                if vis_idx >= len {
                    return KeybindsOutcome::None;
                }
                let already = self.selected == vis_idx;
                self.selected = vis_idx;
                self.clamp_selection(len);
                if already {
                    self.begin_edit_field(EditTarget::Key)
                } else {
                    self.clear_edit();
                    KeybindsOutcome::Redraw
                }
            }
            KeybindsHit::DeleteCustom(ci) => self.delete_custom_bind(ci),
            KeybindsHit::EditKey => self.begin_edit_field(EditTarget::Key),
            KeybindsHit::EditLabel => self.begin_edit_field(EditTarget::Label),
            KeybindsHit::EditAction => self.begin_edit_field(EditTarget::Action),
            KeybindsHit::AddCustom => self.add_custom_bind(),
            KeybindsHit::SaveApply => self.press_save(),
            KeybindsHit::ResetDefaults => self.reset_defaults(),
            KeybindsHit::Close => {
                self.clear_edit();
                KeybindsOutcome::Close
            }
        }
    }
}
