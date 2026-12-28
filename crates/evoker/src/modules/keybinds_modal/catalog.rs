//! Built-in keybind catalog metadata, categories, and filtered visible-row builder.

use super::KeybindsState;

/// Built-in 16 core shortcuts (`0..8` Evoker Shell, `8..16` Niri Windows/Workspaces).
/// Each entry holds `(es_label, en_label, pt_label, action, is_evoker)`.
pub(crate) const BUILTIN_META: [(&str, &str, &str, &str, bool); 16] = [
    (
        "Launcher",
        "Launcher",
        "Lançador",
        "evoker ctl launcher",
        true,
    ),
    (
        "Panel rápido",
        "Quick panel",
        "Painel rápido",
        "evoker ctl quick",
        true,
    ),
    (
        "Ajustes",
        "Settings",
        "Configurações",
        "evoker ctl settings",
        true,
    ),
    (
        "Galería fondos",
        "Wallpaper gallery",
        "Galeria de papéis",
        "evoker ctl gallery",
        true,
    ),
    (
        "Bloquear",
        "Lock screen",
        "Bloquear",
        "evoker ctl lock",
        true,
    ),
    (
        "Captura",
        "Screenshot",
        "Captura",
        "evoker ctl cap ui",
        true,
    ),
    (
        "Menú energía",
        "Power menu",
        "Menu de energia",
        "evoker ctl power",
        true,
    ),
    (
        "Apps tematizadas",
        "Themed apps",
        "Apps tematizados",
        "evoker ctl apps",
        true,
    ),
    (
        "Cerrar ventana",
        "Close window",
        "Fechar janela",
        "close-window",
        false,
    ),
    (
        "Ventana flotante",
        "Floating window",
        "Janela flutuante",
        "toggle-window-floating",
        false,
    ),
    (
        "Pantalla completa",
        "Fullscreen",
        "Tela cheia",
        "fullscreen-window",
        false,
    ),
    (
        "Vista general",
        "Overview",
        "Visão geral",
        "toggle-overview",
        false,
    ),
    ("Terminal", "Terminal", "Terminal", "spawn terminal", false),
    (
        "Ancho columna",
        "Column width",
        "Largura da coluna",
        "switch-preset-column-width",
        false,
    ),
    (
        "Espacio arriba",
        "Workspace up",
        "Espaço acima",
        "focus-workspace-up",
        false,
    ),
    (
        "Espacio abajo",
        "Workspace down",
        "Espaço abaixo",
        "focus-workspace-down",
        false,
    ),
];

/// Category filter tabs at the top of `evoker:keybinds`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindCategory {
    All,
    Evoker,
    Windows,
    Custom,
    Niri,
}

impl BindCategory {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Evoker,
        Self::Windows,
        Self::Custom,
        Self::Niri,
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::All => evoker_core::i18n::tr_es_en_pt("TODOS", "ALL", "TODOS"),
            Self::Evoker => "EVOKER",
            Self::Windows => evoker_core::i18n::tr_es_en_pt("VENTANAS", "WINDOWS", "JANELAS"),
            Self::Custom => evoker_core::i18n::tr_es_en_pt("PROPIOS", "CUSTOM", "PRÓPRIOS"),
            Self::Niri => "NIRI",
        }
    }
}

/// Origin of a row in the unified keybind list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindSource {
    Builtin(usize),
    Custom(usize),
    Discovered(usize),
}

/// One display row resolved after filtering by category and search query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindRow {
    pub source: BindSource,
    pub tag: &'static str,
    pub label: String,
    pub action: String,
    pub key: String,
}

impl KeybindsState {
    pub fn builtin_key(&self, idx: usize) -> &str {
        match idx {
            0 => &self.draft.bind_launcher,
            1 => &self.draft.bind_quick_panel,
            2 => &self.draft.bind_settings,
            3 => &self.draft.bind_gallery,
            4 => &self.draft.bind_lock,
            5 => &self.draft.bind_capture,
            6 => &self.draft.bind_power,
            7 => &self.draft.bind_apps,
            8 => &self.draft.bind_close_window,
            9 => &self.draft.bind_toggle_floating,
            10 => &self.draft.bind_fullscreen,
            11 => &self.draft.bind_overview,
            12 => &self.draft.bind_terminal,
            13 => &self.draft.bind_column_width,
            14 => &self.draft.bind_workspace_up,
            15 => &self.draft.bind_workspace_down,
            _ => "",
        }
    }

    pub(super) fn builtin_key_mut(&mut self, idx: usize) -> Option<&mut String> {
        match idx {
            0 => Some(&mut self.draft.bind_launcher),
            1 => Some(&mut self.draft.bind_quick_panel),
            2 => Some(&mut self.draft.bind_settings),
            3 => Some(&mut self.draft.bind_gallery),
            4 => Some(&mut self.draft.bind_lock),
            5 => Some(&mut self.draft.bind_capture),
            6 => Some(&mut self.draft.bind_power),
            7 => Some(&mut self.draft.bind_apps),
            8 => Some(&mut self.draft.bind_close_window),
            9 => Some(&mut self.draft.bind_toggle_floating),
            10 => Some(&mut self.draft.bind_fullscreen),
            11 => Some(&mut self.draft.bind_overview),
            12 => Some(&mut self.draft.bind_terminal),
            13 => Some(&mut self.draft.bind_column_width),
            14 => Some(&mut self.draft.bind_workspace_up),
            15 => Some(&mut self.draft.bind_workspace_down),
            _ => None,
        }
    }

    /// Resolves ALL keybinds matching the active category & search filter.
    #[must_use]
    pub fn visible_rows(&self) -> Vec<BindRow> {
        let mut rows =
            Vec::with_capacity(16 + self.draft.custom_binds.len() + self.discovered.len());

        // 1. Custom user binds (always first in Custom/All so user creations are front-and-center)
        if matches!(self.category, BindCategory::All | BindCategory::Custom) {
            let custom_tag = evoker_core::i18n::tr_es_en_pt("PROPIO", "CUSTOM", "PRÓPRIO");
            for (i, cb) in self.draft.custom_binds.iter().enumerate() {
                rows.push(BindRow {
                    source: BindSource::Custom(i),
                    tag: custom_tag,
                    label: cb.label.clone(),
                    action: cb.action.clone(),
                    key: cb.key.clone(),
                });
            }
        }

        // 2. Built-in 16 core shortcuts (8 Evoker Shell + 8 Niri Windows/Workspaces)
        let win_tag = evoker_core::i18n::tr_es_en_pt("VENTANA", "WINDOW", "JANELA");
        for (i, (es, en, pt, action, is_evoker)) in BUILTIN_META.iter().enumerate() {
            let show = match self.category {
                BindCategory::All => true,
                BindCategory::Evoker => *is_evoker,
                BindCategory::Windows => !*is_evoker,
                BindCategory::Custom | BindCategory::Niri => false,
            };
            if show {
                rows.push(BindRow {
                    source: BindSource::Builtin(i),
                    tag: if *is_evoker { "EVOKER" } else { win_tag },
                    label: evoker_core::i18n::tr_es_en_pt(es, en, pt).to_owned(),
                    action: (*action).to_owned(),
                    key: self.builtin_key(i).to_owned(),
                });
            }
        }

        // 3. ALL discovered binds from ~/.config/niri/config.kdl & included .kdl files
        if matches!(
            self.category,
            BindCategory::All | BindCategory::Niri | BindCategory::Evoker | BindCategory::Windows
        ) {
            for (i, d) in self.discovered.iter().enumerate() {
                let is_evoker_src = d.source == "Evoker";
                let cat_ok = match self.category {
                    BindCategory::All | BindCategory::Niri => true,
                    BindCategory::Evoker => is_evoker_src,
                    BindCategory::Windows => !is_evoker_src,
                    BindCategory::Custom => false,
                };
                if !cat_ok {
                    continue;
                }
                // Avoid showing an exact duplicate already overridden in custom_binds
                let overridden = self.draft.custom_binds.iter().any(|c| {
                    c.key.eq_ignore_ascii_case(&d.key) && c.action.trim() == d.action.trim()
                });
                if overridden {
                    continue;
                }
                rows.push(BindRow {
                    source: BindSource::Discovered(i),
                    tag: if is_evoker_src { "EVK-KDL" } else { "NIRI" },
                    label: d.label.clone(),
                    action: d.action.clone(),
                    key: d.key.clone(),
                });
            }
        }

        let needle = self.search.trim().to_ascii_lowercase();
        if !needle.is_empty() {
            let active_src = matches!(
                self.edit,
                super::EditTarget::Key | super::EditTarget::Label | super::EditTarget::Action
            )
            .then_some(self.editing_source)
            .flatten();
            rows.retain(|r| {
                active_src == Some(r.source)
                    || r.key.to_ascii_lowercase().contains(&needle)
                    || r.label.to_ascii_lowercase().contains(&needle)
                    || r.action.to_ascii_lowercase().contains(&needle)
                    || r.tag.to_ascii_lowercase().contains(&needle)
            });
        }
        rows
    }

    #[must_use]
    pub fn selected_row(&self, rows: &[BindRow]) -> Option<BindRow> {
        if rows.is_empty() {
            None
        } else {
            rows.get(self.selected.min(rows.len() - 1)).cloned()
        }
    }

    /// Resolves the row shown in the 3-field editor, prioritizing `editing_source` while editing.
    #[must_use]
    pub fn active_edit_row(&self, rows: &[BindRow]) -> Option<BindRow> {
        if matches!(
            self.edit,
            super::EditTarget::Key | super::EditTarget::Label | super::EditTarget::Action
        ) && let Some(src) = self.editing_source
            && let Some(found) = rows.iter().find(|r| r.source == src)
        {
            return Some(found.clone());
        }
        self.selected_row(rows)
    }
}
