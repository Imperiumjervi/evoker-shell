//! `evoker:tray` SNI/DBusMenu popup lifecycle, drawing, and events.

use super::*;

impl WaylandState {
    pub(super) fn draw_tray_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut popup) = self.tray_popup else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_tray_popup(
                    pixmap,
                    &mut self.text_engine,
                    &popup.state,
                    &self.palette,
                    scale,
                    &tui,
                );
            },
        )
    }

    pub(super) fn tray_popup_top_margin(&self) -> i32 {
        self.effective_top_bar_inset()
            .saturating_add(TRAY_POPUP_TOP_GAP)
    }

    pub(super) fn send_tray_command(&self, cmd: TrayCommand) {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Tray(cmd));
        }
    }

    pub(super) fn open_tray_popup_with_state(
        &mut self,
        state: TrayPopupState,
    ) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, power-profile popup, quick panel, media/lyrics popups and power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_tray_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for tray popup".to_owned())?;
        let requested_size = (TRAY_POPUP_WIDTH, state.logical_height());
        let placement = self.resolve_popup_placement(
            output_id,
            PopupTrigger::Tray,
            requested_size,
            TRAY_POPUP_TOP_GAP,
            PopupFallback::TopRight {
                top_margin: self.tray_popup_top_margin(),
                right_margin: TRAY_POPUP_RIGHT_MARGIN,
            },
        );
        let surface = self.create_overlay_surface(
            output_id,
            "tray",
            placement.anchor,
            placement.margin,
            requested_size,
        )?;
        self.tray_popup = Some(TrayPopupOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: TrayPopupLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    pub(super) fn open_tray_menu_for_item(&mut self, item: &TrayItem) {
        let state = TrayPopupState::new_menu(item.key.clone(), item.display_title().to_owned());
        if self.open_tray_popup_with_state(state).is_ok() {
            self.send_tray_command(TrayCommand::FetchMenu {
                item_key: item.key.clone(),
            });
        }
    }

    pub(super) fn toggle_tray_hidden_popup(&mut self) {
        if self
            .tray_popup
            .as_ref()
            .is_some_and(|p| p.state.is_hidden_mode())
        {
            self.close_tray_popup();
            return;
        }
        let hidden = self.tray.hidden_items().to_vec();
        if hidden.is_empty() {
            return;
        }
        let _ = self.open_tray_popup_with_state(TrayPopupState::new_hidden(hidden));
    }

    pub(super) fn handle_tray_bar_click(&mut self, idx: usize, right_click: bool, x: i32, y: i32) {
        let Some(item) = self.tray.visible_items().get(idx).cloned() else {
            return;
        };
        if (right_click || item.item_is_menu) && item.has_menu() {
            if self
                .tray_popup
                .as_ref()
                .and_then(|p| p.state.open_menu_key())
                == Some(item.key.as_str())
            {
                self.close_tray_popup();
            } else {
                self.open_tray_menu_for_item(&item);
            }
        } else {
            self.close_tray_popup();
            self.send_tray_command(TrayCommand::Activate {
                item_key: item.key,
                x,
                y,
            });
        }
    }

    pub(super) fn apply_tray_popup_action(&mut self, action: TrayPopupAction) {
        match action {
            TrayPopupAction::MenuClick {
                item_key,
                menu_item_id,
            } => {
                self.close_tray_popup();
                self.send_tray_command(TrayCommand::MenuClick {
                    item_key,
                    menu_item_id,
                });
            }
            TrayPopupAction::HiddenSelect { item_key } => {
                let Some(item) = self.tray.get(&item_key).cloned() else {
                    self.close_tray_popup();
                    return;
                };
                if item.has_menu() {
                    self.open_tray_menu_for_item(&item);
                } else {
                    self.close_tray_popup();
                    self.send_tray_command(TrayCommand::Activate {
                        item_key: item.key,
                        x: 0,
                        y: 0,
                    });
                }
            }
        }
    }

    /// Destroys `evoker:tray` and its dedicated `SlotPool`.
    pub(super) fn close_tray_popup(&mut self) {
        if self.tray_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn resize_tray_popup_to_content(&mut self) {
        let Some(ref mut popup) = self.tray_popup else {
            return;
        };
        let new_h = popup.state.logical_height();
        if popup.requested_size.1 != new_h {
            popup.requested_size.1 = new_h;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(TRAY_POPUP_WIDTH, new_h);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    pub(super) fn handle_tray_event(&mut self, event: TrayEvent) {
        match event {
            TrayEvent::Upsert(item) => {
                if !self.tray.upsert(*item) {
                    return;
                }
                if self
                    .tray_popup
                    .as_ref()
                    .is_some_and(|p| p.state.is_hidden_mode())
                {
                    let hidden = self.tray.hidden_items().to_vec();
                    if hidden.is_empty() {
                        self.close_tray_popup();
                    } else if let Some(ref mut popup) = self.tray_popup
                        && popup.state.sync_hidden(hidden)
                    {
                        self.resize_tray_popup_to_content();
                    }
                }
                self.mark_all_bars_dirty();
            }
            TrayEvent::Remove { key } => {
                if !self.tray.remove(&key) {
                    return;
                }
                let close_menu = self
                    .tray_popup
                    .as_ref()
                    .and_then(|p| p.state.open_menu_key())
                    == Some(key.as_str());
                if close_menu {
                    self.close_tray_popup();
                } else if self
                    .tray_popup
                    .as_ref()
                    .is_some_and(|p| p.state.is_hidden_mode())
                {
                    let hidden = self.tray.hidden_items().to_vec();
                    if hidden.is_empty() {
                        self.close_tray_popup();
                    } else if let Some(ref mut popup) = self.tray_popup
                        && popup.state.sync_hidden(hidden)
                    {
                        self.resize_tray_popup_to_content();
                    }
                }
                self.mark_all_bars_dirty();
            }
            TrayEvent::MenuLoaded { item_key, entries } => {
                if let Some(ref mut popup) = self.tray_popup
                    && popup.state.set_menu_entries(&item_key, entries)
                {
                    self.resize_tray_popup_to_content();
                }
            }
        }
    }
}
