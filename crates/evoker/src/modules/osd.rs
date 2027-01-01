//! Ephemeral unified OSD (`evoker:osd`) rendered as a 100 % opaque TUI overlay (`r = 0`, `1 px`
//! borders, zero keyboard focus, click-through) supporting Volume, Mute, Brightness, and Profile.

use std::time::{Duration, Instant};

use crate::render::Pixmap;
use evoker_core::ipc::PowerProfileKind;
use evoker_core::palette::{Palette, Rgb};
use evoker_core::theme::{ComponentState, LIST_FOCUS_BAR_PX, Theme};

use crate::render::{TextEngine, draw_text_in_band, fill_rect, stroke_rect_border};
use crate::wayland::output::ScaleFactor;

/// Logical width of `evoker:osd` in pixels.
pub const OSD_WIDTH: u32 = 300;

/// Logical height of `evoker:osd` in pixels (constant across all 4 variants to avoid resizes).
pub const OSD_HEIGHT: u32 = 72;

/// Default auto-hide timeout (`1500 ms`) before destroying the OSD surface and its `SlotPool`.
pub const OSD_AUTO_HIDE_DURATION: Duration = Duration::from_millis(1500);

/// Logical gap below the top bar (or top screen edge when the top bar is hidden).
pub const OSD_TOP_MARGIN_GAP: i32 = 12;

/// Number of TUI segments for continuous percentage bars (Volume, Mute, Brightness).
pub const OSD_BAR_SEGMENTS: usize = 20;

/// Number of TUI level blocks for `OSD · PERFIL`.
pub const OSD_PROFILE_SEGMENTS: usize = 3;

/// Maximum Unicode scalar characters rendered on the optional OSD subtitle line.
const OSD_SUBTITLE_MAX_CHARS: usize = 34;

/// Active payload rendered inside the single `evoker:osd` surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OsdContent {
    Volume {
        percent: u8,
        subtitle: Option<String>,
    },
    Mute {
        percent: Option<u8>,
        subtitle: Option<String>,
    },
    Brightness {
        percent: u8,
        device: Option<String>,
    },
    Profile {
        profile: PowerProfileKind,
    },
}

impl OsdContent {
    /// Header title matching the v3/v4 TUI sketches.
    #[must_use]
    pub const fn header_title(&self) -> &'static str {
        match self {
            Self::Volume { .. } => "OSD · VOLUMEN",
            Self::Mute { .. } => "OSD · SILENCIADO",
            Self::Brightness { .. } => "OSD · BRILLO",
            Self::Profile { .. } => "OSD · PERFIL",
        }
    }

    /// Right-aligned value text shown in the OSD header.
    #[must_use]
    pub fn value_label(&self) -> String {
        match self {
            Self::Volume { percent, .. } => format!("{percent}%"),
            Self::Mute { .. } => "MUTE".to_owned(),
            Self::Brightness { percent, .. } => format!("{}%", (*percent).min(100)),
            Self::Profile { profile } => match profile {
                PowerProfileKind::PowerSaver => "POWER-SAVER".to_owned(),
                PowerProfileKind::Balanced => "BALANCED".to_owned(),
                PowerProfileKind::Performance => "PERFORMANCE".to_owned(),
            },
        }
    }

    /// Optional subtitle shown beneath the segmented TUI bar.
    #[must_use]
    pub fn subtitle_text(&self) -> Option<String> {
        match self {
            Self::Volume { subtitle, .. } => clean_subtitle(subtitle.as_deref()),
            Self::Mute { percent, subtitle } => clean_subtitle(subtitle.as_deref())
                .or_else(|| percent.map(|pct| format!("AUDIO SILENCIADO ({pct}%)"))),
            Self::Brightness { device, .. } => clean_subtitle(device.as_deref()),
            Self::Profile { profile } => Some(
                match profile {
                    PowerProfileKind::PowerSaver => "NIVEL 1/3 · AHORRO",
                    PowerProfileKind::Balanced => "NIVEL 2/3 · EQUILIBRADO",
                    PowerProfileKind::Performance => "NIVEL 3/3 · RENDIMIENTO",
                }
                .to_owned(),
            ),
        }
    }

    /// Total number of bar segments for this variant.
    #[must_use]
    pub const fn segment_count(&self) -> usize {
        match self {
            Self::Profile { .. } => OSD_PROFILE_SEGMENTS,
            Self::Volume { .. } | Self::Mute { .. } | Self::Brightness { .. } => OSD_BAR_SEGMENTS,
        }
    }

    /// Number of filled segments in `0..=self.segment_count()`.
    #[must_use]
    pub fn filled_segments(&self) -> usize {
        let total = self.segment_count();
        match self {
            Self::Volume { percent, .. } | Self::Brightness { percent, .. } => {
                let clamped = usize::from((*percent).min(100));
                ((clamped * total) + 50) / 100
            }
            Self::Mute { .. } => 0,
            Self::Profile { profile } => match profile {
                PowerProfileKind::PowerSaver => 1,
                PowerProfileKind::Balanced => 2,
                PowerProfileKind::Performance => 3,
            },
        }
    }
}

/// Resolved opaque TUI color tokens for an [`OsdContent`] variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsdStyle {
    pub border: Rgb,
    pub accent: Rgb,
    pub title_fg: Rgb,
    pub value_fg: Rgb,
    pub fill_segment: Rgb,
    pub empty_segment: Rgb,
    pub subtitle_fg: Rgb,
}

impl OsdStyle {
    /// Resolves static, WCAG-consistent colors for `content` from `palette` (zero blinking).
    #[must_use]
    pub fn for_content(content: &OsdContent, palette: &Palette) -> Self {
        let error = Theme::from_palette(*palette).state_colors(ComponentState::Error);
        match content {
            OsdContent::Volume { .. } => Self {
                border: palette.border,
                accent: palette.accent1,
                title_fg: palette.muted,
                value_fg: palette.fg,
                fill_segment: palette.accent1,
                empty_segment: palette.surface,
                subtitle_fg: palette.muted,
            },
            OsdContent::Mute { .. } => Self {
                border: error.border,
                accent: error.border,
                title_fg: error.fg,
                value_fg: error.fg,
                fill_segment: error.border,
                empty_segment: palette.surface,
                subtitle_fg: palette.muted,
            },
            OsdContent::Brightness { .. } => Self {
                border: palette.border,
                accent: palette.accent2,
                title_fg: palette.muted,
                value_fg: palette.fg,
                fill_segment: palette.accent2,
                empty_segment: palette.surface,
                subtitle_fg: palette.muted,
            },
            OsdContent::Profile { profile } => {
                let (accent, value_fg) = match profile {
                    PowerProfileKind::PowerSaver => (palette.accent2, palette.accent2),
                    PowerProfileKind::Balanced => (palette.accent1, palette.accent1),
                    PowerProfileKind::Performance => (error.border, error.fg),
                };
                Self {
                    border: palette.border,
                    accent,
                    title_fg: palette.muted,
                    value_fg,
                    fill_segment: accent,
                    empty_segment: palette.surface,
                    subtitle_fg: palette.muted,
                }
            }
        }
    }
}

/// Pure state & timer-replacement controller for the single active OSD overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsdState {
    content: OsdContent,
    generation: u64,
    expires_at: Instant,
}

impl OsdState {
    /// Starts a new OSD session (`generation = 1`) expiring after `ttl`.
    #[must_use]
    pub fn new(content: OsdContent, now: Instant, ttl: Duration) -> Self {
        Self {
            content,
            generation: 1,
            expires_at: now + ttl,
        }
    }

    /// Replaces the active content immediately, increments `generation`, and resets the timer.
    pub fn replace(&mut self, content: OsdContent, now: Instant, ttl: Duration) -> u64 {
        self.content = content;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.expires_at = now + ttl;
        self.generation
    }

    #[must_use]
    pub const fn content(&self) -> &OsdContent {
        &self.content
    }

    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns `true` when `now` has reached or passed `expires_at`.
    #[cfg(test)]
    #[must_use]
    pub fn is_expired(&self, now: Instant) -> bool {
        now >= self.expires_at
    }

    /// Returns `true` iff a timer callback tagged with `generation` matches the current session.
    #[must_use]
    pub const fn should_dismiss_for_generation(&self, generation: u64) -> bool {
        self.generation == generation
    }
}

/// Renders `evoker:osd` onto a 100 % opaque `Pixmap` (`r = 0`, `1 px` crisp borders).
#[allow(clippy::cast_precision_loss)]
pub fn draw_osd(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &OsdState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &evoker_core::config::TuiConfig,
) {
    let w = pixmap.width();
    let h = pixmap.height();
    if w == 0 || h == 0 {
        return;
    }

    let content = state.content();
    let style = OsdStyle::for_content(content, palette);
    let border_px = scale.border_width_px();

    let value_label = content.value_label();
    let title_bottom = crate::render::tui_chrome::paint_tui_panel(
        pixmap,
        text_engine,
        crate::render::tui_chrome::TuiRect::new(0, 0, w, h),
        content.header_title(),
        Some(value_label.as_str()),
        tui,
        border_px,
        crate::render::tui_chrome::TuiTitleColors {
            bg: palette.bg,
            border: style.border,
            primary_fg: style.title_fg,
            secondary_fg: style.value_fg,
        },
    );

    // 3 px vertical accent strip along the inner left edge below the title band.
    let accent_w = u32::try_from(scale.snap_px(f32::from(LIST_FOCUS_BAR_PX)).max(1)).unwrap_or(3);
    let accent_top = title_bottom.max(i32::try_from(border_px).unwrap_or(1));
    let inner_h = h
        .saturating_sub(u32::try_from(accent_top.max(0)).unwrap_or(0))
        .saturating_sub(border_px.saturating_add(2));
    if inner_h > 0 {
        let bx = i32::try_from(border_px).unwrap_or(1);
        fill_rect(pixmap, bx, accent_top, accent_w, inner_h, style.accent);
    }

    let pad_x = scale.snap_px(10.0).max(2);
    let left_x = i32::try_from(border_px.saturating_add(accent_w))
        .unwrap_or(4)
        .saturating_add(pad_x);
    let right_limit = i32::try_from(w.saturating_sub(border_px))
        .unwrap_or(0)
        .saturating_sub(pad_x);
    let inner_w = u32::try_from(right_limit.saturating_sub(left_x).max(0)).unwrap_or(0);
    if inner_w == 0 {
        return;
    }

    // Row 2: Segmented TUI bar inside a 1 px bordered `chip_bg` track.
    let gap_y = scale.snap_px(6.0).max(2);
    let bar_y = title_bottom.saturating_add(gap_y);
    let bar_h = u32::try_from(scale.snap_px(14.0).max(6)).unwrap_or(14);
    draw_segmented_bar(
        pixmap,
        left_x,
        bar_y,
        inner_w,
        bar_h,
        content.segment_count(),
        content.filled_segments(),
        palette,
        style,
        scale,
    );

    // Row 3: Optional subtitle (device name / muted info / profile hint).
    if let Some(subtitle) = content.subtitle_text() {
        let sub_y = bar_y
            .saturating_add(i32::try_from(bar_h).unwrap_or(14))
            .saturating_add(scale.snap_px(4.0).max(1));
        let bottom_limit = i32::try_from(h.saturating_sub(border_px)).unwrap_or(0);
        let avail_h = u32::try_from(bottom_limit.saturating_sub(sub_y).max(0)).unwrap_or(0);
        if avail_h >= 6 {
            let truncated = truncate_chars(&subtitle, OSD_SUBTITLE_MAX_CHARS);
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                left_x,
                sub_y,
                avail_h,
                &truncated,
                style.subtitle_fg,
            );
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::cast_precision_loss)]
fn draw_segmented_bar(
    pixmap: &mut Pixmap,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    total_segments: usize,
    filled_segments: usize,
    palette: &Palette,
    style: OsdStyle,
    scale: ScaleFactor,
) {
    if w == 0 || h == 0 || total_segments == 0 {
        return;
    }

    let border_px = scale.border_width_px();
    fill_rect(pixmap, x, y, w, h, palette.chip_bg);
    stroke_rect_border(pixmap, x, y, w, h, border_px, style.border);

    let pad = border_px.saturating_add(u32::try_from(scale.snap_px(2.0).max(1)).unwrap_or(2));
    let track_w = w.saturating_sub(pad.saturating_mul(2));
    let track_h = h.saturating_sub(pad.saturating_mul(2));
    if track_w == 0 || track_h == 0 {
        return;
    }

    let track_x = x.saturating_add(i32::try_from(pad).unwrap_or(2));
    let track_y = y.saturating_add(i32::try_from(pad).unwrap_or(2));
    let seg_gap = u32::try_from(scale.snap_px(2.0).max(1)).unwrap_or(2);
    let total_u32 = u32::try_from(total_segments).unwrap_or(1);
    let total_gaps = seg_gap.saturating_mul(total_u32.saturating_sub(1));
    if track_w <= total_gaps {
        return;
    }
    let usable_w = track_w - total_gaps;

    for idx in 0..total_segments {
        let idx_u32 = u32::try_from(idx).unwrap_or(0);
        let start = (u64::from(usable_w) * u64::from(idx_u32)) / u64::from(total_u32);
        let end = (u64::from(usable_w) * u64::from(idx_u32 + 1)) / u64::from(total_u32);
        let seg_w = u32::try_from(end.saturating_sub(start)).unwrap_or(0).max(1);
        let seg_x = track_x
            .saturating_add(i32::try_from(start).unwrap_or(0))
            .saturating_add(i32::try_from(idx_u32.saturating_mul(seg_gap)).unwrap_or(0));
        let color = if idx < filled_segments {
            style.fill_segment
        } else {
            style.empty_segment
        };
        fill_rect(pixmap, seg_x, track_y, seg_w, track_h, color);
    }
}

fn clean_subtitle(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use evoker_core::ipc::PowerProfileKind;
    use evoker_core::palette::Palette;

    use super::{
        OSD_AUTO_HIDE_DURATION, OSD_BAR_SEGMENTS, OSD_PROFILE_SEGMENTS, OsdContent, OsdState,
        OsdStyle,
    };

    #[test]
    fn osd_state_replacement_resets_timer_and_invalidates_stale_generation() {
        let t0 = Instant::now();
        let mut state = OsdState::new(
            OsdContent::Volume {
                percent: 40,
                subtitle: None,
            },
            t0,
            OSD_AUTO_HIDE_DURATION,
        );
        let gen1 = state.generation();
        assert_eq!(gen1, 1);
        assert!(state.should_dismiss_for_generation(gen1));
        assert!(!state.is_expired(t0 + Duration::from_millis(1499)));
        assert!(state.is_expired(t0 + OSD_AUTO_HIDE_DURATION));

        // New event arrives at t0 + 1000ms: replaces content immediately and extends deadline.
        let t1 = t0 + Duration::from_millis(1000);
        let gen2 = state.replace(
            OsdContent::Brightness {
                percent: 80,
                device: Some("intel_backlight".to_owned()),
            },
            t1,
            OSD_AUTO_HIDE_DURATION,
        );
        assert_eq!(gen2, 2);
        assert!(!state.should_dismiss_for_generation(gen1));
        assert!(state.should_dismiss_for_generation(gen2));
        assert_eq!(state.content().header_title(), "OSD · BRILLO");
        assert_eq!(state.content().value_label(), "80%");
        assert!(!state.is_expired(t0 + OSD_AUTO_HIDE_DURATION));
        assert!(state.is_expired(t1 + OSD_AUTO_HIDE_DURATION));
    }

    #[test]
    fn filled_segments_and_labels_cover_all_four_variants() {
        let vol_0 = OsdContent::Volume {
            percent: 0,
            subtitle: None,
        };
        assert_eq!(vol_0.header_title(), "OSD · VOLUMEN");
        assert_eq!(vol_0.value_label(), "0%");
        assert_eq!(vol_0.segment_count(), OSD_BAR_SEGMENTS);
        assert_eq!(vol_0.filled_segments(), 0);

        let vol_50 = OsdContent::Volume {
            percent: 50,
            subtitle: Some("HDMI".to_owned()),
        };
        assert_eq!(vol_50.filled_segments(), 10);
        assert_eq!(vol_50.subtitle_text().as_deref(), Some("HDMI"));

        let vol_boost = OsdContent::Volume {
            percent: 130,
            subtitle: None,
        };
        assert_eq!(vol_boost.value_label(), "130%");
        assert_eq!(vol_boost.filled_segments(), OSD_BAR_SEGMENTS);

        let mute = OsdContent::Mute {
            percent: Some(55),
            subtitle: None,
        };
        assert_eq!(mute.header_title(), "OSD · SILENCIADO");
        assert_eq!(mute.value_label(), "MUTE");
        assert_eq!(mute.filled_segments(), 0);
        assert_eq!(
            mute.subtitle_text().as_deref(),
            Some("AUDIO SILENCIADO (55%)")
        );

        let bright = OsdContent::Brightness {
            percent: 75,
            device: Some("amdgpu_bl0".to_owned()),
        };
        assert_eq!(bright.header_title(), "OSD · BRILLO");
        assert_eq!(bright.value_label(), "75%");
        assert_eq!(bright.filled_segments(), 15);
        assert_eq!(bright.subtitle_text().as_deref(), Some("amdgpu_bl0"));

        for (profile, label, expected_segments) in [
            (PowerProfileKind::PowerSaver, "POWER-SAVER", 1),
            (PowerProfileKind::Balanced, "BALANCED", 2),
            (PowerProfileKind::Performance, "PERFORMANCE", 3),
        ] {
            let p = OsdContent::Profile { profile };
            assert_eq!(p.header_title(), "OSD · PERFIL");
            assert_eq!(p.value_label(), label);
            assert_eq!(p.segment_count(), OSD_PROFILE_SEGMENTS);
            assert_eq!(p.filled_segments(), expected_segments);
        }
    }

    #[test]
    fn osd_styles_distinguish_mute_and_profile_accents() {
        let palette = Palette::default_fixed();
        let vol = OsdStyle::for_content(
            &OsdContent::Volume {
                percent: 60,
                subtitle: None,
            },
            &palette,
        );
        let mute = OsdStyle::for_content(
            &OsdContent::Mute {
                percent: Some(60),
                subtitle: None,
            },
            &palette,
        );
        let bright = OsdStyle::for_content(
            &OsdContent::Brightness {
                percent: 60,
                device: None,
            },
            &palette,
        );
        let saver = OsdStyle::for_content(
            &OsdContent::Profile {
                profile: PowerProfileKind::PowerSaver,
            },
            &palette,
        );
        let perf = OsdStyle::for_content(
            &OsdContent::Profile {
                profile: PowerProfileKind::Performance,
            },
            &palette,
        );

        assert_eq!(vol.accent, palette.accent1);
        assert_eq!(bright.accent, palette.accent2);
        assert_ne!(mute.border, palette.border);
        assert_eq!(mute.border, mute.accent);
        assert_eq!(saver.accent, palette.accent2);
        assert_eq!(perf.accent, mute.accent);
    }

    #[test]
    fn osd_and_overlays_render_without_panics_across_tui_styles() {
        use super::{OSD_HEIGHT, OSD_WIDTH, draw_osd};
        use crate::wayland::output::ScaleFactor;
        use evoker_core::config::{
            TuiConfig, TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
        };

        let mut log = Vec::new();
        let Ok(mut engine) = crate::render::TextEngine::load_default(&mut log) else {
            return;
        };
        let palette = Palette::default_fixed();
        let scale = ScaleFactor::default();
        let osd_state = OsdState::new(
            OsdContent::Volume {
                percent: 65,
                subtitle: Some("HDMI".to_owned()),
            },
            Instant::now(),
            Duration::from_secs(2),
        );
        let mut notifs = crate::modules::notifications::NotificationStack::new();
        let _ = notifs.push_or_replace(
            crate::sources::notifications::IncomingNotification {
                id: 1,
                app_name: "evoker".to_owned(),
                summary: "TUI Chrome".to_owned(),
                body: "Probando marcos y títulos".to_owned(),
                urgency: crate::sources::notifications::NotificationUrgency::Normal,
                timeout: Some(Duration::from_secs(5)),
                actions: Vec::new(),
            },
            Instant::now(),
        );

        for &frame_style in &TuiFrameStyle::ALL {
            for &title_style in &TuiTitleStyle::ALL {
                let tui = TuiConfig {
                    frame_style,
                    title_style,
                    title_align: TuiTitleAlign::Center,
                    title_case: TuiTitleCase::Title,
                    panel_gap_ch: 0,
                    ..TuiConfig::default()
                };
                let mut osd_pm =
                    crate::render::new_opaque_pixmap(OSD_WIDTH, OSD_HEIGHT, palette.bg)
                        .expect("osd pixmap");
                draw_osd(&mut osd_pm, &mut engine, &osd_state, &palette, scale, &tui);
                assert!(osd_pm.pixels().iter().all(|p| p.alpha() == 0xFF));

                let mut notif_pm = crate::render::new_opaque_pixmap(
                    crate::modules::notifications::NOTIF_WIDTH,
                    96,
                    palette.bg,
                )
                .expect("notif pixmap");
                let _ = crate::modules::notifications::draw_notifications(
                    &mut notif_pm,
                    &mut engine,
                    &notifs,
                    &palette,
                    scale,
                    &tui,
                    evoker_core::i18n::ResolvedLang::En,
                );
                assert!(notif_pm.pixels().iter().all(|p| p.alpha() == 0xFF));
            }
        }
    }
}
