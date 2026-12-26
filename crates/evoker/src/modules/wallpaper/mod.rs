//! Integrated per-output `wlr-layer-shell` wallpaper (`Layer::Background`, `evoker:wallpaper`),
//! centered *cover* scaling, mandatory 200 ms crossfade with explicit previous-buffer release,
//! and startup fallback resolution.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use evoker_core::{
    ShellState,
    config::{Config, expand_tilde},
    palette::{Palette, PaletteProfile, PaletteScheme, Rgb},
};
use smithay_client_toolkit::{
    compositor::{CompositorState, FrameCallbackData, Region},
    reexports::client::{
        QueueHandle,
        protocol::{wl_output, wl_surface},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface},
    },
    shm::Shm,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::WpFractionalScaleV1,
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

use crate::render::image::{
    DecodedImage, ImageError, blend_bgra_in_place, cover_resize_bgra, decode_image, thumbnail_rgb,
};
use crate::wayland::{
    WaylandState,
    output::ScaleFactor,
    shm::{ShmCanvas, ShmError, buffer_layout},
};

/// Surface name passed to `evoker_core::namespace(...)` -> `"evoker:wallpaper"`.
pub const WALLPAPER_SURFACE_NAME: &str = "wallpaper";

/// Surface name passed to `evoker_core::namespace(...)` -> `"evoker:backdrop"` (dimmed Niri overview backdrop).
pub const BACKDROP_SURFACE_NAME: &str = "backdrop";

/// Mandatory crossfade duration (`260 ms`, smoothstep-eased) when `general.animations == Short`.
pub const CROSSFADE_DURATION: Duration = Duration::from_millis(260);

/// Mandatory palette transition duration (`180 ms`, smoothstep-eased) when `general.animations == Short`.
pub const PALETTE_TRANSITION_DURATION: Duration = Duration::from_millis(180);

/// Fallback animation frame step (~60 Hz) used when `wl_surface::frame` VSync callbacks are unavailable.
pub const ANIMATION_FRAME_INTERVAL: Duration = Duration::from_millis(16);

/// Gentle safety fallback interval when animations are VSync-paced via `wl_surface::frame`.
pub const VSYNC_FALLBACK_INTERVAL: Duration = Duration::from_millis(48);

/// Smooth cubic Hermite easing (`3t² - 2t³`) mapping `[0.0, 1.0]` -> `[0.0, 1.0]`.
#[must_use]
pub fn smoothstep(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Thumbnail maximum dimension used for dynamic WCAG AA palette extraction.
pub const PALETTE_THUMBNAIL_MAX_DIM: u32 = 64;

/// Extracts a WCAG AA dynamic [`Palette`] from a [`DecodedImage`] honoring `scheme`
/// (`Auto`, forced `Dark`, or forced `Light`) and `profile` (`Auto`, `Vivid`, `Wide`,
/// `Monochrome`).
pub fn extract_palette_from_decoded_with_options(
    decoded: &DecodedImage,
    scheme: PaletteScheme,
    profile: PaletteProfile,
) -> Result<Palette, ImageError> {
    let (rgb, w, h) = thumbnail_rgb(decoded, PALETTE_THUMBNAIL_MAX_DIM)?;
    let width = usize::try_from(w).unwrap_or(0);
    let height = usize::try_from(h).unwrap_or(0);
    Ok(Palette::from_rgb_buffer_or_fallback_with_options(
        &rgb, width, height, scheme, profile,
    ))
}

/// Resolves the startup wallpaper in strict priority order:
/// 1) `config.wallpaper.current`
/// 2) `state.last_wallpaper` (`state.toml`)
/// 3) First valid PNG/JPEG/WebP image (lexicographically sorted) in `config.wallpaper.dir`
/// 4) `None` (daemon paints solid `palette.bg` without error).
pub fn resolve_initial_wallpaper(
    config: &Config,
    state: &ShellState,
    home: Option<&Path>,
    stderr: &mut dyn io::Write,
) -> Option<(PathBuf, DecodedImage)> {
    // 1) Explicit `config.wallpaper.current`
    let current_trimmed = config.wallpaper.current.trim();
    if !current_trimmed.is_empty() {
        match expand_tilde(current_trimmed, home) {
            Ok(path) => match decode_image(&path) {
                Ok(img) => return Some((path, img)),
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: ignoring invalid `wallpaper.current` (`{}`): {err}",
                        evoker_core::APP_ID,
                        path.display()
                    );
                }
            },
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: invalid `wallpaper.current`: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    // 2) `state.toml` (`last_wallpaper`)
    if let Some(ref saved_path) = state.last_wallpaper
        && !saved_path.as_os_str().is_empty()
    {
        let resolved = saved_path
            .to_str()
            .and_then(|raw| expand_tilde(raw, home).ok())
            .unwrap_or_else(|| saved_path.clone());
        match decode_image(&resolved) {
            Ok(img) => return Some((resolved, img)),
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: ignoring invalid `state.toml` wallpaper (`{}`): {err}",
                    evoker_core::APP_ID,
                    resolved.display()
                );
            }
        }
    }

    // 3) First valid image in `config.wallpaper.dir`
    let Ok(dir_path) = expand_tilde(&config.wallpaper.dir, home) else {
        return None;
    };
    if !dir_path.is_dir() {
        return None;
    }
    let Ok(entries) = fs::read_dir(&dir_path) else {
        return None;
    };

    let mut candidates: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_supported_image_extension(path) && path.is_file())
        .collect();
    candidates.sort();

    for candidate in candidates {
        if let Ok(img) = decode_image(&candidate) {
            return Some((candidate, img));
        }
    }

    None
}

fn is_supported_image_extension(path: &Path) -> bool {
    crate::sources::live_wallpaper::is_live_wallpaper(path)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ext.eq_ignore_ascii_case("png")
                    || ext.eq_ignore_ascii_case("jpg")
                    || ext.eq_ignore_ascii_case("jpeg")
                    || ext.eq_ignore_ascii_case("webp")
            })
}

/// Pure per-output BGRA buffer state testable without a Wayland session.
#[derive(Debug, Default)]
pub struct WallpaperBuffers {
    pub loaded_physical_size: Option<(u32, u32)>,
    pub current_bgra: Option<std::sync::Arc<Vec<u8>>>,
    pub previous_bgra: Option<std::sync::Arc<Vec<u8>>>,
    pub last_painted_solid: Option<Rgb>,
}

impl WallpaperBuffers {
    /// Transitions to `next_bgra` at `(phys_w, phys_h)`.
    ///
    /// When `animate` is `true`, retains or synthesizes `previous_bgra` for the 200 ms crossfade
    /// (folding any interrupted mid-flight crossfade at `interrupted_t` in-place so at most two
    /// buffers ever coexist). When `animate` is `false`, explicitly sets `previous_bgra = None`.
    pub fn set_next_buffer(
        &mut self,
        phys_w: u32,
        phys_h: u32,
        next_bgra: impl Into<std::sync::Arc<Vec<u8>>>,
        animate: bool,
        interrupted_t: Option<f32>,
        fallback_solid: Rgb,
    ) -> bool {
        let next_bgra = next_bgra.into();
        let expected_len = next_bgra.len();
        let mut has_prev = false;

        if animate && expected_len > 0 {
            if let (Some(t), Some(prev), Some(curr)) = (
                interrupted_t,
                self.previous_bgra.take(),
                self.current_bgra.take(),
            ) && prev.len() == expected_len
                && curr.len() == expected_len
            {
                let mut prev_vec =
                    std::sync::Arc::try_unwrap(prev).unwrap_or_else(|a| (*a).clone());
                blend_bgra_in_place(&mut prev_vec, &curr, t);
                drop(curr);
                self.previous_bgra = Some(std::sync::Arc::new(prev_vec));
                has_prev = true;
            } else if let Some(old_curr) = self.current_bgra.take()
                && old_curr.len() == expected_len
            {
                self.previous_bgra = Some(old_curr);
                has_prev = true;
            } else {
                let solid = self.last_painted_solid.unwrap_or(fallback_solid);
                let mut synth = Vec::new();
                if synth.try_reserve_exact(expected_len).is_ok() {
                    let px = [solid.b, solid.g, solid.r, 0xFF];
                    for _ in 0..(expected_len / 4) {
                        synth.extend_from_slice(&px);
                    }
                    self.previous_bgra = Some(std::sync::Arc::new(synth));
                    has_prev = true;
                } else {
                    self.previous_bgra = None;
                }
            }
        } else {
            self.previous_bgra = None;
        }

        self.current_bgra = Some(next_bgra);
        self.loaded_physical_size = Some((phys_w, phys_h));
        self.last_painted_solid = None;
        has_prev
    }

    /// Explicitly frees the previous frame buffer (`None`) once crossfade completes (`t >= 1.0`).
    pub fn release_previous(&mut self) {
        self.previous_bgra = None;
    }

    /// Releases all full-screen BGRA heap copies once both `evoker:wallpaper` and `evoker:backdrop`
    /// have been committed at rest (buffers can be recomputed from `current_path` on resize or
    /// crossfade).
    pub fn release_rest_buffers(&mut self) {
        self.previous_bgra = None;
        self.current_bgra = None;
    }

    /// Current heap bytes occupied by full-screen BGRA buffers (`0` at rest).
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.current_bgra.as_ref().map_or(0, |v| v.len())
            + self.previous_bgra.as_ref().map_or(0, |v| v.len())
    }
}

#[derive(Debug, Clone, Copy)]
struct CrossfadeState {
    started_at: Instant,
    progress: f32,
}

impl CrossfadeState {
    fn new(now: Instant) -> Self {
        Self {
            started_at: now,
            progress: 0.0,
        }
    }
}

/// Per-`wl_output` `Layer::Background` Wayland resources (`Drop` destroys in protocol order).
struct OutputWallpaperSurface {
    fractional_scale: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    layer: Option<LayerSurface>,
    canvas: ShmCanvas,
    backdrop_viewport: Option<WpViewport>,
    backdrop_layer: Option<LayerSurface>,
    backdrop_canvas: ShmCanvas,
    scale: ScaleFactor,
    logical_size: Option<(u32, u32)>,
    backdrop_logical_size: Option<(u32, u32)>,
    dirty: bool,
    backdrop_dirty: bool,
    frame_pending: bool,
    buffers: WallpaperBuffers,
}

impl OutputWallpaperSurface {
    fn matches_wl_surface(&self, surface: &wl_surface::WlSurface) -> bool {
        self.layer
            .as_ref()
            .is_some_and(|layer| layer.wl_surface() == surface)
            || self
                .backdrop_layer
                .as_ref()
                .is_some_and(|layer| layer.wl_surface() == surface)
    }

    fn effective_physical_size(&self) -> Option<(u32, u32)> {
        let (lw, lh) = self.logical_size?;
        if lw == 0 || lh == 0 {
            return None;
        }
        let render_scale = if self.viewport.is_some() {
            self.scale
        } else {
            ScaleFactor::from_integer(self.scale.fallback_buffer_scale())
        };
        let (pw, ph) = render_scale.physical_size(lw, lh);
        if pw == 0 || ph == 0 {
            None
        } else {
            Some((pw, ph))
        }
    }
}

impl Drop for OutputWallpaperSurface {
    fn drop(&mut self) {
        if let Some(frac) = self.fractional_scale.take() {
            frac.destroy();
        }
        if let Some(vp) = self.viewport.take() {
            vp.destroy();
        }
        if let Some(vp) = self.backdrop_viewport.take() {
            vp.destroy();
        }
        let _ = self.layer.take();
        let _ = self.backdrop_layer.take();
        self.buffers.previous_bgra = None;
        self.buffers.current_bgra = None;
    }
}

/// Shared Wayland protocol handles needed to create a per-output wallpaper surface.
pub struct WallpaperSurfaceContext<'a> {
    pub shm: &'a Shm,
    pub compositor: &'a CompositorState,
    pub layer_shell: &'a LayerShell,
    pub fractional_scaling: Option<&'a (WpFractionalScaleManagerV1, WpViewporter)>,
    pub qh: &'a QueueHandle<WaylandState>,
}

mod controller;
mod prepared;
pub use self::controller::*;

#[cfg(test)]
mod tests;
