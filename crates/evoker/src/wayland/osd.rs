//! `evoker:osd` ephemeral overlay lifecycle, auto-dismiss timer, and IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_osd_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut osd) = self.osd else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = osd.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = osd.surface.layer else {
            return Ok(());
        };
        let wl_surface = layer.wl_surface();

        Self::apply_surface_opaque_region(
            &self.compositor,
            wl_surface,
            logical_w,
            logical_h,
            opacity.alpha,
        );
        if let Ok(empty_input) = Region::new(&self.compositor) {
            wl_surface.set_input_region(Some(empty_input.wl_region()));
        }

        let render_scale = if let Some(ref viewport) = osd.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            osd.surface.scale
        } else {
            let buf_scale = osd.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = osd
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            osd.surface.pixmap = Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = osd.surface.pixmap {
            draw_osd(
                pixmap,
                &mut self.text_engine,
                &osd.state,
                &self.palette,
                render_scale,
            );
            osd.surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
    }

    pub(super) fn osd_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(OSD_TOP_MARGIN_GAP)
        } else {
            OSD_TOP_MARGIN_GAP
        }
    }

    pub(super) fn handle_osd_ipc(
        &mut self,
        action: OsdAction,
        kind: OsdKind,
        value: Option<u8>,
        profile: Option<PowerProfileKind>,
    ) -> IpcResponse {
        match action {
            OsdAction::Show => {
                let content = match kind {
                    OsdKind::Volume => {
                        if let Some(percent) = value {
                            OsdContent::Volume {
                                percent,
                                subtitle: None,
                            }
                        } else {
                            let Some(vol) = self.last_audio_volume else {
                                return IpcResponse::error("audio volume unavailable");
                            };
                            let Some(percent) = vol.percent else {
                                return IpcResponse::error("audio volume unavailable");
                            };
                            if vol.muted {
                                OsdContent::Mute {
                                    percent: Some(percent),
                                    subtitle: None,
                                }
                            } else {
                                OsdContent::Volume {
                                    percent,
                                    subtitle: None,
                                }
                            }
                        }
                    }
                    OsdKind::Mute => {
                        let percent =
                            value.or_else(|| self.last_audio_volume.and_then(|v| v.percent));
                        OsdContent::Mute {
                            percent,
                            subtitle: None,
                        }
                    }
                    OsdKind::Brightness => {
                        if let Some(percent) = value {
                            OsdContent::Brightness {
                                percent: percent.min(100),
                                device: None,
                            }
                        } else if let Some(reading) = brightness::read_system_brightness() {
                            OsdContent::Brightness {
                                percent: reading.percent,
                                device: Some(reading.device),
                            }
                        } else {
                            return IpcResponse::error("no backlight device available");
                        }
                    }
                    OsdKind::Profile => {
                        let Some(profile) = profile else {
                            return IpcResponse::error("missing power profile");
                        };
                        OsdContent::Profile { profile }
                    }
                };

                match self.show_osd(content) {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
        }
    }

    pub(super) fn show_osd(&mut self, content: OsdContent) -> Result<(), String> {
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for osd".to_owned())?;

        // Single active OSD: replace in-place on the same output and reset the timer.
        if let Some(ref mut osd) = self.osd
            && osd.output_id == output_id
        {
            let generation = osd
                .state
                .replace(content, Instant::now(), OSD_AUTO_HIDE_DURATION);
            osd.surface.redraw.mark_dirty();
            self.schedule_osd_dismiss_timer(generation);
            return Ok(());
        }

        self.close_osd();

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
        let requested_size = (OSD_WIDTH, OSD_HEIGHT);

        let qh = self.qh.clone();
        // Dedicated wl_shm SlotPool created exclusively for this ephemeral OSD session.
        let canvas = ShmCanvas::new(&self.shm).map_err(|err| err.to_string())?;
        let wl_surface = self.compositor.create_surface(&qh);
        if let Ok(empty_input) = Region::new(&self.compositor) {
            wl_surface.set_input_region(Some(empty_input.wl_region()));
        }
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
            Some(evoker_core::namespace("osd")),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP);
        layer.set_margin(self.osd_top_margin(), 0, 0, 0);
        layer.set_size(requested_size.0, requested_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        let state = OsdState::new(content, Instant::now(), OSD_AUTO_HIDE_DURATION);
        let generation = state.generation();
        self.osd = Some(OsdOverlay {
            output_id,
            requested_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            state,
            dismiss_token: None,
        });
        self.schedule_osd_dismiss_timer(generation);
        Ok(())
    }

    pub(super) fn schedule_osd_dismiss_timer(&mut self, generation: u64) {
        if let Some(ref mut osd) = self.osd
            && let Some(token) = osd.dismiss_token.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(OSD_AUTO_HIDE_DURATION),
                move |_, _, st| {
                    if st
                        .osd
                        .as_ref()
                        .is_some_and(|o| o.state.should_dismiss_for_generation(generation))
                    {
                        st.close_osd();
                    }
                    TimeoutAction::Drop
                },
            )
            .ok();
        if let Some(ref mut osd) = self.osd {
            osd.dismiss_token = token;
        }
    }

    /// Destroys `evoker:osd` and immediately frees its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, `Pixmap`, and auto-hide timer.
    pub(super) fn close_osd(&mut self) {
        let Some(mut osd) = self.osd.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, osd.dismiss_token.take()) {
            handle.remove(token);
        }
        drop(osd);
    }
}

/// Maps a live `AudioSource` transition to an automatic OSD update while ignoring
/// the initial daemon boot reading and reconnect transitions from unavailable audio.
pub(super) fn audio_change_to_osd(
    prev: Option<VolumeState>,
    next: VolumeState,
) -> Option<OsdContent> {
    let prev = prev?;
    if prev.percent.is_none() || next.percent.is_none() || prev == next {
        return None;
    }
    if next.muted {
        Some(OsdContent::Mute {
            percent: next.percent,
            subtitle: None,
        })
    } else {
        next.percent.map(|percent| OsdContent::Volume {
            percent,
            subtitle: None,
        })
    }
}
