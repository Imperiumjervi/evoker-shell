//! Wayland connection and minimal SCTK state for the opaque test surface.

pub mod shm;

use evoker_core::palette::Palette;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle,
        globals::GlobalList,
        protocol::{wl_output, wl_surface},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler},
};

use tiny_skia::Pixmap;

use self::shm::{ShmCanvas, ShmError};
use crate::render::{RenderError, TextEngine, draw_verification_bar, new_opaque_pixmap};

pub const SURFACE_NAME: &str = "test-surface";
pub const SURFACE_HEIGHT: u32 = 28;

#[derive(Debug, thiserror::Error)]
pub enum WaylandError {
    #[error("WAYLAND_DISPLAY is not set")]
    NoDisplay,
    #[error("cannot connect to Wayland compositor: {0}")]
    Connect(String),
    #[error("required Wayland global unavailable: {0}")]
    Global(String),
    #[error(transparent)]
    Shm(#[from] ShmError),
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// On-demand redraw bookkeeping: a frame is painted only when `dirty` and sized.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Redraw {
    dirty: bool,
    size: Option<(u32, u32)>,
}

impl Redraw {
    /// Records a `configure`; marks dirty only if the size actually changed
    /// or this is the first configure.
    pub fn configure(&mut self, width: u32, height: u32) {
        if self.size != Some((width, height)) {
            self.size = Some((width, height));
            self.dirty = true;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns the size to paint (and clears `dirty`) if a redraw is needed.
    pub fn take(&mut self) -> Option<(u32, u32)> {
        if self.dirty {
            self.dirty = false;
            self.size
        } else {
            None
        }
    }
}

pub struct WaylandState {
    registry_state: RegistryState,
    output_state: OutputState,
    shm: Shm,
    compositor: CompositorState,
    layer: LayerSurface,
    canvas: ShmCanvas,
    pixmap: Option<Pixmap>,
    text_engine: TextEngine,
    palette: Palette,
    redraw: Redraw,
    exit: bool,
}

impl WaylandState {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Self>,
        text_engine: TextEngine,
        palette: Palette,
    ) -> Result<Self, WaylandError> {
        let global_err = |e: &dyn std::fmt::Display| WaylandError::Global(e.to_string());
        let compositor = CompositorState::bind(globals, qh).map_err(|e| global_err(&e))?;
        let shm = Shm::bind(globals, qh).map_err(|e| global_err(&e))?;
        let layer_shell = LayerShell::bind(globals, qh).map_err(|e| global_err(&e))?;

        let surface = compositor.create_surface(qh);
        let layer = layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Top,
            Some(evoker_core::namespace(SURFACE_NAME)),
            None,
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, SURFACE_HEIGHT);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        let canvas = ShmCanvas::new(&shm)?;
        Ok(Self {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            shm,
            compositor,
            layer,
            canvas,
            pixmap: None,
            text_engine,
            palette,
            redraw: Redraw::default(),
            exit: false,
        })
    }

    pub fn should_exit(&self) -> bool {
        self.exit
    }

    pub fn request_exit(&mut self) {
        self.exit = true;
    }

    /// Paints one frame if (and only if) a redraw is pending.
    pub fn draw_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some((width, height)) = self.redraw.take() else {
            return Ok(());
        };
        if let Ok(region) = Region::new(&self.compositor) {
            if let (Ok(w), Ok(h)) = (i32::try_from(width), i32::try_from(height)) {
                region.add(0, 0, w, h);
            }
            self.layer
                .wl_surface()
                .set_opaque_region(Some(region.wl_region()));
        }
        let needs_alloc = self
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != width || p.height() != height);
        if needs_alloc {
            self.pixmap = Some(new_opaque_pixmap(width, height, self.palette.surface)?);
        }
        if let Some(ref mut pixmap) = self.pixmap {
            draw_verification_bar(pixmap, &mut self.text_engine, &self.palette);
            self.canvas.paint_pixmap(self.layer.wl_surface(), pixmap)?;
        }
        Ok(())
    }
}

impl CompositorHandler for WaylandState {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
        self.redraw.mark_dirty();
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for WaylandState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for WaylandState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let (w, h) = configure.new_size;
        let h = if h == 0 { SURFACE_HEIGHT } else { h };
        self.redraw.configure(w, h);
    }
}

impl ShmHandler for WaylandState {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WaylandState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}

delegate_registry!(WaylandState);
smithay_client_toolkit::delegate_dispatch2!(WaylandState);

#[cfg(test)]
mod tests {
    use super::Redraw;

    #[test]
    fn no_redraw_before_configure() {
        let mut r = Redraw::default();
        assert_eq!(r.take(), None);
    }

    #[test]
    fn configure_triggers_single_redraw() {
        let mut r = Redraw::default();
        r.configure(1920, 28);
        assert_eq!(r.take(), Some((1920, 28)));
        assert_eq!(r.take(), None);
    }

    #[test]
    fn same_size_configure_does_not_redraw_but_resize_does() {
        let mut r = Redraw::default();
        r.configure(100, 28);
        let _ = r.take();
        r.configure(100, 28);
        assert_eq!(r.take(), None);
        r.configure(200, 28);
        assert_eq!(r.take(), Some((200, 28)));
    }

    #[test]
    fn mark_dirty_redraws_once() {
        let mut r = Redraw::default();
        r.configure(10, 28);
        let _ = r.take();
        r.mark_dirty();
        assert_eq!(r.take(), Some((10, 28)));
        assert_eq!(r.take(), None);
    }
}
