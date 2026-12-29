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
        let lang = evoker_core::i18n::resolve_language(self.config.general.language);
        if let Some(ref mut pixmap) = notif.surface.pixmap {
            notif.layout = draw_notifications(
                pixmap,
                &mut self.text_engine,
                &self.notification_stack,
                &self.palette,
                render_scale,
                &self.config.tui,
                lang,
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
        self.effective_top_bar_inset()
            .saturating_add(NOTIF_TOP_MARGIN_GAP)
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
            NotificationsAction::History => {
                if self.notif_history_popup.is_some() {
                    self.close_notif_history_popup();
                    IpcResponse::visible(false)
                } else {
                    match self.open_notif_history_popup() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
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
                let now_dt = crate::sources::clock::LocalDateTime::now();
                let ts = format!("{:02}:{:02}", now_dt.hour, now_dt.minute);
                self.notif_history.push(
                    incoming.app_name.clone(),
                    incoming.summary.clone(),
                    incoming.body.clone(),
                    incoming.urgency,
                    ts,
                );
                self.sync_notif_history_popup();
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
        let right_margin = NOTIF_RIGHT_MARGIN.saturating_add(self.effective_right_bar_inset());
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_margin(top_margin, right_margin, 0, 0);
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

    pub(super) fn draw_notif_history_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let lang = evoker_core::i18n::resolve_language(self.config.general.language);
        let Some(ref mut popup) = self.notif_history_popup else {
            return Ok(());
        };
        if !popup.surface.redraw.is_dirty() {
            return Ok(());
        }
        let history = &self.notif_history;
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_notif_history_popup(
                    pixmap,
                    &mut self.text_engine,
                    history,
                    state,
                    &self.palette,
                    scale,
                    &tui,
                    lang,
                );
            },
        )
    }

    pub(super) fn open_notif_history_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_quick_panel();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_notif_history_popup();

        let output_id = self.tracker.active_overlay_output().ok_or_else(|| {
            "no active Wayland output available for notification history".to_owned()
        })?;
        let requested_size = (
            NOTIF_HISTORY_WIDTH,
            NotifHistoryPopupState::logical_height(self.notif_history.len()),
        );
        let fallback = PopupFallback::TopRight {
            top_margin: self
                .effective_top_bar_inset()
                .saturating_add(NOTIF_HISTORY_TOP_GAP),
            right_margin: NOTIF_HISTORY_RIGHT_MARGIN,
        };
        let trigger = if self
            .popup_anchors
            .resolve(output_id, PopupTrigger::Notifications)
            .is_some()
        {
            PopupTrigger::Notifications
        } else {
            PopupTrigger::QuickPanel
        };
        let placement = self.resolve_popup_placement(
            output_id,
            trigger,
            requested_size,
            NOTIF_HISTORY_TOP_GAP,
            fallback,
        );
        let surface = self.create_overlay_surface(
            output_id,
            "notif-history",
            placement.anchor,
            placement.margin,
            requested_size,
        )?;
        self.notif_history_popup = Some(NotifHistoryOverlay {
            output_id,
            requested_size,
            surface,
            state: NotifHistoryPopupState::default(),
            layout: NotifHistoryLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    pub(super) fn close_notif_history_popup(&mut self) {
        if self.notif_history_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn sync_notif_history_popup(&mut self) {
        let len = self.notif_history.len();
        let Some(ref mut popup) = self.notif_history_popup else {
            return;
        };
        popup.state.clamp(len);
        let next_size = (
            NOTIF_HISTORY_WIDTH,
            NotifHistoryPopupState::logical_height(len),
        );
        if popup.requested_size != next_size {
            popup.requested_size = next_size;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(next_size.0, next_size.1);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    pub(super) fn copy_selected_notif_history(&mut self, index: usize) {
        if let Some(text) = self.notif_history.copy_text(index) {
            let copied = copy_text_with_wl_copy(&text);
            let lang = evoker_core::i18n::resolve_language(self.config.general.language);
            if let Some(ref mut popup) = self.notif_history_popup {
                popup.state.status_hint = Some(
                    evoker_core::i18n::tr_for(
                        lang,
                        if copied {
                            evoker_core::i18n::TextKey::NotifCopied
                        } else {
                            evoker_core::i18n::TextKey::NotifWlCopyUnavailable
                        },
                    )
                    .to_owned(),
                );
                popup.surface.redraw.mark_dirty();
            }
        }
    }

    pub(super) fn dismiss_notif_history_entry(&mut self, index: usize) {
        if self.notif_history.remove(index) {
            self.sync_notif_history_popup();
        }
    }

    pub(super) fn clear_notif_history(&mut self) {
        self.notif_history.clear_all();
        self.sync_notif_history_popup();
    }
}
