//! TUI chrome appearance configuration (`[tui]` in `config.toml`).
//!
//! Defaults preserve Evoker's existing crisp `1 px` sharp borders (`thin`) and
//! uppercase `[ BRACKETS ]` titles so legacy configs without `[tui]` behave identically.

use serde::{Deserialize, Serialize};

use super::ConfigError;

/// Maximum allowed gap between adjacent TUI panels in character cells.
pub const TUI_PANEL_GAP_CH_MAX: u8 = 4;
/// Default gap between adjacent TUI panels in character cells.
pub const TUI_PANEL_GAP_CH_DEFAULT: u8 = 0;

/// Border stroke style for TUI panels, popups, and widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuiFrameStyle {
    Rounded,
    #[default]
    Thin,
    Thick,
    Double,
    Dashed,
    Ascii,
    Block,
    None,
}

impl TuiFrameStyle {
    /// Ordered list of all supported frame styles.
    pub const ALL: [Self; 8] = [
        Self::Rounded,
        Self::Thin,
        Self::Thick,
        Self::Double,
        Self::Dashed,
        Self::Ascii,
        Self::Block,
        Self::None,
    ];
}

/// Title decoration style embedded in the top border of a TUI panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuiTitleStyle {
    Inline,
    Tab,
    #[default]
    Brackets,
    Inverted,
    Plain,
}

impl TuiTitleStyle {
    /// Ordered list of all supported title styles.
    pub const ALL: [Self; 5] = [
        Self::Inline,
        Self::Tab,
        Self::Brackets,
        Self::Inverted,
        Self::Plain,
    ];
}

/// Horizontal alignment for the primary title along the top border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuiTitleAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TuiTitleAlign {
    /// Ordered list of all supported title alignments.
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
}

/// Letter-case transformation applied to TUI panel titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TuiTitleCase {
    Lower,
    #[default]
    Upper,
    Title,
}

impl TuiTitleCase {
    /// Ordered list of all supported title case transforms.
    pub const ALL: [Self; 3] = [Self::Lower, Self::Upper, Self::Title];
}

/// Visual density style for `evoker:settings` and associated modals (`[ THEMED APPS ]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsStyle {
    #[default]
    Clean,
    Boxed,
}

impl SettingsStyle {
    /// Ordered list of supported Settings UI styles.
    pub const ALL: [Self; 2] = [Self::Clean, Self::Boxed];
}

/// `[tui]` configuration section controlling panel frames, titles, spacing, and settings density.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TuiConfig {
    pub frame_style: TuiFrameStyle,
    pub title_style: TuiTitleStyle,
    pub title_align: TuiTitleAlign,
    pub title_case: TuiTitleCase,
    pub panel_gap_ch: u8,
    pub settings_style: SettingsStyle,
}

impl Default for TuiConfig {
    fn default() -> Self {
        Self {
            frame_style: TuiFrameStyle::Thin,
            title_style: TuiTitleStyle::Brackets,
            title_align: TuiTitleAlign::Left,
            title_case: TuiTitleCase::Upper,
            panel_gap_ch: TUI_PANEL_GAP_CH_DEFAULT,
            settings_style: SettingsStyle::Clean,
        }
    }
}

impl TuiConfig {
    /// Validates `[tui]` numeric invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.panel_gap_ch > TUI_PANEL_GAP_CH_MAX {
            return Err(ConfigError::OutOfRange {
                field: "tui.panel_gap_ch",
                value: u64::from(self.panel_gap_ch),
                min: 0,
                max: u64::from(TUI_PANEL_GAP_CH_MAX),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, ConfigError};

    #[test]
    fn tui_defaults_preserve_legacy_evoker_chrome() {
        let cfg = Config::default();
        assert_eq!(cfg.tui.frame_style, TuiFrameStyle::Thin);
        assert_eq!(cfg.tui.title_style, TuiTitleStyle::Brackets);
        assert_eq!(cfg.tui.title_align, TuiTitleAlign::Left);
        assert_eq!(cfg.tui.title_case, TuiTitleCase::Upper);
        assert_eq!(cfg.tui.panel_gap_ch, 0);
        assert_eq!(cfg.tui.settings_style, SettingsStyle::Clean);
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn legacy_config_without_tui_section_parses_with_defaults() {
        let legacy_toml = r#"
[general]
font_size = 12
"#;
        let cfg = Config::from_toml_str(legacy_toml).expect("legacy config must remain valid");
        assert_eq!(cfg.tui, TuiConfig::default());
    }

    #[test]
    fn tui_config_roundtrips_all_variants() {
        for &frame in &TuiFrameStyle::ALL {
            for &title in &TuiTitleStyle::ALL {
                let cfg = Config {
                    tui: TuiConfig {
                        frame_style: frame,
                        title_style: title,
                        title_align: TuiTitleAlign::Center,
                        title_case: TuiTitleCase::Title,
                        panel_gap_ch: 2,
                        settings_style: SettingsStyle::Boxed,
                    },
                    ..Config::default()
                };
                let serialized = toml::to_string_pretty(&cfg).expect("serialize config");
                let parsed = Config::from_toml_str(&serialized).expect("parse serialized config");
                assert_eq!(parsed.tui, cfg.tui);
            }
        }
    }

    #[test]
    fn tui_config_rejects_panel_gap_out_of_range() {
        let bad = "[tui]\npanel_gap_ch = 5\n";
        let err = Config::from_toml_str(bad).expect_err("panel_gap_ch > 4 must fail");
        assert!(
            matches!(
                err,
                ConfigError::OutOfRange {
                    field: "tui.panel_gap_ch",
                    value: 5,
                    min: 0,
                    max: 4,
                }
            ),
            "unexpected error: {err:?}"
        );
    }

    #[test]
    fn tui_config_rejects_unknown_fields_and_invalid_enum() {
        assert!(Config::from_toml_str("[tui]\nunknown_key = 1\n").is_err());
        assert!(Config::from_toml_str("[tui]\nframe_style = \"neon\"\n").is_err());
    }
}
