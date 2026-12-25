//! Bar layout presets and geometry constants (`[bars]` section of `config.toml`).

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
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

/// Visual chrome style for top and bottom bars (`classic` = boxed TUI chips, `modern` = boceto flush + thin separators).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    #[default]
    Classic,
    Modern,
}

/// Supported bar modules in Etapa 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarModule {
    Workspaces,
    Apps,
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
    pub top: Vec<BarModule>,
    pub bottom: Vec<BarModule>,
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
}
