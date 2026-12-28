//! `evoker:power-profile` popup and `evoker:power` session/power modal.

use super::*;

impl WaylandState {
    pub(super) fn draw_power_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut popup) = self.power_popup else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_power_popup(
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

    pub(super) fn draw_power_menu_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut menu) = self.power_menu else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut menu.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                menu.layout = draw_power_menu(
                    pixmap,
                    &mut self.text_engine,
                    &menu.state,
                    &self.palette,
                    scale,
                    &tui,
                );
            },
        )
    }

    pub(super) fn power_popup_top_margin(&self) -> i32 {
        self.effective_top_bar_inset()
            .saturating_add(POWER_POPUP_TOP_GAP)
    }

    pub(super) fn handle_power_profile_ipc(
        &mut self,
        action: PowerProfileAction,
        profile: Option<PowerProfileKind>,
    ) -> IpcResponse {
        match action {
            PowerProfileAction::Toggle => {
                if self.power_popup.is_some() {
                    self.close_power_popup();
                    return IpcResponse::visible(false);
                }
                match self.open_power_popup() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            PowerProfileAction::Set => {
                let Some(kind) = profile else {
                    return IpcResponse::error("missing power profile");
                };
                if !self.power_profiles.is_present() {
                    return IpcResponse::error("power-profiles-daemon unavailable");
                }
                if !self.power_profiles.can_select(kind) {
                    return IpcResponse::error("power profile not available on this system");
                }
                if self.send_system_command(SystemBusCommand::SetPowerProfile(kind)) {
                    IpcResponse::ok()
                } else {
                    IpcResponse::error("system D-Bus unavailable")
                }
            }
        }
    }

    pub(super) fn handle_power_ipc(&mut self, action: PowerAction) -> IpcResponse {
        match action {
            PowerAction::Toggle => {
                if self.power_menu.is_some() {
                    self.close_power_menu();
                    return IpcResponse::visible(false);
                }
                match self.open_power_menu() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            PowerAction::Close => {
                self.close_power_menu();
                IpcResponse::visible(false)
            }
        }
    }

    pub(super) fn send_system_command(&self, cmd: SystemBusCommand) -> bool {
        self.system_bus_handle
            .as_ref()
            .is_some_and(|handle| handle.send(cmd))
    }

    pub(super) fn open_power_popup(&mut self) -> Result<(), String> {
        if !self.power_profiles.is_present() {
            return Err("power-profiles-daemon unavailable".to_owned());
        }
        // Mutual exclusion with launcher, gallery, tray popup, quick panel, media/lyrics popups and the power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_power_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for power-profile".to_owned())?;
        let requested_size = (POWER_POPUP_WIDTH, POWER_POPUP_HEIGHT);
        let placement = self.resolve_popup_placement(
            output_id,
            PopupTrigger::PowerProfile,
            requested_size,
            POWER_POPUP_TOP_GAP,
            PopupFallback::TopRight {
                top_margin: self.power_popup_top_margin(),
                right_margin: POWER_POPUP_RIGHT_MARGIN,
            },
        );
        let surface = self.create_overlay_surface(
            output_id,
            "power-profile",
            placement.anchor,
            placement.margin,
            requested_size,
        )?;
        self.power_popup = Some(PowerPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: PowerPopupState::new(self.power_profiles.options()),
            layout: PowerPopupLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:power-profile` and its dedicated `SlotPool`.
    pub(super) fn close_power_popup(&mut self) {
        if self.power_popup.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn open_power_menu(&mut self) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, tray popup, quick panel, media/lyrics popups and the profile popup.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_power_menu();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for power".to_owned())?;
        let requested_size = (POWER_MENU_WIDTH, POWER_MENU_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "power",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        // Single one-shot resource reading (no periodic timers).
        let summary = ResourceSummary::sample(self.battery.label());
        self.power_menu = Some(PowerMenuOverlay {
            output_id,
            requested_size,
            surface,
            state: PowerMenuState::new(summary),
            layout: PowerMenuLayout::default(),
        });
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:power` and its dedicated `SlotPool`.
    pub(super) fn close_power_menu(&mut self) {
        if self.power_menu.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn on_power_profiles_event(&mut self, status: PowerProfilesStatus) {
        let prev = self.power_profiles.status();
        if !self.power_profiles.update(status) {
            return;
        }
        self.mark_all_bars_dirty();
        if self.power_profiles.is_present() {
            let options = self.power_profiles.options();
            if let Some(ref mut popup) = self.power_popup
                && popup.state.sync(options)
            {
                popup.surface.redraw.mark_dirty();
            }
        } else {
            self.close_power_popup();
        }
        self.sync_quick_panel();
        if let Some(profile) = profile_change_to_osd(prev, status) {
            let _ = self.show_osd(OsdContent::Profile { profile });
        }
    }

    pub(super) fn apply_power_menu_outcome(&mut self, outcome: PowerMenuOutcome) {
        match outcome {
            PowerMenuOutcome::None => {}
            PowerMenuOutcome::Redraw => {
                if let Some(ref mut menu) = self.power_menu {
                    menu.surface.redraw.mark_dirty();
                }
            }
            PowerMenuOutcome::Close => self.close_power_menu(),
            PowerMenuOutcome::Execute(action) => {
                self.close_power_menu();
                self.execute_power_action(action);
            }
            PowerMenuOutcome::OpenBtop => {
                self.close_power_menu();
                self.open_btop();
            }
        }
    }

    pub(super) fn execute_power_action(&mut self, action: PowerMenuAction) {
        let mut stderr = io::stderr();
        match action {
            PowerMenuAction::Lock => {
                if let Err(err) = self.start_session_lock(&mut stderr) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: failed activating lockscreen: {err}",
                        evoker_core::APP_ID
                    );
                }
            }
            PowerMenuAction::Logout => {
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
                self.close_notifications_surface();
                if let Some(handle) = self.loop_handle.clone() {
                    let _ = handle.insert_source(
                        Timer::from_duration(Duration::from_millis(80)),
                        |_, _, st| {
                            if let Err(err) = niri::send_action(NiriAction::Quit) {
                                let mut err_out = io::stderr();
                                let _ = writeln!(
                                    err_out,
                                    "{}: warning: failed sending niri Quit action: {err}",
                                    evoker_core::APP_ID
                                );
                            }
                            st.request_exit();
                            TimeoutAction::Drop
                        },
                    );
                } else {
                    if let Err(err) = niri::send_action(NiriAction::Quit) {
                        let _ = writeln!(
                            stderr,
                            "{}: warning: failed sending niri Quit action: {err}",
                            evoker_core::APP_ID
                        );
                    }
                    self.request_exit();
                }
            }
            PowerMenuAction::Suspend | PowerMenuAction::Reboot | PowerMenuAction::PowerOff => {
                let cmd = match action {
                    PowerMenuAction::Suspend => SystemBusCommand::Suspend,
                    PowerMenuAction::Reboot => SystemBusCommand::Reboot,
                    _ => SystemBusCommand::PowerOff,
                };
                if !self.send_system_command(cmd) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: system D-Bus unavailable; `{}` ignored",
                        evoker_core::APP_ID,
                        action.label()
                    );
                }
            }
        }
    }

    /// Launches `btop` inside `general.terminal`, detached via `setsid`.
    pub(super) fn open_btop(&mut self) {
        let Some(argv) = btop_argv(&self.config.general.terminal) else {
            return;
        };
        if let Err(err) = spawn_detached(&argv, None) {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed launching btop: {err}",
                evoker_core::APP_ID
            );
        }
    }

    pub(super) fn apply_power_popup_selection(&mut self, kind: Option<PowerProfileKind>) {
        self.close_power_popup();
        if let Some(kind) = kind
            && !self.send_system_command(SystemBusCommand::SetPowerProfile(kind))
        {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: system D-Bus unavailable; power profile change ignored",
                evoker_core::APP_ID
            );
        }
    }
}
