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
        if self
            .notifications
            .as_ref()
            .is_some_and(|n| n.surface.matches_wl_surface(wl_surface))
        {
            self.close_notifications_surface();
        } else if self
            .osd
            .as_ref()
            .is_some_and(|o| o.surface.matches_wl_surface(wl_surface))
        {
            self.close_osd();
        } else if self
            .power_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_popup();
        } else if self
            .quick_panel
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_quick_panel();
        } else if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_tray_popup();
        } else if self
            .power_menu
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_menu();
        } else if self
            .settings
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_settings();
        } else if self
            .themed_apps
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(wl_surface))
        {
            self.close_themed_apps();
        } else if self.handle_system_modal_closed(wl_surface) {
            // handled by system_modals
        } else if self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_media_popup();
        } else if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_lyrics_popup();
        } else if self
            .calendar_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_calendar_popup();
        } else if self
            .audio_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_audio_popup();
        } else if self
            .metrics_popup
            .as_ref()
            .is_some_and(|p| p.surface.matches_wl_surface(wl_surface))
        {
            self.close_metrics_popup();
        } else if self
            .pomodoro_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Pomodoro);
        } else if self
            .notes_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Notes);
        } else if self
            .ping_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Ping);
        } else if self
            .now_playing_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::NowPlaying);
        } else if self
            .clock_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Clock);
        } else if self
            .system_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::System);
        } else if self
            .weather_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Weather);
        } else if self
            .calendar_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Calendar);
        } else if self
            .clipboard_widget
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Clipboard);
        } else if self
            .ai_widget
            .surface
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(wl_surface))
        {
            self.hide_widget(WidgetKind::Ai);
        } else if self
            .launcher
            .as_ref()
            .is_some_and(|l| l.surface.matches_wl_surface(wl_surface))
        {
            self.close_launcher();
        } else if self
            .gallery
            .as_ref()
            .is_some_and(|g| g.surface.matches_wl_surface(wl_surface))
        {
            self.close_gallery();
        } else if let Some(key) = self.find_bar_output_by_surface(wl_surface) {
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
        if let Some(ref mut notif) = self.notifications
            && notif.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                notif.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                notif.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                notif.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.tray_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.power_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.quick_panel
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.media_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.calendar_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.audio_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.metrics_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.pomodoro_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.notes_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.ping_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.now_playing_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.clock_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.system_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.weather_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.calendar_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.clipboard_widget
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut widget) = self.ai_widget.surface
            && widget.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                widget.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                widget.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                widget.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut popup) = self.lyrics_popup
            && popup.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                popup.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                popup.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                popup.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut menu) = self.power_menu
            && menu.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                menu.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                menu.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                menu.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut settings) = self.settings
            && settings.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                settings.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                settings.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                settings.surface.redraw.configure(w, h);
            }
            return;
        }
        if self.handle_system_modal_configure(wl_surface, &configure) {
            return;
        }
        if let Some(ref mut modal) = self.themed_apps
            && modal.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                modal.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                modal.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                modal.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut osd) = self.osd
            && osd.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                osd.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                osd.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                osd.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut launcher) = self.launcher
            && launcher.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                launcher.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                launcher.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                launcher.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some(ref mut gallery) = self.gallery
            && gallery.surface.matches_wl_surface(wl_surface)
        {
            let w = if configure.new_size.0 == 0 {
                gallery.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                gallery.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                gallery.surface.redraw.configure(w, h);
            }
            return;
        }
        if let Some((id, kind)) = self.find_bar_output_by_surface(wl_surface) {
            let output_size = self.tracker.get(id).and_then(|o| o.logical_size);
            let geom = super::sources::compute_bar_geometry(
                &self.config.bars,
                kind,
                output_size.map(|(lw, _)| lw),
            );
            let (mut w, mut h) = configure.new_size;
            if self.config.bars.layout.is_vertical() {
                if w == 0 {
                    w = geom.size.0;
                }
                if h == 0 {
                    let my2 = u32::from(self.config.bars.margin_y).saturating_mul(2);
                    h = output_size.map_or(0, |(_, lh)| lh.saturating_sub(my2));
                }
            } else {
                if w == 0 {
                    w = if geom.size.0 > 0 {
                        geom.size.0
                    } else {
                        output_size.map_or(0, |(lw, _)| lw)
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
