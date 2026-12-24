//! Opt-in surface translucency and compositor blur settings (`[effects]` in `config.toml`).
//!
//! Defaults keep Evoker 100 % opaque (`opacity = 100`, `compositor_blur = false`) with zero
//! extra SHM cost or compositor blur rules until explicitly enabled by the user.

use serde::{Deserialize, Serialize};

/// Minimum allowed surface opacity percentage (`30%` keeps TUI chrome legible).
pub const EFFECTS_OPACITY_MIN_PCT: u8 = 30;
/// Maximum allowed surface opacity percentage (`100%` = completely opaque fast path).
pub const EFFECTS_OPACITY_MAX_PCT: u8 = 100;
/// Default opacity percentage (`100%` = fully opaque).
pub const EFFECTS_OPACITY_DEFAULT_PCT: u8 = 100;
/// Step size (%) for opacity controls in `evoker:settings`.
pub const EFFECTS_OPACITY_STEP_PCT: u8 = 5;

/// Minimum allowed Niri compositor blur grain noise percentage (`0` = `0.00`).
pub const EFFECTS_BLUR_NOISE_MIN_PCT: u8 = 0;
/// Maximum allowed Niri compositor blur grain noise percentage (`15` = `0.15`).
pub const EFFECTS_BLUR_NOISE_MAX_PCT: u8 = 15;
/// Default Niri compositor blur grain noise percentage (`2` = `0.02`).
pub const EFFECTS_BLUR_NOISE_DEFAULT_PCT: u8 = 2;

/// Minimum allowed Niri compositor blur saturation percentage (`100` = `1.00`).
pub const EFFECTS_BLUR_SATURATION_MIN_PCT: u16 = 100;
/// Maximum allowed Niri compositor blur saturation percentage (`200` = `2.00`).
pub const EFFECTS_BLUR_SATURATION_MAX_PCT: u16 = 200;
/// Default Niri compositor blur saturation percentage (`120` = `1.20`).
pub const EFFECTS_BLUR_SATURATION_DEFAULT_PCT: u16 = 120;
/// Step size (%) for blur saturation controls in `evoker:settings`.
pub const EFFECTS_BLUR_SATURATION_STEP_PCT: u16 = 5;

/// `[effects]` opt-in translucency and Niri compositor blur configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EffectsConfig {
    /// Opacity (`30..=100%`) for horizontal and vertical bars.
    pub bars_opacity: u8,
    /// Opacity (`30..=100%`) for launcher, quick panel, settings, gallery, popups, OSD and toasts.
    pub popups_opacity: u8,
    /// Opacity (`30..=100%`) for desktop TUI widgets (`Layer::Bottom`).
    pub widgets_opacity: u8,
    /// Keeps text, icons and high-contrast accents crisp while backgrounds stay translucent.
    pub preserve_text_opacity: bool,
    /// Generates `$XDG_CONFIG_HOME/evoker/niri-effects.kdl` with `layer-rule` blur for Niri.
    pub compositor_blur: bool,
    /// Enables Niri `xray true` inside `background-effect` (show wallpaper directly through windows).
    pub blur_xray: bool,
    /// Niri blur noise grain percentage (`0..=15`, written as `0.00..=0.15`).
    pub blur_noise_pct: u8,
    /// Niri blur saturation percentage (`100..=200`, written as `1.00..=2.00`).
    pub blur_saturation_pct: u16,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        Self {
            bars_opacity: EFFECTS_OPACITY_DEFAULT_PCT,
            popups_opacity: EFFECTS_OPACITY_DEFAULT_PCT,
            widgets_opacity: EFFECTS_OPACITY_DEFAULT_PCT,
            preserve_text_opacity: true,
            compositor_blur: false,
            blur_xray: false,
            blur_noise_pct: EFFECTS_BLUR_NOISE_DEFAULT_PCT,
            blur_saturation_pct: EFFECTS_BLUR_SATURATION_DEFAULT_PCT,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{Config, ConfigError};

    #[test]
    fn effects_defaults_are_opaque_and_opt_in() {
        let cfg = Config::default();
        assert_eq!(cfg.effects.bars_opacity, 100);
        assert_eq!(cfg.effects.popups_opacity, 100);
        assert_eq!(cfg.effects.widgets_opacity, 100);
        assert!(cfg.effects.preserve_text_opacity);
        assert!(!cfg.effects.compositor_blur);
        assert!(!cfg.effects.blur_xray);
        assert_eq!(cfg.effects.blur_noise_pct, 2);
        assert_eq!(cfg.effects.blur_saturation_pct, 120);
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn effects_parses_custom_and_rejects_out_of_range() {
        let toml = r#"
[effects]
bars_opacity = 80
popups_opacity = 85
widgets_opacity = 70
preserve_text_opacity = false
compositor_blur = true
blur_xray = true
blur_noise_pct = 5
blur_saturation_pct = 140
"#;
        let cfg = Config::from_toml_str(toml).expect("valid effects config");
        assert_eq!(cfg.effects.bars_opacity, 80);
        assert_eq!(cfg.effects.popups_opacity, 85);
        assert_eq!(cfg.effects.widgets_opacity, 70);
        assert!(!cfg.effects.preserve_text_opacity);
        assert!(cfg.effects.compositor_blur);
        assert!(cfg.effects.blur_xray);
        assert_eq!(cfg.effects.blur_noise_pct, 5);
        assert_eq!(cfg.effects.blur_saturation_pct, 140);

        for bad in [
            "[effects]\nbars_opacity = 20\n",
            "[effects]\npopups_opacity = 101\n",
            "[effects]\nwidgets_opacity = 0\n",
            "[effects]\nblur_noise_pct = 16\n",
            "[effects]\nblur_saturation_pct = 90\n",
            "[effects]\nblur_saturation_pct = 205\n",
        ] {
            let err = Config::from_toml_str(bad).expect_err("must reject out of range");
            assert!(matches!(err, ConfigError::OutOfRange { .. }), "{err:?}");
        }
    }
}
