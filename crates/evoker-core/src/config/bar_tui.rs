//! TUI chrome, separator, visibility, workspace, and meter configuration types for `[bars]`.

use serde::{Deserialize, Serialize};

use super::ConfigError;

/// Minimum gauge/meter length in character cells (`bars.meter_length_ch`).
pub const BAR_METER_LENGTH_MIN: u8 = 3;
/// Maximum gauge/meter length in character cells (`bars.meter_length_ch`).
pub const BAR_METER_LENGTH_MAX: u8 = 16;
/// Default gauge/meter length in character cells (`bars.meter_length_ch`).
pub const BAR_METER_LENGTH_DEFAULT: u8 = 5;

/// Default customizable launcher chip label (`bars.launcher_label`).
pub const BAR_LAUNCHER_LABEL_DEFAULT: &str = "evoker";
/// Maximum Unicode scalar characters for `bars.launcher_label`.
pub const BAR_LAUNCHER_LABEL_MAX_CHARS: usize = 32;

/// Maximum vertical inner padding in logical pixels (`bars.vertical_padding_px`).
pub const BAR_VERTICAL_PADDING_MAX_PX: u8 = 16;
/// Default vertical inner padding in logical pixels (`bars.vertical_padding_px`).
pub const BAR_VERTICAL_PADDING_DEFAULT_PX: u8 = 4;

/// Maximum outer edge gap in logical pixels (`bars.edge_gap_px`).
pub const BAR_EDGE_GAP_MAX_PX: u8 = 40;
/// Default outer edge gap in logical pixels (`bars.edge_gap_px`).
pub const BAR_EDGE_GAP_DEFAULT_PX: u8 = 8;

/// Visual container mode for bars (`bars.appearance_mode` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarAppearanceMode {
    /// Full-edge strip anchored flush to the screen edge with a single inner divider line.
    #[default]
    Edge,
    /// Floating framed bar using `[tui].frame_style` and outer `edge_gap_px`.
    Floating,
    /// Separate per-module framed islands with transparent (`alpha = 0`) gaps on one `wl_shm` surface.
    Islands,
}

impl BarAppearanceMode {
    pub const ALL: [Self; 3] = [Self::Edge, Self::Floating, Self::Islands];
}

/// Visual separator between bar module groups (`bars.separator_style` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarSeparatorStyle {
    /// Thin vertical line (`|`).
    #[default]
    Line,
    /// Empty spacing between module groups.
    Space,
    /// Forward slash (`/`).
    Slash,
    /// Middle dot (`·`).
    Dot,
    /// Square brackets wrapping each module group (`[ ][ ]`).
    Brackets,
    /// Geometric powerline chevrons pointing toward the center (drawn in CPU BGRA, no Nerd Font).
    Segments,
}

impl BarSeparatorStyle {
    pub const ALL: [Self; 6] = [
        Self::Line,
        Self::Space,
        Self::Slash,
        Self::Dot,
        Self::Brackets,
        Self::Segments,
    ];
}

/// Dynamic visibility policy for bars (`bars.visibility` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarVisibilityMode {
    /// Always visible (reserves `exclusive_zone` when shown).
    #[default]
    Always,
    /// Visible only when the active Niri workspace on that output has no windows.
    EmptyWorkspace,
    /// Collapsed to an invisible `2 px` edge sensor strip until pointer hover reveals the bar.
    OnHover,
}

impl BarVisibilityMode {
    pub const ALL: [Self; 3] = [Self::Always, Self::EmptyWorkspace, Self::OnHover];
}

/// Workspace chip rendering style (`bars.workspace_style` in `config.toml`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarWorkspaceStyle {
    /// Numeric workspace indices (`1 2 3`).
    #[default]
    Numbers,
    /// Workspace names (`web dev`), falling back to index when unnamed.
    Names,
    /// Compact horizontal pill/dot indicators.
    Dots,
}

impl BarWorkspaceStyle {
    pub const ALL: [Self; 3] = [Self::Numbers, Self::Names, Self::Dots];
}

pub(crate) fn default_launcher_label() -> String {
    BAR_LAUNCHER_LABEL_DEFAULT.to_owned()
}

/// Validates the TUI bar fields shared between `[bars]` and `[bars.layout_presets.*]`.
pub(crate) fn validate_bar_tui_fields(
    meter_length_ch: u8,
    launcher_label: &str,
    vertical_padding_px: u8,
    edge_gap_px: u8,
    is_preset: bool,
) -> Result<(), ConfigError> {
    if !(BAR_METER_LENGTH_MIN..=BAR_METER_LENGTH_MAX).contains(&meter_length_ch) {
        return Err(ConfigError::OutOfRange {
            field: if is_preset {
                "bars.layout_presets.meter_length_ch"
            } else {
                "bars.meter_length_ch"
            },
            value: u64::from(meter_length_ch),
            min: u64::from(BAR_METER_LENGTH_MIN),
            max: u64::from(BAR_METER_LENGTH_MAX),
        });
    }
    if vertical_padding_px > BAR_VERTICAL_PADDING_MAX_PX {
        return Err(ConfigError::OutOfRange {
            field: if is_preset {
                "bars.layout_presets.vertical_padding_px"
            } else {
                "bars.vertical_padding_px"
            },
            value: u64::from(vertical_padding_px),
            min: 0,
            max: u64::from(BAR_VERTICAL_PADDING_MAX_PX),
        });
    }
    if edge_gap_px > BAR_EDGE_GAP_MAX_PX {
        return Err(ConfigError::OutOfRange {
            field: if is_preset {
                "bars.layout_presets.edge_gap_px"
            } else {
                "bars.edge_gap_px"
            },
            value: u64::from(edge_gap_px),
            min: 0,
            max: u64::from(BAR_EDGE_GAP_MAX_PX),
        });
    }
    let label_field = if is_preset {
        "bars.layout_presets.launcher_label"
    } else {
        "bars.launcher_label"
    };
    if launcher_label.trim().is_empty() {
        return Err(ConfigError::InvalidField {
            field: label_field,
            reason: "must not be empty",
        });
    }
    if launcher_label.chars().any(char::is_control) {
        return Err(ConfigError::InvalidField {
            field: label_field,
            reason: "must not contain control characters",
        });
    }
    if launcher_label.chars().count() > BAR_LAUNCHER_LABEL_MAX_CHARS {
        return Err(ConfigError::OutOfRange {
            field: label_field,
            value: u64::try_from(launcher_label.chars().count()).unwrap_or(u64::MAX),
            min: 1,
            max: u64::try_from(BAR_LAUNCHER_LABEL_MAX_CHARS).unwrap_or(u64::MAX),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{BarLayout, Config, ConfigError};
    use super::*;

    #[test]
    fn legacy_bars_toml_deserializes_with_defaults() {
        let legacy = r#"
[bars]
height = 28
layout = "floating"
style = "modern"
"#;
        let cfg = Config::from_toml_str(legacy).expect("legacy config must parse");
        assert_eq!(cfg.bars.appearance_mode, BarAppearanceMode::Edge);
        assert_eq!(cfg.bars.separator_style, BarSeparatorStyle::Line);
        assert_eq!(cfg.bars.visibility, BarVisibilityMode::Always);
        assert_eq!(cfg.bars.workspace_style, BarWorkspaceStyle::Numbers);
        assert!(!cfg.bars.show_meters);
        assert_eq!(cfg.bars.meter_length_ch, BAR_METER_LENGTH_DEFAULT);
        assert!(cfg.bars.show_labels);
        assert_eq!(cfg.bars.launcher_label, BAR_LAUNCHER_LABEL_DEFAULT);
        assert_eq!(
            cfg.bars.vertical_padding_px,
            BAR_VERTICAL_PADDING_DEFAULT_PX
        );
        assert_eq!(cfg.bars.edge_gap_px, BAR_EDGE_GAP_DEFAULT_PX);
    }

    #[test]
    fn new_bars_tui_fields_roundtrip_and_persist_in_presets() {
        let mut cfg = Config::default();
        cfg.bars.appearance_mode = BarAppearanceMode::Islands;
        cfg.bars.separator_style = BarSeparatorStyle::Segments;
        cfg.bars.visibility = BarVisibilityMode::OnHover;
        cfg.bars.workspace_style = BarWorkspaceStyle::Dots;
        cfg.bars.show_meters = true;
        cfg.bars.meter_length_ch = 10;
        cfg.bars.show_labels = false;
        cfg.bars.launcher_label = "arch".to_owned();
        cfg.bars.vertical_padding_px = 6;
        cfg.bars.edge_gap_px = 12;
        cfg.bars.sync_active_layout_preset();

        let toml_str = toml::to_string_pretty(&cfg).expect("serialize");
        let mut parsed = Config::from_toml_str(&toml_str).expect("parse");
        assert_eq!(parsed.bars, cfg.bars);

        // Switching layout away and back preserves all new TUI bar fields.
        parsed.bars.switch_layout(BarLayout::Floating);
        parsed.bars.switch_layout(BarLayout::Edge);
        assert_eq!(parsed.bars.appearance_mode, BarAppearanceMode::Islands);
        assert_eq!(parsed.bars.separator_style, BarSeparatorStyle::Segments);
        assert_eq!(parsed.bars.visibility, BarVisibilityMode::OnHover);
        assert_eq!(parsed.bars.workspace_style, BarWorkspaceStyle::Dots);
        assert!(parsed.bars.show_meters);
        assert_eq!(parsed.bars.meter_length_ch, 10);
        assert!(!parsed.bars.show_labels);
        assert_eq!(parsed.bars.launcher_label, "arch");
        assert_eq!(parsed.bars.vertical_padding_px, 6);
        assert_eq!(parsed.bars.edge_gap_px, 12);
    }

    #[test]
    fn new_bars_tui_fields_validate_ranges_and_labels() {
        for bad in [
            "[bars]\nmeter_length_ch = 2\n",
            "[bars]\nmeter_length_ch = 17\n",
            "[bars]\nvertical_padding_px = 17\n",
            "[bars]\nedge_gap_px = 41\n",
        ] {
            assert!(
                matches!(
                    Config::from_toml_str(bad),
                    Err(ConfigError::OutOfRange { .. })
                ),
                "expected OutOfRange for:\n{bad}"
            );
        }

        for bad in [
            "[bars]\nlauncher_label = \"   \"\n",
            "[bars]\nlauncher_label = \"bad\\nlabel\"\n",
        ] {
            assert!(
                matches!(
                    Config::from_toml_str(bad),
                    Err(ConfigError::InvalidField { .. })
                ),
                "expected InvalidField for:\n{bad}"
            );
        }

        let too_long = format!("[bars]\nlauncher_label = \"{}\"\n", "x".repeat(33));
        assert!(matches!(
            Config::from_toml_str(&too_long),
            Err(ConfigError::OutOfRange {
                field: "bars.launcher_label",
                ..
            })
        ));
    }
}
