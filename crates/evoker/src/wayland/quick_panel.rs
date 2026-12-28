//! `evoker:quick` Quick Panel lifecycle, DND, caffeine, Wi-Fi, and Bluetooth IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_quick_panel_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        let Some(ref mut popup) = self.quick_panel else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_quick_panel(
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

    pub(super) fn quick_panel_top_margin(&self) -> i32 {
        self.effective_top_bar_inset()
            .saturating_add(QUICK_PANEL_TOP_GAP)
    }

    pub(super) fn caffeine_marker_path(&self) -> PathBuf {
        let runtime_dir = self.paths.as_ref().and_then(|p| p.runtime_dir.as_deref());
        // SAFETY: `geteuid(2)` has no preconditions and always succeeds.
        #[allow(unsafe_code)]
        let uid = unsafe { libc::geteuid() };
        caffeine_marker_path(runtime_dir, uid)
    }

    pub(super) fn sync_caffeine_from_disk(&mut self) -> bool {
        let active = is_caffeine_active(&self.caffeine_marker_path());
        if self.caffeine != active {
            self.caffeine = active;
            self.mark_all_bars_dirty();
            self.sync_quick_panel();
        }
        active
    }

    pub(super) fn set_caffeine(&mut self, enabled: bool) -> Result<(), String> {
        let path = self.caffeine_marker_path();
        set_caffeine_marker(&path, enabled).map_err(|err| err.to_string())?;
        self.caffeine = enabled;
        self.mark_all_bars_dirty();
        self.sync_quick_panel();
        Ok(())
    }

    pub(super) fn set_dnd(&mut self, enabled: bool, stderr: &mut dyn io::Write) {
        if self.dnd != enabled {
            self.dnd = enabled;
            self.save_shell_state(None, stderr);
            self.mark_all_bars_dirty();
            self.sync_quick_panel();
        }
    }

    pub(super) fn handle_quick_ipc(&mut self, action: QuickAction) -> IpcResponse {
        match action {
            QuickAction::Toggle => {
                if self.quick_panel.is_some() {
                    self.close_quick_panel();
                    IpcResponse::visible(false)
                } else {
                    match self.open_quick_panel() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    pub(super) fn handle_dnd_ipc(
        &mut self,
        action: ToggleAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match action {
            ToggleAction::Status => IpcResponse::enabled(self.dnd),
            ToggleAction::On => {
                self.set_dnd(true, stderr);
                IpcResponse::enabled(true)
            }
            ToggleAction::Off => {
                self.set_dnd(false, stderr);
                IpcResponse::enabled(false)
            }
            ToggleAction::Toggle => {
                let next = !self.dnd;
                self.set_dnd(next, stderr);
                IpcResponse::enabled(next)
            }
        }
    }

    pub(super) fn handle_caffeine_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let current = self.sync_caffeine_from_disk();
        match action {
            ToggleAction::Status => IpcResponse::enabled(current),
            ToggleAction::On => match self.set_caffeine(true) {
                Ok(()) => IpcResponse::enabled(true),
                Err(err) => IpcResponse::error(err),
            },
            ToggleAction::Off => match self.set_caffeine(false) {
                Ok(()) => IpcResponse::enabled(false),
                Err(err) => IpcResponse::error(err),
            },
            ToggleAction::Toggle => {
                let next = !current;
                match self.set_caffeine(next) {
                    Ok(()) => IpcResponse::enabled(next),
                    Err(err) => IpcResponse::error(err),
                }
            }
        }
    }

    pub(super) fn handle_wifi_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let Some(current) = self.wifi.is_enabled() else {
            return IpcResponse::error("unavailable");
        };
        let target = match action {
            ToggleAction::Status => return IpcResponse::enabled(current),
            ToggleAction::On => true,
            ToggleAction::Off => false,
            ToggleAction::Toggle => !current,
        };
        if self.send_system_command(SystemBusCommand::WifiSetEnabled(target)) {
            IpcResponse::enabled(target)
        } else {
            IpcResponse::error("unavailable")
        }
    }

    pub(super) fn handle_bluetooth_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        let Some(snap) = self.bluetooth.snapshot() else {
            return IpcResponse::error("unavailable");
        };
        let current = snap.powered;
        let adapter_path = snap.adapter_path.clone();
        let target = match action {
            ToggleAction::Status => return IpcResponse::enabled(current),
            ToggleAction::On => true,
            ToggleAction::Off => false,
            ToggleAction::Toggle => !current,
        };
        if self.send_system_command(SystemBusCommand::BluetoothSetPowered {
            adapter_path,
            powered: target,
        }) {
            IpcResponse::enabled(target)
        } else {
            IpcResponse::error("unavailable")
        }
    }

    pub(super) fn open_quick_panel(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();

        let _ = self.sync_caffeine_from_disk();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for quick panel".to_owned())?;
        let state = QuickPanelState::from_data(&QuickPanelData {
            dnd: self.dnd,
            caffeine: self.caffeine,
            gaming_active: self.gaming.is_active(),
            theme_scheme: self.config.palette.scheme,
            theme_is_light: self.effective_palette_is_light(),
            night_light_enabled: self.config.night_light.enabled,
            night_light_temp: self.config.night_light.temperature,
            power_profiles: &self.power_profiles,
            wifi: &self.wifi,
            bluetooth: &self.bluetooth,
        });
        let requested_size = (QUICK_PANEL_WIDTH, state.logical_height());
        let placement = self.resolve_popup_placement(
            output_id,
            PopupTrigger::QuickPanel,
            requested_size,
            QUICK_PANEL_TOP_GAP,
            PopupFallback::TopRight {
                top_margin: self.quick_panel_top_margin(),
                right_margin: QUICK_PANEL_RIGHT_MARGIN,
            },
        );
        let surface = self.create_overlay_surface(
            output_id,
            "quick",
            placement.anchor,
            placement.margin,
            requested_size,
        )?;
        self.quick_panel = Some(QuickPanelOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: QuickPanelLayout::default(),
        });

        // Trigger Wi-Fi scan ONLY when opening `evoker:quick`, debounced >= 15 s.
        if let Some(device_path) = self.wifi.try_begin_scan(Instant::now()) {
            let _ = self.send_system_command(SystemBusCommand::WifiScan { device_path });
        }

        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:quick` and its dedicated `SlotPool`.
    pub(super) fn close_quick_panel(&mut self) {
        if self.quick_panel.take().is_some() {
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn sync_quick_panel(&mut self) {
        let theme_is_light = self.effective_palette_is_light();
        let Some(ref mut popup) = self.quick_panel else {
            return;
        };
        let changed = popup.state.sync(&QuickPanelData {
            dnd: self.dnd,
            caffeine: self.caffeine,
            gaming_active: self.gaming.is_active(),
            theme_scheme: self.config.palette.scheme,
            theme_is_light,
            night_light_enabled: self.config.night_light.enabled,
            night_light_temp: self.config.night_light.temperature,
            power_profiles: &self.power_profiles,
            wifi: &self.wifi,
            bluetooth: &self.bluetooth,
        });
        if !changed {
            return;
        }
        let next_h = popup.state.logical_height();
        if popup.requested_size.1 != next_h {
            popup.requested_size.1 = next_h;
            if let Some(ref layer) = popup.surface.layer {
                layer.set_size(QUICK_PANEL_WIDTH, next_h);
                layer.commit();
            }
        }
        popup.surface.redraw.mark_dirty();
    }

    pub(super) fn apply_quick_panel_action(&mut self, action: QuickActionKind) {
        let mut stderr = io::stderr();
        match action {
            QuickActionKind::ToggleDnd => {
                let next = !self.dnd;
                self.set_dnd(next, &mut stderr);
            }
            QuickActionKind::OpenNotifHistory => {
                let _ = self.open_notif_history_popup();
            }
            QuickActionKind::ToggleCaffeine => {
                let next = !self.sync_caffeine_from_disk();
                if let Err(err) = self.set_caffeine(next) {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: failed updating caffeine marker: {err}",
                        evoker_core::APP_ID
                    );
                }
            }
            QuickActionKind::ToggleGamingMode => {
                let next = !self.gaming.is_active();
                self.set_gaming_mode(next);
            }
            QuickActionKind::ToggleThemeScheme => {
                let _ = self.toggle_palette_scheme(&mut stderr);
            }
            QuickActionKind::ToggleNightLight => {
                let _ = self.handle_night_light_ipc(NightLightAction::Toggle, &mut stderr);
            }
            QuickActionKind::CyclePowerProfile(next_profile) => {
                let _ = self.send_system_command(SystemBusCommand::SetPowerProfile(next_profile));
            }
            QuickActionKind::WifiToggle(enabled) => {
                let _ = self.send_system_command(SystemBusCommand::WifiSetEnabled(enabled));
            }
            QuickActionKind::WifiConnect {
                conn_path,
                device_path,
                ap_path,
            } => {
                let _ = self.send_system_command(SystemBusCommand::WifiConnect {
                    conn_path,
                    device_path,
                    ap_path,
                });
            }
            QuickActionKind::WifiDisconnect { active_conn_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::WifiDisconnect { active_conn_path });
            }
            QuickActionKind::OpenNmtui => {
                self.close_quick_panel();
                self.open_terminal_tool("nmtui");
            }
            QuickActionKind::BluetoothToggle {
                adapter_path,
                powered,
            } => {
                let _ = self.send_system_command(SystemBusCommand::BluetoothSetPowered {
                    adapter_path,
                    powered,
                });
            }
            QuickActionKind::BluetoothConnect { device_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::BluetoothConnect { device_path });
            }
            QuickActionKind::BluetoothDisconnect { device_path } => {
                let _ =
                    self.send_system_command(SystemBusCommand::BluetoothDisconnect { device_path });
            }
            QuickActionKind::OpenBluetoothctl => {
                self.close_quick_panel();
                self.open_terminal_tool("bluetoothctl");
            }
        }
    }

    /// Launches a CLI tool (`nmtui`, `bluetoothctl`) inside `general.terminal` detached without shell.
    pub(super) fn open_terminal_tool(&self, tool: &str) {
        let Some(argv) = terminal_tool_argv(&self.config.general.terminal, tool) else {
            return;
        };
        if let Err(err) = spawn_detached(&argv, None) {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: failed launching `{tool}`: {err}",
                evoker_core::APP_ID
            );
        }
    }
}
