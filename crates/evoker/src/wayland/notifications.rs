//! `evoker:notifications` toast stack surface lifecycle, expiry timers, and IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_notifications_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut notif) = self.notifications else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = notif.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = notif.surface.layer else {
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

        let render_scale = if let Some(ref viewport) = notif.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            notif.surface.scale
        } else {
            let buf_scale = notif.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = notif
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            notif.surface.pixmap =
                Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        if let Some(ref mut pixmap) = notif.surface.pixmap {
            notif.layout = draw_notifications(
                pixmap,
                &mut self.text_engine,
                &self.notification_stack,
                &self.palette,
                render_scale,
            );
            notif.surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
    }

    pub(super) fn notifications_top_margin(&self) -> i32 {
        if self.bar_visibility.is_visible(BarKind::Top) {
            i32::from(self.config.bars.height).saturating_add(NOTIF_TOP_MARGIN_GAP)
        } else {
            NOTIF_TOP_MARGIN_GAP
        }
    }

    pub(super) fn handle_notifications_ipc(&mut self, action: NotificationsAction) -> IpcResponse {
        match action {
            NotificationsAction::Clear => {
                let cleared = self.notification_stack.clear_all();
                for id in cleared {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id,
                        reason: CloseReason::ClosedByCall,
                    });
                }
                self.cancel_notification_timer();
                self.close_notifications_surface();
                IpcResponse::ok()
            }
        }
    }

    pub(super) fn emit_notification_command(&self, cmd: NotificationCommand) {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Notification(cmd));
        }
    }

    pub(super) fn handle_notification_event(&mut self, event: NotificationEvent) {
        let now = Instant::now();
        match event {
            NotificationEvent::Notify(incoming) => {
                if !should_show_toast(
                    incoming.urgency,
                    self.dnd,
                    self.config.quick.dnd_show_critical,
                ) {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id: incoming.id,
                        reason: CloseReason::ClosedByCall,
                    });
                    return;
                }
                let evicted = self.notification_stack.push_or_replace(incoming, now);
                for (id, reason) in evicted {
                    self.emit_notification_command(NotificationCommand::EmitClosed { id, reason });
                }
                self.sync_notifications_surface();
                self.reschedule_notification_timer();
            }
            NotificationEvent::CloseRequested { id } => {
                if self.notification_stack.remove_by_id(id, now) {
                    self.emit_notification_command(NotificationCommand::EmitClosed {
                        id,
                        reason: CloseReason::ClosedByCall,
                    });
                    self.sync_notifications_surface();
                    self.reschedule_notification_timer();
                }
            }
        }
    }

    pub(super) fn dismiss_notification(&mut self, id: u32, reason: CloseReason) {
        if self.notification_stack.remove_by_id(id, Instant::now()) {
            self.emit_notification_command(NotificationCommand::EmitClosed { id, reason });
            self.sync_notifications_surface();
            self.reschedule_notification_timer();
        }
    }

    pub(super) fn invoke_notification_action(&mut self, id: u32, action_idx: usize) {
        if let Some(key) = self
            .notification_stack
            .action_key(id, action_idx)
            .map(str::to_owned)
        {
            self.emit_notification_command(NotificationCommand::EmitActionInvoked {
                id,
                action_key: key,
            });
            self.dismiss_notification(id, CloseReason::DismissedByUser);
        }
    }

    pub(super) fn handle_notification_expiry(&mut self) {
        self.notification_timer = None;
        let expired = self.notification_stack.drain_expired(Instant::now());
        for id in expired {
            self.emit_notification_command(NotificationCommand::EmitClosed {
                id,
                reason: CloseReason::Expired,
            });
        }
        self.sync_notifications_surface();
        self.reschedule_notification_timer();
    }

    pub(super) fn cancel_notification_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.notification_timer.take()) {
            handle.remove(token);
        }
    }

    pub(super) fn reschedule_notification_timer(&mut self) {
        self.cancel_notification_timer();
        let Some(deadline) = self.notification_stack.next_expiry() else {
            return;
        };
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let wait = deadline.saturating_duration_since(Instant::now());
        if let Ok(token) = handle.insert_source(Timer::from_duration(wait), |_, _, st| {
            st.handle_notification_expiry();
            TimeoutAction::Drop
        }) {
            self.notification_timer = Some(token);
        }
    }

    pub(super) fn sync_notifications_surface(&mut self) {
        if self.notification_stack.is_empty() {
            self.close_notifications_surface();
            return;
        }
        let desired_size = self.notification_stack.logical_size();
        if desired_size.0 == 0 || desired_size.1 == 0 {
            self.close_notifications_surface();
            return;
        }
        let Some(output_id) = self.tracker.active_overlay_output() else {
            return;
        };
        let top_margin = self.notifications_top_margin();

        if let Some(ref mut notif) = self.notifications
            && notif.output_id == output_id
        {
            if notif.requested_size != desired_size {
                notif.requested_size = desired_size;
                if let Some(ref layer) = notif.surface.layer {
                    layer.set_size(desired_size.0, desired_size.1);
                    layer.set_margin(top_margin, NOTIF_RIGHT_MARGIN, 0, 0);
                    layer.commit();
                }
            }
            notif.surface.redraw.mark_dirty();
            return;
        }

        self.close_notifications_surface();

        let Some(output) = self.wl_outputs.get(&output_id).cloned() else {
            return;
        };
        let scale = self
            .tracker
            .get(output_id)
            .map(|o| o.scale)
            .unwrap_or_default();
        let Ok(canvas) = ShmCanvas::new(&self.shm) else {
            return;
        };

        let qh = self.qh.clone();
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
            Some(evoker_core::namespace("notifications")),
            Some(&output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_margin(top_margin, NOTIF_RIGHT_MARGIN, 0, 0);
        layer.set_size(desired_size.0, desired_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();

        self.notifications = Some(NotificationsOverlay {
            output_id,
            requested_size: desired_size,
            surface: OutputSurface {
                fractional_scale,
                viewport,
                layer: Some(layer),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
            layout: NotificationLayout::default(),
        });
    }

    /// Destroys `evoker:notifications` and immediately frees its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, and `Pixmap`.
    pub(super) fn close_notifications_surface(&mut self) {
        let _ = self.notifications.take();
    }
}
