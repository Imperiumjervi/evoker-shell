//! Bar layout presets and geometry constants (`[bars]` section of `config.toml`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Default vertical margin (logical px) for floating/custom bar layouts.
pub const BAR_FLOATING_MARGIN_Y: i32 = 8;

/// Default horizontal margin (logical px) for floating/custom bar layouts.
pub const BAR_FLOATING_MARGIN_X: i32 = 12;

/// Default spacing (logical px) between cells/modules inside bars.
pub const BAR_MODULE_GAP_DEFAULT: u16 = 4;

/// Default horizontal inner padding (logical px) for bar cells and edges.
pub const BAR_PADDING_X_DEFAULT: u16 = 6;

/// Minimum horizontal inner padding (logical px) for `bars.padding_x`.
pub const BAR_PADDING_X_MIN: u16 = 2;

/// Maximum horizontal inner padding (logical px) for `bars.padding_x`.
pub const BAR_PADDING_X_MAX: u16 = 20;

/// Step size (logical px) for `bars.padding_x` in Settings.
pub const BAR_PADDING_X_STEP: u16 = 2;

/// Maximum horizontal edge margin (logical px) for `bars.margin_x`.
pub const BAR_MARGIN_X_MAX: u16 = 240;

/// Step size (logical px) for `bars.margin_x` in Settings.
pub const BAR_MARGIN_X_STEP: u16 = 4;

/// Maximum vertical edge margin (logical px) for `bars.margin_y`.
pub const BAR_MARGIN_Y_MAX: u16 = 48;

/// Step size (logical px) for `bars.margin_y` in Settings.
pub const BAR_MARGIN_Y_STEP: u16 = 2;

/// Maximum module spacing (logical px) for `bars.module_gap`.
pub const BAR_MODULE_GAP_MAX: u16 = 24;

/// Step size (logical px) for `bars.module_gap` in Settings.
pub const BAR_MODULE_GAP_STEP: u16 = 2;

/// Default logical width (px) of vertical rails (`LeftRail` / `RightRail`).
pub const BAR_RAIL_WIDTH_PX: u32 = 52;

/// Minimum logical width (px) for `bars.rail_width`.
pub const BAR_RAIL_WIDTH_MIN: u16 = 40;

/// Maximum logical width (px) for `bars.rail_width`.
pub const BAR_RAIL_WIDTH_MAX: u16 = 84;

/// Step size (logical px) for `bars.rail_width` in Settings.
pub const BAR_RAIL_WIDTH_STEP: u16 = 4;

/// Minimum width percentage for `BarLayout::Compact`.
pub const BAR_COMPACT_WIDTH_PCT_MIN: u16 = 40;

/// Maximum width percentage for `BarLayout::Compact`.
pub const BAR_COMPACT_WIDTH_PCT_MAX: u16 = 100;

/// Default width percentage for `BarLayout::Compact`.
pub const BAR_COMPACT_WIDTH_PCT_DEFAULT: u16 = 72;

/// Step size (%) for `bars.compact_width_pct` in Settings.
pub const BAR_COMPACT_WIDTH_PCT_STEP: u16 = 5;

/// Minimum outer border width (logical px) when `bars.show_border` is true.
pub const BAR_BORDER_WIDTH_MIN: u16 = 1;

/// Maximum outer border width (logical px) when `bars.show_border` is true.
pub const BAR_BORDER_WIDTH_MAX: u16 = 3;

/// Default outer border width (logical px) when `bars.show_border` is true.
pub const BAR_BORDER_WIDTH_DEFAULT: u16 = 1;

/// Selectable bar layout preset (`bars.layout` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarLayout {
    /// Traditional full-width top and bottom bars anchored flush to screen edges.
    #[default]
    Edge,
    /// Full-span floating top and bottom bars with crisp outer margins.
    Floating,
    /// Centered compact dual bars floating away from screen corners.
    Compact,
    /// Single floating top bar (bottom bar omitted).
    TopOnly,
    /// Single floating bottom bar (top bar omitted).
    BottomOnly,
    /// Vertical left rail (`Anchor::LEFT`) replacing horizontal top/bottom bars.
    LeftRail,
    /// Vertical right rail (`Anchor::RIGHT`) replacing horizontal top/bottom bars.
    RightRail,
    /// User-customized layout using `margin_x`, `margin_y`, `module_gap`, and non-empty module lists.
    Custom,
}

impl BarLayout {
    pub const ALL: [Self; 8] = [
        Self::Edge,
        Self::Floating,
        Self::Compact,
        Self::TopOnly,
        Self::BottomOnly,
        Self::LeftRail,
        Self::RightRail,
        Self::Custom,
    ];

    #[must_use]
    pub const fn shows_top(self) -> bool {
        !matches!(self, Self::BottomOnly)
    }

    #[must_use]
    pub const fn shows_bottom(self) -> bool {
        matches!(
            self,
            Self::Edge | Self::Floating | Self::Compact | Self::BottomOnly | Self::Custom
        )
    }

    #[must_use]
    pub const fn is_vertical(self) -> bool {
        matches!(self, Self::LeftRail | Self::RightRail)
    }

    #[must_use]
    pub fn top_inset_px(self, bar_height: u16, margin_y: u16) -> i32 {
        match self {
            Self::Edge => i32::from(bar_height),
            Self::Floating | Self::Compact | Self::TopOnly | Self::Custom => {
                i32::from(bar_height).saturating_add(i32::from(margin_y))
            }
            Self::BottomOnly | Self::LeftRail | Self::RightRail => 0,
        }
    }

    #[must_use]
    pub fn bottom_inset_px(self, bar_height: u16, margin_y: u16) -> i32 {
        match self {
            Self::Edge => i32::from(bar_height),
            Self::Floating | Self::Compact | Self::BottomOnly | Self::Custom => {
                i32::from(bar_height).saturating_add(i32::from(margin_y))
            }
            Self::TopOnly | Self::LeftRail | Self::RightRail => 0,
        }
    }

    #[must_use]
    pub fn left_inset_px(self, rail_width: u16, margin_x: u16) -> i32 {
        match self {
            Self::LeftRail => i32::from(rail_width).saturating_add(i32::from(margin_x)),
            _ => 0,
        }
    }

    #[must_use]
    pub fn right_inset_px(self, rail_width: u16, margin_x: u16) -> i32 {
        match self {
            Self::RightRail => i32::from(rail_width).saturating_add(i32::from(margin_x)),
            _ => 0,
        }
    }
}

/// Maximum number of modules allowed in `bars.top` or `bars.bottom`.
pub const BAR_MODULES_MAX: usize = 32;

const fn default_true() -> bool {
    true
}

/// Maximum number of pinned desktop apps allowed in `bars.pinned_apps`.
pub const BAR_PINNED_APPS_MAX: usize = 12;

/// Visual chrome style for top and bottom bars (`classic` = boxed TUI chips, `modern` = boceto flush + thin separators).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    #[default]
    Classic,
    Modern,
}

/// Supported bar modules in Etapa 1+.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarModule {
    Workspaces,
    Apps,
    /// Optional quick-launch pinned desktop apps resolved via `desktop_entries`.
    PinnedApps,
    Clock,
    Battery,
    Launcher,
    Metrics,
    Volume,
    /// Compact system tray (SNI) icons + `+N` overflow chip; hidden when empty.
    Tray,
    /// Compact power-profile indicator (`PWR` / `BAL` / `PRF`); hidden when the daemon is absent.
    PowerProfile,
    /// Compact power/session button opening the `evoker:power` modal.
    Power,
}

/// Persisted per-layout bar configuration snapshot (`[bars.layout_presets.<layout>]`).
///
/// Automatically saved/restored when switching between [`BarLayout`] styles so each layout
/// keeps its own geometry, chrome style, and module composition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarStylePreset {
    pub height: u16,
    pub always_visible: bool,
    pub style: BarStyle,
    pub show_border: bool,
    pub accent_border: bool,
    pub border_width: u16,
    pub margin_x: u16,
    pub margin_y: u16,
    pub module_gap: u16,
    pub padding_x: u16,
    pub rail_width: u16,
    pub compact_width_pct: u16,
    pub show_date: bool,
    pub rail_compact: bool,
    pub appearance_mode: super::BarAppearanceMode,
    pub separator_style: super::BarSeparatorStyle,
    pub visibility: super::BarVisibilityMode,
    pub workspace_style: super::BarWorkspaceStyle,
    pub show_meters: bool,
    pub meter_length_ch: u8,
    pub show_labels: bool,
    pub launcher_label: String,
    pub vertical_padding_px: u8,
    pub edge_gap_px: u8,
    pub top: Vec<BarModule>,
    pub bottom: Vec<BarModule>,
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub top_zones: super::BarZoneConfig,
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub bottom_zones: super::BarZoneConfig,
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub rail_zones: super::BarZoneConfig,
}

impl Default for BarStylePreset {
    fn default() -> Self {
        Self::for_layout(BarLayout::Edge)
    }
}

impl BarStylePreset {
    /// Curated default settings for `layout`, matching `design/references/bar-style-{1..5}.jpeg`.
    #[must_use]
    pub fn for_layout(layout: BarLayout) -> Self {
        let base_top = vec![
            BarModule::Workspaces,
            BarModule::Apps,
            BarModule::Clock,
            BarModule::Battery,
            BarModule::Tray,
            BarModule::PowerProfile,
            BarModule::Power,
        ];
        let base_bottom = vec![BarModule::Launcher, BarModule::Metrics, BarModule::Volume];
        let mut preset = Self {
            height: super::BAR_HEIGHT_DEFAULT_PX,
            always_visible: true,
            style: BarStyle::Classic,
            show_border: true,
            accent_border: false,
            border_width: BAR_BORDER_WIDTH_DEFAULT,
            margin_x: u16::try_from(BAR_FLOATING_MARGIN_X).unwrap_or(12),
            margin_y: u16::try_from(BAR_FLOATING_MARGIN_Y).unwrap_or(8),
            module_gap: BAR_MODULE_GAP_DEFAULT,
            padding_x: BAR_PADDING_X_DEFAULT,
            rail_width: u16::try_from(BAR_RAIL_WIDTH_PX).unwrap_or(52),
            compact_width_pct: BAR_COMPACT_WIDTH_PCT_DEFAULT,
            show_date: true,
            rail_compact: false,
            appearance_mode: super::BarAppearanceMode::Edge,
            separator_style: super::BarSeparatorStyle::Line,
            visibility: super::BarVisibilityMode::Always,
            workspace_style: super::BarWorkspaceStyle::Numbers,
            show_meters: false,
            meter_length_ch: super::BAR_METER_LENGTH_DEFAULT,
            show_labels: true,
            launcher_label: super::default_launcher_label(),
            vertical_padding_px: super::BAR_VERTICAL_PADDING_DEFAULT_PX,
            edge_gap_px: super::BAR_EDGE_GAP_DEFAULT_PX,
            top: base_top,
            bottom: base_bottom,
            top_zones: super::BarZoneConfig::default(),
            bottom_zones: super::BarZoneConfig::default(),
            rail_zones: super::BarZoneConfig::default(),
        };
        match layout {
            // bar-style-4.jpeg: full-width dual edge bars with modern flush separators.
            BarLayout::Edge => {
                preset.style = BarStyle::Modern;
                preset.margin_x = 0;
                preset.margin_y = 0;
            }
            // bar-style-1.jpeg: floating top/bottom pills with subtle outer margin & accent trim.
            BarLayout::Floating => {
                preset.style = BarStyle::Classic;
                preset.margin_x = 12;
                preset.margin_y = 8;
                preset.module_gap = 6;
                preset.accent_border = true;
            }
            // Centered compact dual bars.
            BarLayout::Compact => {
                preset.style = BarStyle::Modern;
                preset.margin_x = 12;
                preset.margin_y = 8;
                preset.compact_width_pct = BAR_COMPACT_WIDTH_PCT_DEFAULT;
            }
            // bar-style-5.jpeg: single top floating bar uniting launcher, metrics, volume & power.
            BarLayout::TopOnly => {
                preset.style = BarStyle::Modern;
                preset.margin_x = 12;
                preset.margin_y = 8;
                preset.top = vec![
                    BarModule::Workspaces,
                    BarModule::Apps,
                    BarModule::Launcher,
                    BarModule::Clock,
                    BarModule::Metrics,
                    BarModule::Volume,
                    BarModule::Battery,
                    BarModule::Tray,
                    BarModule::PowerProfile,
                    BarModule::Power,
                ];
            }
            // bar-style-3.jpeg: single bottom dock/bar with workspaces, apps, launcher, clock, metrics, volume & battery.
            BarLayout::BottomOnly => {
                preset.style = BarStyle::Modern;
                preset.margin_x = 0;
                preset.margin_y = 0;
                preset.bottom = vec![
                    BarModule::Workspaces,
                    BarModule::Apps,
                    BarModule::Launcher,
                    BarModule::Clock,
                    BarModule::Metrics,
                    BarModule::Volume,
                    BarModule::Battery,
                    BarModule::Power,
                ];
            }
            // bar-style-2.jpeg: vertical side rail with workspaces, apps, clock & system tiles.
            BarLayout::LeftRail | BarLayout::RightRail => {
                preset.style = BarStyle::Classic;
                preset.margin_x = 8;
                preset.margin_y = 8;
                preset.rail_width = u16::try_from(BAR_RAIL_WIDTH_PX).unwrap_or(52);
                preset.rail_compact = false;
            }
            BarLayout::Custom => {}
        }
        preset
    }
}

/// `[bars]` configuration section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarsConfig {
    pub height: u16,
    pub always_visible: bool,
    pub style: BarStyle,
    pub show_border: bool,
    pub accent_border: bool,
    pub border_width: u16,
    pub layout: BarLayout,
    pub margin_x: u16,
    pub margin_y: u16,
    pub module_gap: u16,
    pub padding_x: u16,
    pub rail_width: u16,
    pub compact_width_pct: u16,
    pub show_date: bool,
    pub rail_compact: bool,
    #[serde(default = "default_true")]
    pub show_privacy_indicators: bool,
    #[serde(default = "default_true")]
    pub show_mic_indicator: bool,
    #[serde(default = "default_true")]
    pub show_cam_indicator: bool,
    pub appearance_mode: super::BarAppearanceMode,
    pub separator_style: super::BarSeparatorStyle,
    pub visibility: super::BarVisibilityMode,
    pub workspace_style: super::BarWorkspaceStyle,
    pub show_meters: bool,
    pub meter_length_ch: u8,
    pub show_labels: bool,
    pub launcher_label: String,
    pub vertical_padding_px: u8,
    pub edge_gap_px: u8,
    pub top: Vec<BarModule>,
    pub bottom: Vec<BarModule>,
    /// Explicit Left / Center / Right module zones for the top bar (migrates from `top` if empty).
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub top_zones: super::BarZoneConfig,
    /// Explicit Left / Center / Right module zones for the bottom bar (migrates from `bottom` if empty).
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub bottom_zones: super::BarZoneConfig,
    /// Explicit Top / Center / Bottom module zones for vertical rails (`left`/`center`/`right`).
    #[serde(default, skip_serializing_if = "super::BarZoneConfig::is_empty")]
    pub rail_zones: super::BarZoneConfig,
    /// Optional list of pinned desktop entry IDs/names rendered by [`BarModule::PinnedApps`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_apps: Vec<String>,
    /// Optional per-layout saved bar presets automatically persisted when switching `bars.layout`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub layout_presets: BTreeMap<BarLayout, BarStylePreset>,
}

impl BarsConfig {
    /// Captures the currently active bar settings into a [`BarStylePreset`].
    #[must_use]
    pub fn snapshot_preset(&self) -> BarStylePreset {
        BarStylePreset {
            height: self.height,
            always_visible: self.always_visible,
            style: self.style,
            show_border: self.show_border,
            accent_border: self.accent_border,
            border_width: self.border_width,
            margin_x: self.margin_x,
            margin_y: self.margin_y,
            module_gap: self.module_gap,
            padding_x: self.padding_x,
            rail_width: self.rail_width,
            compact_width_pct: self.compact_width_pct,
            show_date: self.show_date,
            rail_compact: self.rail_compact,
            appearance_mode: self.appearance_mode,
            separator_style: self.separator_style,
            visibility: self.visibility,
            workspace_style: self.workspace_style,
            show_meters: self.show_meters,
            meter_length_ch: self.meter_length_ch,
            show_labels: self.show_labels,
            launcher_label: self.launcher_label.clone(),
            vertical_padding_px: self.vertical_padding_px,
            edge_gap_px: self.edge_gap_px,
            top: self.top.clone(),
            bottom: self.bottom.clone(),
            top_zones: self.top_zones.clone(),
            bottom_zones: self.bottom_zones.clone(),
            rail_zones: self.rail_zones.clone(),
        }
    }

    /// Applies `preset` fields onto the active bar configuration.
    pub fn apply_preset(&mut self, preset: BarStylePreset) {
        self.height = preset.height;
        self.always_visible = preset.always_visible;
        self.style = preset.style;
        self.show_border = preset.show_border;
        self.accent_border = preset.accent_border;
        self.border_width = preset.border_width;
        self.margin_x = preset.margin_x;
        self.margin_y = preset.margin_y;
        self.module_gap = preset.module_gap;
        self.padding_x = preset.padding_x;
        self.rail_width = preset.rail_width;
        self.compact_width_pct = preset.compact_width_pct;
        self.show_date = preset.show_date;
        self.rail_compact = preset.rail_compact;
        self.appearance_mode = preset.appearance_mode;
        self.separator_style = preset.separator_style;
        self.visibility = preset.visibility;
        self.workspace_style = preset.workspace_style;
        self.show_meters = preset.show_meters;
        self.meter_length_ch = preset.meter_length_ch;
        self.show_labels = preset.show_labels;
        self.launcher_label = preset.launcher_label;
        self.vertical_padding_px = preset.vertical_padding_px;
        self.edge_gap_px = preset.edge_gap_px;
        self.top = preset.top;
        self.bottom = preset.bottom;
        self.top_zones = preset.top_zones;
        self.bottom_zones = preset.bottom_zones;
        self.rail_zones = preset.rail_zones;
    }

    /// Returns the effective Top bar zone layout (migrating from `self.top` when `top_zones` is empty).
    #[must_use]
    pub fn effective_top_zones(&self) -> super::BarZoneConfig {
        if self.top_zones.is_empty() {
            super::BarZoneConfig::from_legacy_top(&self.top)
        } else {
            self.top_zones.clone()
        }
    }

    /// Returns the effective Bottom bar zone layout (migrating from `self.bottom` when `bottom_zones` is empty).
    #[must_use]
    pub fn effective_bottom_zones(&self) -> super::BarZoneConfig {
        if self.bottom_zones.is_empty() {
            super::BarZoneConfig::from_legacy_bottom(&self.bottom)
        } else {
            self.bottom_zones.clone()
        }
    }

    /// Returns the effective vertical Rail zone layout (migrating from `top` + `bottom` when `rail_zones` is empty).
    #[must_use]
    pub fn effective_rail_zones(&self) -> super::BarZoneConfig {
        if self.rail_zones.is_empty() {
            super::BarZoneConfig::from_legacy_rail(&self.top, &self.bottom)
        } else {
            self.rail_zones.clone()
        }
    }

    /// Returns the effective zones for `target`.
    #[must_use]
    pub fn effective_zones(&self, target: super::BarTarget) -> super::BarZoneConfig {
        match target {
            super::BarTarget::Top => self.effective_top_zones(),
            super::BarTarget::Bottom => self.effective_bottom_zones(),
            super::BarTarget::Rail => self.effective_rail_zones(),
        }
    }

    /// Replaces the zones for `target` and keeps legacy `top`/`bottom` flat lists synchronized.
    pub fn set_zones(&mut self, target: super::BarTarget, zones: super::BarZoneConfig) {
        match target {
            super::BarTarget::Top => {
                self.top = zones.all_modules();
                self.top_zones = zones;
            }
            super::BarTarget::Bottom => {
                self.bottom = zones.all_modules();
                self.bottom_zones = zones;
            }
            super::BarTarget::Rail => {
                self.rail_zones = zones;
            }
        }
    }

    /// Returns the primary bar target corresponding to the currently selected [`BarLayout`].
    #[must_use]
    pub const fn active_bar_target(&self) -> super::BarTarget {
        match self.layout {
            BarLayout::LeftRail | BarLayout::RightRail => super::BarTarget::Rail,
            BarLayout::BottomOnly => super::BarTarget::Bottom,
            _ => super::BarTarget::Top,
        }
    }

    /// Saves the currently active bar fields into `self.layout_presets[self.layout]`.
    pub fn sync_active_layout_preset(&mut self) {
        let snap = self.snapshot_preset();
        self.layout_presets.insert(self.layout, snap);
    }

    /// Switches `self.layout` to `next`, saving the current layout's settings into
    /// `self.layout_presets` and restoring `next`'s saved preset (or curated default).
    pub fn switch_layout(&mut self, next: BarLayout) {
        if self.layout == next {
            return;
        }
        let current_snapshot = self.snapshot_preset();
        self.layout_presets.insert(self.layout, current_snapshot);
        let restored = self
            .layout_presets
            .get(&next)
            .cloned()
            .unwrap_or_else(|| BarStylePreset::for_layout(next));
        self.apply_preset(restored);
        self.layout = next;
    }
}

impl Default for BarsConfig {
    fn default() -> Self {
        Self {
            height: super::BAR_HEIGHT_DEFAULT_PX,
            always_visible: true,
            style: BarStyle::Classic,
            show_border: true,
            accent_border: false,
            border_width: BAR_BORDER_WIDTH_DEFAULT,
            layout: BarLayout::Edge,
            margin_x: u16::try_from(BAR_FLOATING_MARGIN_X).unwrap_or(12),
            margin_y: u16::try_from(BAR_FLOATING_MARGIN_Y).unwrap_or(8),
            module_gap: BAR_MODULE_GAP_DEFAULT,
            padding_x: BAR_PADDING_X_DEFAULT,
            rail_width: u16::try_from(BAR_RAIL_WIDTH_PX).unwrap_or(52),
            compact_width_pct: BAR_COMPACT_WIDTH_PCT_DEFAULT,
            show_date: true,
            rail_compact: false,
            show_privacy_indicators: true,
            show_mic_indicator: true,
            show_cam_indicator: true,
            appearance_mode: super::BarAppearanceMode::Edge,
            separator_style: super::BarSeparatorStyle::Line,
            visibility: super::BarVisibilityMode::Always,
            workspace_style: super::BarWorkspaceStyle::Numbers,
            show_meters: false,
            meter_length_ch: super::BAR_METER_LENGTH_DEFAULT,
            show_labels: true,
            launcher_label: super::default_launcher_label(),
            vertical_padding_px: super::BAR_VERTICAL_PADDING_DEFAULT_PX,
            edge_gap_px: super::BAR_EDGE_GAP_DEFAULT_PX,
            top: vec![
                BarModule::Workspaces,
                BarModule::Apps,
                BarModule::Clock,
                BarModule::Battery,
                BarModule::Tray,
                BarModule::PowerProfile,
                BarModule::Power,
            ],
            bottom: vec![BarModule::Launcher, BarModule::Metrics, BarModule::Volume],
            top_zones: super::BarZoneConfig::default(),
            bottom_zones: super::BarZoneConfig::default(),
            rail_zones: super::BarZoneConfig::default(),
            pinned_apps: Vec::new(),
            layout_presets: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Config, ConfigError};
    use super::{BAR_MODULES_MAX, BarModule};

    #[test]
    fn bars_range_boundaries_and_module_length_cap() {
        for bad in [
            "[bars]\nmargin_x = 241\n",
            "[bars]\nmargin_y = 49\n",
            "[bars]\nmodule_gap = 25\n",
            "[bars]\npadding_x = 1\n",
            "[bars]\npadding_x = 21\n",
            "[bars]\nrail_width = 39\n",
            "[bars]\nrail_width = 85\n",
            "[bars]\ncompact_width_pct = 39\n",
            "[bars]\ncompact_width_pct = 101\n",
            "[bars]\nborder_width = 0\n",
            "[bars]\nborder_width = 4\n",
        ] {
            assert!(
                matches!(
                    Config::from_toml_str(bad),
                    Err(ConfigError::OutOfRange { .. })
                ),
                "expected OutOfRange for:\n{bad}"
            );
        }

        let mut cfg = Config::default();
        cfg.bars.top = vec![BarModule::Clock; BAR_MODULES_MAX + 1];
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::OutOfRange {
                field: "bars.top",
                ..
            })
        ));

        cfg.bars.top.pop();
        assert!(cfg.validate().is_ok());

        cfg.bars.bottom = vec![BarModule::Volume; BAR_MODULES_MAX + 1];
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::OutOfRange {
                field: "bars.bottom",
                ..
            })
        ));
    }

    #[test]
    fn switch_layout_saves_restores_and_roundtrips_presets() {
        use super::{BAR_PINNED_APPS_MAX, BarLayout};

        let mut cfg = Config::default();
        cfg.bars.height = 30;
        cfg.bars.accent_border = true;
        cfg.bars.top = vec![
            BarModule::Workspaces,
            BarModule::PinnedApps,
            BarModule::Clock,
        ];

        // Switching to Floating saves Edge and loads curated Floating preset.
        cfg.bars.switch_layout(BarLayout::Floating);
        assert_eq!(cfg.bars.layout, BarLayout::Floating);
        assert_eq!(cfg.bars.margin_x, 12);
        assert!(cfg.bars.layout_presets.contains_key(&BarLayout::Edge));

        // Customize Floating, then switch to TopOnly and back to Edge & Floating.
        cfg.bars.margin_x = 24;
        cfg.bars.switch_layout(BarLayout::TopOnly);
        assert_eq!(cfg.bars.layout, BarLayout::TopOnly);
        assert!(cfg.bars.top.contains(&BarModule::Metrics));

        cfg.bars.switch_layout(BarLayout::Edge);
        assert_eq!(cfg.bars.height, 30);
        assert!(cfg.bars.accent_border);
        assert!(cfg.bars.top.contains(&BarModule::PinnedApps));

        cfg.bars.switch_layout(BarLayout::Floating);
        assert_eq!(cfg.bars.margin_x, 24);

        // TOML roundtrip preserves layout_presets and pinned_apps.
        cfg.bars.pinned_apps = vec!["firefox.desktop".to_owned(), "alacritty".to_owned()];
        let serialized = toml::to_string_pretty(&cfg).expect("serialize");
        let parsed = Config::from_toml_str(&serialized).expect("parse");
        assert_eq!(parsed.bars, cfg.bars);

        // Exceeding pinned_apps cap is rejected.
        cfg.bars.pinned_apps = vec!["app".to_owned(); BAR_PINNED_APPS_MAX + 1];
        assert!(matches!(
            cfg.validate(),
            Err(ConfigError::OutOfRange {
                field: "bars.pinned_apps",
                ..
            })
        ));
    }

    #[test]
    fn centered_compact_save_and_reload_persists_layout_and_preset() {
        use super::super::{BarTarget, BarZoneConfig};
        use super::{BarLayout, BarStyle};
        use std::time::{SystemTime, UNIX_EPOCH};

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "evoker-bars-persist-{}-{nanos}",
            std::process::id()
        ));
        let cfg_path = dir.join("config.toml");

        let mut cfg = Config::default();
        cfg.bars.switch_layout(BarLayout::Compact);
        cfg.bars.style = BarStyle::Modern;
        cfg.bars.height = 24;
        cfg.bars.margin_x = 16;
        cfg.bars.margin_y = 0;
        cfg.bars.module_gap = 2;
        cfg.bars.compact_width_pct = 77;
        cfg.bars.accent_border = false;
        cfg.bars.set_zones(
            BarTarget::Bottom,
            BarZoneConfig {
                left: vec![BarModule::Metrics],
                center: vec![BarModule::Launcher],
                right: vec![BarModule::Volume],
            },
        );
        cfg.bars.sync_active_layout_preset();

        cfg.save_atomic(&cfg_path).expect("save_atomic");
        let mut reloaded = Config::from_file(&cfg_path).expect("reload from disk");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(reloaded.bars.layout, BarLayout::Compact);
        assert_eq!(reloaded.bars.style, BarStyle::Modern);
        assert_eq!(reloaded.bars.height, 24);
        assert_eq!(reloaded.bars.margin_x, 16);
        assert_eq!(reloaded.bars.margin_y, 0);
        assert_eq!(reloaded.bars.compact_width_pct, 77);
        assert_eq!(
            reloaded.bars.layout_presets.get(&BarLayout::Compact),
            Some(&reloaded.bars.snapshot_preset())
        );

        // Switching away and back to Compact must restore the exact saved preset.
        reloaded.bars.switch_layout(BarLayout::Floating);
        reloaded.bars.switch_layout(BarLayout::Compact);
        assert_eq!(reloaded.bars.layout, BarLayout::Compact);
        assert_eq!(reloaded.bars.height, 24);
        assert_eq!(reloaded.bars.compact_width_pct, 77);
        assert_eq!(reloaded.bars.bottom_zones.center, vec![BarModule::Launcher]);
    }
}
