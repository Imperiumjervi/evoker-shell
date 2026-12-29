//! Shared overlay surface factory and `LayerShellHandler` configure/closed callbacks.

use super::*;

impl WaylandState {
    /// Creates one keyboard-exclusive `overlay` layer surface with its own `SlotPool`.
    pub(super) fn create_overlay_surface(
        &mut self,
        output_id: u64,
        name: &str,
        anchor: Anchor,
        margin: (i32, i32, i32, i32),
        size: (u32, u32),
    ) -> Result<OutputSurface, String> {
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let qh = self.qh.clone();
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        let (fractional_scale, viewport) =
            if let Some((ref frac_mgr, ref viewporter)) = self.fractional_scaling {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &qh, output_id);
                let vp = viewporter.get_viewport(&wl_surface, &qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };
        let layer = self.layer_shell.create_layer_surface(
            &qh,
            wl_surface,
            Layer::Overlay,
            Some(evoker_core::namespace(name)),
            Some(&output),
        );
        layer.set_anchor(anchor);
        layer.set_margin(margin.0, margin.1, margin.2, margin.3);
        layer.set_size(size.0, size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();
        Ok(OutputSurface {
            fractional_scale,
            viewport,
            layer: Some(layer),
            canvas,
            pixmap: None,
            scale,
            redraw: Redraw::default(),
        })
    }
}

impl LayerShellHandler for WaylandState {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        let wl_surface = layer.wl_surface();
        if self.close_overlay_by_surface(wl_surface) {
            return;
        }
        if let Some(key) = self.find_bar_output_by_surface(wl_surface) {
            let _ = self.surfaces.remove(&key);
        } else if let Some(id) = self.wallpaper.find_output_by_surface(wl_surface) {
            self.wallpaper.remove_output(id);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let wl_surface = layer.wl_surface();
        if self.configure_overlay_surface(wl_surface, &configure) {
            return;
        }
        if let Some((id, kind)) = self.find_bar_output_by_surface(wl_surface) {
            let output_size = self.tracker.get(id).and_then(|o| o.logical_size);
            let mode = if self.bar_sensor_strips.contains(&(id, kind)) {
                crate::modules::bar_tui::BarSurfaceMode::SensorStrip
            } else {
                crate::modules::bar_tui::BarSurfaceMode::Visible
            };
            let geom = super::bar_geometry::compute_bar_geometry_for_mode(
                &self.config.bars,
                kind,
                output_size.map(|(lw, _)| lw),
                mode,
            );
            let (mut w, mut h) = configure.new_size;
            if self.config.bars.layout.is_vertical() {
                if w == 0 {
                    w = geom.size.0;
                }
                if h == 0 {
                    let my2 =
                        u32::try_from(geom.margin.0.saturating_add(geom.margin.2)).unwrap_or(0);
                    h = output_size.map_or(0, |(_, lh)| lh.saturating_sub(my2));
                }
            } else {
                if w == 0 {
                    w = if geom.size.0 > 0 {
                        geom.size.0
                    } else {
                        let mx2 =
                            u32::try_from(geom.margin.1.saturating_add(geom.margin.3)).unwrap_or(0);
                        output_size.map_or(0, |(lw, _)| lw.saturating_sub(mx2))
                    };
                }
                if h == 0 {
                    h = geom.size.1;
                }
            }
            if w == 0 || h == 0 {
                return;
            }
            if let Some(entry) = self.surfaces.get_mut(&(id, kind)) {
                entry.redraw.configure(w, h);
            }
            return;
        }

        if let Some(id) = self.wallpaper.find_output_by_surface(wl_surface) {
            let (mut w, mut h) = configure.new_size;
            if (w == 0 || h == 0)
                && let Some((lw, lh)) = self.tracker.get(id).and_then(|o| o.logical_size)
            {
                if w == 0 {
                    w = lw;
                }
                if h == 0 {
                    h = lh;
                }
            }
            if w > 0 && h > 0 {
                self.wallpaper.configure_surface(id, wl_surface, w, h);
            }
        }
    }
}
