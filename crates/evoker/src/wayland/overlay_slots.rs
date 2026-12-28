//! Unified overlay/widget surface slot visitor eliminating repeated 25-arm branches
//! across `layer_shell.rs`, `outputs.rs`, and `capture.rs`.

use super::*;

macro_rules! for_each_overlay_ref {
    ($self:expr, |$slot:ident| $body:block) => {
        if let Some(ref $slot) = $self.notifications $body
        if let Some(ref $slot) = $self.notif_history_popup $body
        if let Some(ref $slot) = $self.osd $body
        if let Some(ref $slot) = $self.power_popup $body
        if let Some(ref $slot) = $self.quick_panel $body
        if let Some(ref $slot) = $self.tray_popup $body
        if let Some(ref $slot) = $self.power_menu $body
        if let Some(ref $slot) = $self.settings $body
        if let Some(ref $slot) = $self.themed_apps $body
        if let Some(ref $slot) = $self.media_popup $body
        if let Some(ref $slot) = $self.lyrics_popup $body
        if let Some(ref $slot) = $self.calendar_popup $body
        if let Some(ref $slot) = $self.audio_popup $body
        if let Some(ref $slot) = $self.metrics_popup $body
        if let Some(ref $slot) = $self.pomodoro_widget $body
        if let Some(ref $slot) = $self.notes_widget $body
        if let Some(ref $slot) = $self.ping_widget $body
        if let Some(ref $slot) = $self.now_playing_widget $body
        if let Some(ref $slot) = $self.clock_widget $body
        if let Some(ref $slot) = $self.matrix_clock_widget $body
        if let Some(ref $slot) = $self.system_widget $body
        if let Some(ref $slot) = $self.weather_widget $body
        if let Some(ref $slot) = $self.calendar_widget $body
        if let Some(ref $slot) = $self.clipboard_widget $body
        if let Some(ref $slot) = $self.ai_widget.surface $body
        if let Some(ref $slot) = $self.lyrics_widget.surface $body
        if let Some(ref $slot) = $self.launcher $body
        if let Some(ref $slot) = $self.gallery $body
        if let Some(ref $slot) = $self.greeter $body
    };
}

macro_rules! for_each_overlay_mut {
    ($self:expr, |$slot:ident| $body:block) => {
        if let Some(ref mut $slot) = $self.notifications $body
        if let Some(ref mut $slot) = $self.notif_history_popup $body
        if let Some(ref mut $slot) = $self.osd $body
        if let Some(ref mut $slot) = $self.power_popup $body
        if let Some(ref mut $slot) = $self.quick_panel $body
        if let Some(ref mut $slot) = $self.tray_popup $body
        if let Some(ref mut $slot) = $self.power_menu $body
        if let Some(ref mut $slot) = $self.settings $body
        if let Some(ref mut $slot) = $self.themed_apps $body
        if let Some(ref mut $slot) = $self.media_popup $body
        if let Some(ref mut $slot) = $self.lyrics_popup $body
        if let Some(ref mut $slot) = $self.calendar_popup $body
        if let Some(ref mut $slot) = $self.audio_popup $body
        if let Some(ref mut $slot) = $self.metrics_popup $body
        if let Some(ref mut $slot) = $self.pomodoro_widget $body
        if let Some(ref mut $slot) = $self.notes_widget $body
        if let Some(ref mut $slot) = $self.ping_widget $body
        if let Some(ref mut $slot) = $self.now_playing_widget $body
        if let Some(ref mut $slot) = $self.clock_widget $body
        if let Some(ref mut $slot) = $self.matrix_clock_widget $body
        if let Some(ref mut $slot) = $self.system_widget $body
        if let Some(ref mut $slot) = $self.weather_widget $body
        if let Some(ref mut $slot) = $self.calendar_widget $body
        if let Some(ref mut $slot) = $self.clipboard_widget $body
        if let Some(ref mut $slot) = $self.ai_widget.surface $body
        if let Some(ref mut $slot) = $self.lyrics_widget.surface $body
        if let Some(ref mut $slot) = $self.launcher $body
        if let Some(ref mut $slot) = $self.gallery $body
        if let Some(ref mut $slot) = $self.greeter $body
    };
}

impl WaylandState {
    pub(super) fn configure_overlay_surface(
        &mut self,
        wl_surface: &wl_surface::WlSurface,
        configure: &LayerSurfaceConfigure,
    ) -> bool {
        if self.handle_system_modal_configure(wl_surface, configure) {
            return true;
        }
        for_each_overlay_mut!(self, |slot| {
            if slot.surface.matches_wl_surface(wl_surface) {
                let w = if configure.new_size.0 == 0 {
                    slot.requested_size.0
                } else {
                    configure.new_size.0
                };
                let h = if configure.new_size.1 == 0 {
                    slot.requested_size.1
                } else {
                    configure.new_size.1
                };
                if w > 0 && h > 0 {
                    slot.surface.redraw.configure(w, h);
                }
                return true;
            }
        });
        false
    }

    pub(super) fn close_overlay_by_surface(&mut self, wl_surface: &wl_surface::WlSurface) -> bool {
        if self.handle_system_modal_closed(wl_surface) {
            return true;
        }
        if self
            .notifications
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_notifications_surface();
            return true;
        }
        if self
            .notif_history_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_notif_history_popup();
            return true;
        }
        if self
            .osd
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_osd();
            return true;
        }
        if self
            .power_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_popup();
            return true;
        }
        if self
            .quick_panel
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_quick_panel();
            return true;
        }
        if self
            .tray_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_tray_popup();
            return true;
        }
        if self
            .power_menu
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_power_menu();
            return true;
        }
        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_settings();
            return true;
        }
        if self
            .themed_apps
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_themed_apps();
            return true;
        }
        if self
            .media_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_media_popup();
            return true;
        }
        if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_lyrics_popup();
            return true;
        }
        if self
            .calendar_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_calendar_popup();
            return true;
        }
        if self
            .audio_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_audio_popup();
            return true;
        }
        if self
            .metrics_popup
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_metrics_popup();
            return true;
        }
        if self
            .launcher
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_launcher();
            return true;
        }
        if self
            .gallery
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_gallery();
            return true;
        }
        if self
            .greeter
            .as_ref()
            .is_some_and(|s| s.surface.matches_wl_surface(wl_surface))
        {
            self.close_greeter();
            return true;
        }
        for kind in WidgetKind::ALL {
            if self.widget_matches_wl_surface(kind, wl_surface) {
                self.hide_widget(kind);
                return true;
            }
        }
        false
    }

    pub(super) fn widget_matches_wl_surface(
        &self,
        kind: WidgetKind,
        wl_surface: &wl_surface::WlSurface,
    ) -> bool {
        match kind {
            WidgetKind::Pomodoro => self
                .pomodoro_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Notes => self
                .notes_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Ping => self
                .ping_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::NowPlaying => self
                .now_playing_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Clock => self
                .clock_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::System => self
                .system_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Weather => self
                .weather_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Calendar => self
                .calendar_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Clipboard => self
                .clipboard_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Ai => self
                .ai_widget
                .surface
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::Lyrics => self
                .lyrics_widget
                .surface
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
            WidgetKind::MatrixClock => self
                .matrix_clock_widget
                .as_ref()
                .is_some_and(|w| w.surface.matches_wl_surface(wl_surface)),
        }
    }

    pub(super) fn update_overlays_scale_for_output(&mut self, output_id: u64, scale: ScaleFactor) {
        self.update_system_modals_scale(output_id, scale);
        for_each_overlay_mut!(self, |slot| {
            if slot.output_id == output_id {
                slot.surface.scale = scale;
                slot.surface.redraw.mark_dirty();
            }
        });
    }

    pub(super) fn close_overlays_for_output(&mut self, output_id: u64) {
        self.close_system_modals_for_output(output_id);
        if self
            .notifications
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_notifications_surface();
        }
        if self
            .notif_history_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_notif_history_popup();
        }
        if self.osd.as_ref().is_some_and(|s| s.output_id == output_id) {
            self.close_osd();
        }
        if self
            .power_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_power_popup();
        }
        if self
            .quick_panel
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_quick_panel();
        }
        if self
            .tray_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_tray_popup();
        }
        if self
            .power_menu
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_power_menu();
        }
        if self
            .settings
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_settings();
        }
        if self
            .themed_apps
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_themed_apps();
        }
        if self
            .media_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_media_popup();
        }
        if self
            .lyrics_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_lyrics_popup();
        }
        if self
            .calendar_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_calendar_popup();
        }
        if self
            .audio_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_audio_popup();
        }
        if self
            .metrics_popup
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_metrics_popup();
        }
        if self
            .launcher
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_launcher();
        }
        if self
            .gallery
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_gallery();
        }
        if self
            .greeter
            .as_ref()
            .is_some_and(|s| s.output_id == output_id)
        {
            self.close_greeter();
        }
        for kind in WidgetKind::ALL {
            if self.widget_output_id(kind) == Some(output_id) {
                self.hide_widget(kind);
            }
        }
    }

    pub(super) fn find_overlay_output_by_surface(
        &self,
        wl_surface: &wl_surface::WlSurface,
    ) -> Option<u64> {
        if let Some(id) = self.find_system_modal_output(wl_surface) {
            return Some(id);
        }
        for_each_overlay_ref!(self, |slot| {
            if slot.surface.matches_wl_surface(wl_surface) {
                return Some(slot.output_id);
            }
        });
        None
    }

    pub(super) fn mark_all_overlays_dirty(&mut self) {
        self.mark_system_modals_dirty();
        for_each_overlay_mut!(self, |slot| {
            slot.surface.redraw.mark_dirty();
        });
    }

    /// Closes every transient overlay/popup/modal (used before locking the session).
    pub(super) fn close_all_overlays(&mut self) {
        self.close_greeter();
        self.close_launcher();
        self.close_gallery();
        self.close_power_menu();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_tray_popup();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_osd();
        self.close_notif_history_popup();
        self.close_notifications_surface();
    }
}
