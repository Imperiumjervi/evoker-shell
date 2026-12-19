//! Opaque TUI geometry constants and component state color resolution.

use crate::palette::{Palette, Rgb, WCAG_AA_TEXT_RATIO, WCAG_AA_UI_RATIO, ensure_contrast_against};

/// Corner radius for all Etapa 1 surfaces (`r = 0`, sharp TUI boxes).
pub const CORNER_RADIUS_PX: u16 = 0;

/// Solid border stroke width in logical pixels (`1 px`, snapped to physical pixels in render).
pub const BORDER_WIDTH_PX: u16 = 1;

/// Left accent indicator bar width for focused list items (`3 px`).
pub const LIST_FOCUS_BAR_PX: u16 = 3;

/// Default height of the top and bottom bars (`28 px`).
pub const BAR_HEIGHT_DEFAULT_PX: u16 = 28;

/// Interactive visual states for TUI components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentState {
    Normal,
    Hover,
    Focus,
    Error,
    Disabled,
}

/// Resolved opaque colors for a TUI component in a given [`ComponentState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateColors {
    pub bg: Rgb,
    pub border: Rgb,
    pub fg: Rgb,
    /// Optional `3 px` left accent bar color (present in [`ComponentState::Focus`]).
    pub focus_bar: Option<Rgb>,
}

/// Resolved TUI theme backed by a [`Palette`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    palette: Palette,
}

impl Theme {
    /// Creates a TUI theme from an opaque palette.
    #[must_use]
    pub const fn from_palette(palette: Palette) -> Self {
        Self { palette }
    }

    /// Returns the underlying palette.
    #[must_use]
    pub const fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Resolves opaque component colors for `state` following Section 3.3 conventions.
    #[must_use]
    pub fn state_colors(&self, state: ComponentState) -> StateColors {
        resolve_state_colors(&self.palette, state)
    }
}

/// Resolves opaque colors for `state` directly from `palette`.
#[must_use]
pub fn resolve_state_colors(palette: &Palette, state: ComponentState) -> StateColors {
    match state {
        ComponentState::Normal => StateColors {
            bg: palette.bg,
            border: palette.border,
            fg: palette.fg,
            focus_bar: None,
        },
        ComponentState::Hover => StateColors {
            bg: palette.surface,
            border: palette.border.lerp(palette.accent1, 0.35),
            fg: palette.fg,
            focus_bar: None,
        },
        ComponentState::Focus => StateColors {
            bg: palette.surface,
            border: palette.accent1,
            fg: palette.fg,
            focus_bar: Some(palette.accent1),
        },
        ComponentState::Error => {
            let prefer_lighter = !palette.is_light();
            let seed = if prefer_lighter {
                Rgb::new(0xE5, 0x53, 0x4B)
            } else {
                Rgb::new(0xB4, 0x23, 0x18)
            };
            let bg = palette.bg;
            let border =
                ensure_contrast_against(seed, &[bg], WCAG_AA_UI_RATIO + 0.1, prefer_lighter);
            let fg = ensure_contrast_against(seed, &[bg], WCAG_AA_TEXT_RATIO + 0.1, prefer_lighter);
            StateColors {
                bg,
                border,
                fg,
                focus_bar: None,
            }
        }
        ComponentState::Disabled => StateColors {
            bg: palette.bg,
            border: palette.border,
            fg: palette.muted,
            focus_bar: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BAR_HEIGHT_DEFAULT_PX, BORDER_WIDTH_PX, CORNER_RADIUS_PX, ComponentState,
        LIST_FOCUS_BAR_PX, Theme,
    };
    use crate::palette::{Palette, PaletteError, Rgb, WCAG_AA_TEXT_RATIO, WCAG_AA_UI_RATIO};

    #[test]
    fn geometry_constants_match_etapa1_contract() {
        assert_eq!(CORNER_RADIUS_PX, 0);
        assert_eq!(BORDER_WIDTH_PX, 1);
        assert_eq!(LIST_FOCUS_BAR_PX, 3);
        assert_eq!(BAR_HEIGHT_DEFAULT_PX, 28);
    }

    #[test]
    fn state_colors_follow_visual_conventions_and_error_is_readable() -> Result<(), PaletteError> {
        let dark = Palette::from_rgb_buffer(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], 2, 2)?;
        let light = Palette::from_rgb_buffer(
            &[255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255],
            2,
            2,
        )?;

        for palette in [dark, light] {
            let theme = Theme::from_palette(palette);

            let normal = theme.state_colors(ComponentState::Normal);
            assert_eq!(normal.bg, palette.bg);
            assert_eq!(normal.fg, palette.fg);
            assert_eq!(normal.focus_bar, None);

            let hover = theme.state_colors(ComponentState::Hover);
            assert_eq!(hover.bg, palette.surface);
            assert_eq!(hover.focus_bar, None);

            let focus = theme.state_colors(ComponentState::Focus);
            assert_eq!(focus.border, palette.accent1);
            assert_eq!(focus.focus_bar, Some(palette.accent1));

            let disabled = theme.state_colors(ComponentState::Disabled);
            assert_eq!(disabled.fg, palette.muted);
            assert_eq!(disabled.focus_bar, None);

            let error = theme.state_colors(ComponentState::Error);
            assert!(error.fg.contrast_ratio(error.bg) >= WCAG_AA_TEXT_RATIO);
            assert!(error.border.contrast_ratio(error.bg) >= WCAG_AA_UI_RATIO);
            assert_ne!(error.fg, Rgb::new(0, 0, 0));
        }

        Ok(())
    }
}
