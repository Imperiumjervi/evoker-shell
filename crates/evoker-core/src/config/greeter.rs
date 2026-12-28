//! `[greeter]` TUI startup greeter configuration and strict validation.

use serde::{Deserialize, Serialize};

use super::ConfigError;

/// Minimum allowed greeter animation frame rate in FPS.
pub const GREETER_FPS_MIN: u8 = 4;
/// Maximum allowed greeter animation frame rate in FPS.
pub const GREETER_FPS_MAX: u8 = 20;
/// Default greeter animation frame rate in FPS.
pub const GREETER_FPS_DEFAULT: u8 = 10;

/// Default greeter auto-dismiss duration in milliseconds (`0` = continuous until key/click).
pub const GREETER_DURATION_DEFAULT_MS: u32 = 4000;
/// Maximum allowed greeter auto-dismiss duration in milliseconds (`60 s`).
pub const GREETER_DURATION_MAX_MS: u32 = 60_000;
/// Step size in milliseconds for greeter duration controls in `evoker:settings`.
pub const GREETER_DURATION_STEP_MS: u32 = 500;

/// Animation mode for the TUI greeter background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreeterStyle {
    #[default]
    Pacman,
    Snake,
    Minimal,
}

impl GreeterStyle {
    #[must_use]
    pub const fn cycle(self, dir: i32) -> Self {
        const ALL: [GreeterStyle; 3] = [
            GreeterStyle::Pacman,
            GreeterStyle::Snake,
            GreeterStyle::Minimal,
        ];
        let idx = match self {
            Self::Pacman => 0,
            Self::Snake => 1,
            Self::Minimal => 2,
        };
        let next = if dir >= 0 {
            (idx + 1) % ALL.len()
        } else {
            (idx + ALL.len() - 1) % ALL.len()
        };
        ALL[next]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pacman => "pacman",
            Self::Snake => "snake",
            Self::Minimal => "minimal",
        }
    }
}

/// Border frame style for the central welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreeterFrameStyle {
    #[default]
    Double,
    Thin,
    Dashed,
    Ascii,
}

impl GreeterFrameStyle {
    #[must_use]
    pub const fn cycle(self, dir: i32) -> Self {
        const ALL: [GreeterFrameStyle; 4] = [
            GreeterFrameStyle::Double,
            GreeterFrameStyle::Thin,
            GreeterFrameStyle::Dashed,
            GreeterFrameStyle::Ascii,
        ];
        let idx = match self {
            Self::Double => 0,
            Self::Thin => 1,
            Self::Dashed => 2,
            Self::Ascii => 3,
        };
        let next = if dir >= 0 {
            (idx + 1) % ALL.len()
        } else {
            (idx + ALL.len() - 1) % ALL.len()
        };
        ALL[next]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Double => "double",
            Self::Thin => "thin",
            Self::Dashed => "dashed",
            Self::Ascii => "ascii",
        }
    }
}

/// Top-border title style for the central welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreeterTitleStyle {
    #[default]
    Brackets,
    Inline,
    Inverted,
    Tab,
}

impl GreeterTitleStyle {
    #[must_use]
    pub const fn cycle(self, dir: i32) -> Self {
        const ALL: [GreeterTitleStyle; 4] = [
            GreeterTitleStyle::Brackets,
            GreeterTitleStyle::Inline,
            GreeterTitleStyle::Inverted,
            GreeterTitleStyle::Tab,
        ];
        let idx = match self {
            Self::Brackets => 0,
            Self::Inline => 1,
            Self::Inverted => 2,
            Self::Tab => 3,
        };
        let next = if dir >= 0 {
            (idx + 1) % ALL.len()
        } else {
            (idx + ALL.len() - 1) % ALL.len()
        };
        ALL[next]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Brackets => "brackets",
            Self::Inline => "inline",
            Self::Inverted => "inverted",
            Self::Tab => "tab",
        }
    }
}

/// Glyph rendering mode for corridor entities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreeterGlyphMode {
    #[default]
    Unicode,
    Ascii,
}

impl GreeterGlyphMode {
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Unicode => Self::Ascii,
            Self::Ascii => Self::Unicode,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unicode => "unicode",
            Self::Ascii => "ascii",
        }
    }
}

/// Procedural corridor density around the central welcome card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GreeterDensity {
    Low,
    #[default]
    Medium,
    High,
}

impl GreeterDensity {
    #[must_use]
    pub const fn cycle(self, dir: i32) -> Self {
        const ALL: [GreeterDensity; 3] = [
            GreeterDensity::Low,
            GreeterDensity::Medium,
            GreeterDensity::High,
        ];
        let idx = match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::High => 2,
        };
        let next = if dir >= 0 {
            (idx + 1) % ALL.len()
        } else {
            (idx + ALL.len() - 1) % ALL.len()
        };
        ALL[next]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// `[greeter]` configuration section (enabled by default, 100 % backwards-compatible).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GreeterConfig {
    pub enabled: bool,
    pub style: GreeterStyle,
    pub frame_style: GreeterFrameStyle,
    pub title_style: GreeterTitleStyle,
    pub glyph_mode: GreeterGlyphMode,
    pub fps: u8,
    pub density: GreeterDensity,
    pub duration_ms: u32,
    pub show_system_info: bool,
}

impl Default for GreeterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: GreeterStyle::default(),
            frame_style: GreeterFrameStyle::default(),
            title_style: GreeterTitleStyle::default(),
            glyph_mode: GreeterGlyphMode::default(),
            fps: GREETER_FPS_DEFAULT,
            density: GreeterDensity::default(),
            duration_ms: GREETER_DURATION_DEFAULT_MS,
            show_system_info: true,
        }
    }
}

impl GreeterConfig {
    /// Validates `[greeter]` numeric invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(GREETER_FPS_MIN..=GREETER_FPS_MAX).contains(&self.fps) {
            return Err(ConfigError::OutOfRange {
                field: "greeter.fps",
                value: u64::from(self.fps),
                min: u64::from(GREETER_FPS_MIN),
                max: u64::from(GREETER_FPS_MAX),
            });
        }
        if self.duration_ms > GREETER_DURATION_MAX_MS {
            return Err(ConfigError::OutOfRange {
                field: "greeter.duration_ms",
                value: u64::from(self.duration_ms),
                min: 0,
                max: u64::from(GREETER_DURATION_MAX_MS),
            });
        }
        Ok(())
    }
}
