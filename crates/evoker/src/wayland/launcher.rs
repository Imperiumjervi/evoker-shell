//! `evoker:launcher` (`APPS`/`ASCII`/`CLIP`) overlay lifecycle, clipboard reads, and IPC.

use super::*;

impl WaylandState {
    pub(super) fn draw_launcher_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut launcher) = self.launcher else {
            return Ok(());
        };
        let Some((logical_w, logical_h)) = launcher.surface.redraw.take() else {
            return Ok(());
        };
        if logical_w == 0 || logical_h == 0 {
            return Ok(());
        }
        let Some(ref layer) = launcher.surface.layer else {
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

        let render_scale = if let Some(ref viewport) = launcher.surface.viewport {
            wl_surface.set_buffer_scale(1);
            if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                viewport.set_destination(lw, lh);
            }
            launcher.surface.scale
        } else {
            let buf_scale = launcher.surface.scale.fallback_buffer_scale();
            wl_surface.set_buffer_scale(buf_scale);
            ScaleFactor::from_integer(buf_scale)
        };

        let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
        let needs_alloc = launcher
            .surface
            .pixmap
            .as_ref()
            .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
        if needs_alloc {
            launcher.surface.pixmap =
                Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
        }
        let lang = evoker_core::i18n::resolve_language(self.config.general.language);
        let (active_workspace, active_window_title, open_windows) =
            self.niri.state.launcher_snapshot();
        let vol = self.audio.volume();
        let cpu_pct = self.metrics.label().and_then(parse_metrics_cpu);
        let ram_pct = self.metrics.last_ram_percent();
        let bat_pct = self.battery.label().and_then(parse_first_u8);
        let brightness_pct =
            crate::sources::brightness::read_system_brightness().map(|b| b.percent);
        let wifi_enabled = self.wifi.is_enabled();
        let bt_enabled = self.bluetooth.snapshot().map(|s| s.powered);
        let ctx = LauncherContext {
            active_workspace,
            active_window_title,
            open_windows,
            cpu_pct,
            ram_pct,
            bat_pct,
            volume_pct: vol.percent,
            volume_muted: vol.muted,
            brightness_pct,
            wifi_enabled,
            bt_enabled,
            showcase_preview: launcher.showcase_preview.as_ref(),
        };
        if let Some(ref mut pixmap) = launcher.surface.pixmap {
            launcher.layout = draw_launcher_styled(
                pixmap,
                &mut self.text_engine,
                &launcher.state,
                &self.palette,
                render_scale,
                &self.config.tui,
                lang,
                &ctx,
            );
            launcher.surface.canvas.paint_pixmap_alpha(
                wl_surface,
                pixmap,
                opacity.alpha,
                opacity.preserve_bg,
            )?;
        }
        Ok(())
    }

    pub(super) fn handle_launcher_ipc(
        &mut self,
        action: LauncherAction,
        tab: Option<LauncherTab>,
        style: Option<evoker_core::config::LauncherStyle>,
    ) -> IpcResponse {
        match action {
            LauncherAction::Toggle => {
                if let Some(ref mut launcher) = self.launcher {
                    if let Some(req_style) = style
                        && launcher.state.style() != req_style
                    {
                        let target_tab = tab.unwrap_or_else(|| launcher.state.tab());
                        return match self.open_launcher(target_tab, Some(req_style)) {
                            Ok(()) => IpcResponse::visible(true),
                            Err(err) => IpcResponse::error(err),
                        };
                    }
                    if let Some(target_tab) = tab
                        && launcher.state.tab() != target_tab
                    {
                        launcher.state.set_tab(target_tab);
                        launcher.surface.redraw.mark_dirty();
                        return IpcResponse::visible(true);
                    }
                    self.close_launcher();
                    IpcResponse::visible(false)
                } else {
                    match self.open_launcher(tab.unwrap_or(LauncherTab::Apps), style) {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            LauncherAction::Close => {
                self.close_launcher();
                IpcResponse::visible(false)
            }
        }
    }

    pub(super) fn open_launcher(
        &mut self,
        tab: LauncherTab,
        style_override: Option<evoker_core::config::LauncherStyle>,
    ) -> Result<(), String> {
        // Mutual exclusion with gallery, tray popup, power popup, quick panel and power modal.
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
        self.close_launcher();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for launcher".to_owned())?;
        let output = self
            .wl_outputs
            .get(&output_id)
            .cloned()
            .ok_or_else(|| "active Wayland output proxy unavailable".to_owned())?;

        let (scale, output_logical) = self
            .tracker
            .get(output_id)
            .map(|o| (o.scale, o.logical_size))
            .unwrap_or_default();
        let style = style_override.unwrap_or(self.config.launcher.style);
        let geom = compute_launcher_geometry(style, output_logical);
        let requested_size = (geom.width, geom.height);

        let qh = self.qh.clone();
        // Dedicated wl_shm SlotPool created exclusively for this launcher session.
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
            Some(evoker_core::namespace("launcher")),
            Some(&output),
        );
        match geom.placement {
            LauncherPlacement::Bottom => {
                let bottom_margin = self.effective_bottom_bar_inset().saturating_add(8);
                layer.set_anchor(Anchor::BOTTOM);
                layer.set_margin(0, 0, bottom_margin, 0);
            }
            LauncherPlacement::Top => {
                let top_margin = self.effective_top_bar_inset().saturating_add(4);
                layer.set_anchor(Anchor::TOP);
                layer.set_margin(top_margin, 0, 0, 0);
            }
            LauncherPlacement::Center => {
                layer.set_anchor(Anchor::empty());
                layer.set_margin(0, 0, 0, 0);
            }
        }
        layer.set_size(requested_size.0, requested_size.1);
        layer.set_exclusive_zone(0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        layer.commit();

        let apps = scan_desktop_entries(self.home_dir.as_deref());
        let state = LauncherState::with_style(style, tab, apps, self.clipboard_history.snapshot());
        let showcase_preview = if style == evoker_core::config::LauncherStyle::Showcase {
            let preview_w = ((geom.width * 48) / 100).clamp(160, 400);
            let preview_h = geom.height.saturating_sub(36).clamp(160, 400);
            self.wallpaper
                .crop_showcase_preview(output_id, preview_w, preview_h)
        } else {
            None
        };

        self.launcher = Some(LauncherOverlay {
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
            layout: LauncherLayout::default(),
            showcase_preview,
        });
        self.mark_all_bars_dirty();

        Ok(())
    }

    pub(super) fn handle_clip_ipc(&mut self, action: ClipAction) -> IpcResponse {
        match action {
            ClipAction::Clear => {
                self.cancel_clipboard_read();
                if self.clipboard_history.clear() {
                    self.sync_open_launcher_clipboard();
                }
                IpcResponse::ok()
            }
        }
    }

    pub(super) fn sync_open_launcher_clipboard(&mut self) {
        if let Some(ref mut launcher) = self.launcher {
            launcher
                .state
                .set_clipboard_entries(self.clipboard_history.snapshot());
            launcher.surface.redraw.mark_dirty();
        }
        self.clipboard_copied_index = None;
        if let Some(ref mut w) = self.clipboard_widget {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn cancel_clipboard_read(&mut self) {
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = self.clipboard_read_token.take() {
                handle.remove(token);
            }
            if let Some(token) = self.clipboard_read_timer.take() {
                handle.remove(token);
            }
        }
        self.clipboard_read_token = None;
        self.clipboard_read_timer = None;
        self.clipboard_read_buf = None;
    }

    pub(super) fn start_clipboard_read(&mut self, read_fd: OwnedFd) {
        self.cancel_clipboard_read();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let max_bytes = self.clipboard_history.max_entry_bytes();
        self.clipboard_read_buf = Some(PipeReadBuffer::new(max_bytes));

        let file = File::from(read_fd);
        let source = Generic::new(file, Interest::READ, Mode::Level);
        let token = handle
            .insert_source(source, |_ready, file, state| {
                let step = {
                    let Some(ref mut buf) = state.clipboard_read_buf else {
                        return Ok(PostAction::Remove);
                    };
                    let mut reader: &File = file;
                    buf.read_available(&mut reader)
                };
                match step {
                    PipeReadStep::Pending => Ok(PostAction::Continue),
                    PipeReadStep::Complete(bytes) => {
                        if let (Some(lh), Some(timer)) =
                            (&state.loop_handle, state.clipboard_read_timer.take())
                        {
                            lh.remove(timer);
                        }
                        state.clipboard_read_token = None;
                        state.clipboard_read_buf = None;
                        if state.clipboard_history.push_bytes(&bytes) {
                            state.sync_open_launcher_clipboard();
                        }
                        Ok(PostAction::Remove)
                    }
                    PipeReadStep::Oversized | PipeReadStep::Error => {
                        if let (Some(lh), Some(timer)) =
                            (&state.loop_handle, state.clipboard_read_timer.take())
                        {
                            lh.remove(timer);
                        }
                        state.clipboard_read_token = None;
                        state.clipboard_read_buf = None;
                        Ok(PostAction::Remove)
                    }
                }
            })
            .ok();

        let Some(read_token) = token else {
            self.clipboard_read_buf = None;
            return;
        };
        self.clipboard_read_token = Some(read_token);

        if let Ok(timer_token) = handle.insert_source(
            Timer::from_duration(CLIPBOARD_PIPE_TIMEOUT),
            |_, _, state| {
                state.clipboard_read_timer = None;
                state.cancel_clipboard_read();
                TimeoutAction::Drop
            },
        ) {
            self.clipboard_read_timer = Some(timer_token);
        }
    }

    /// Closes `evoker:launcher` and immediately destroys its dedicated `wl_shm` `SlotPool`,
    /// `LayerSurface`, `WpViewport`, `WpFractionalScaleV1`, and temporary app entry list.
    ///
    /// Note: `self.clipboard` is intentionally NOT cleared here so any copied ASCII emoticon
    /// remains pasteable until cancelled by the compositor or replaced.
    pub(super) fn close_launcher(&mut self) {
        if self.launcher.take().is_some() {
            crate::sources::thumbs::trim_allocator_heap();
            self.mark_all_bars_dirty();
        }
    }

    pub(super) fn execute_launcher_applet(&mut self, applet: LauncherQuickApplet) {
        self.close_launcher();
        let _ = match applet {
            LauncherQuickApplet::Power => self.handle_power_ipc(PowerAction::Toggle),
            LauncherQuickApplet::Wallpaper => self.handle_gallery_ipc(GalleryAction::Toggle),
            LauncherQuickApplet::Volume | LauncherQuickApplet::Brightness => {
                self.handle_audio_ipc(AudioAction::Toggle)
            }
            LauncherQuickApplet::Wifi | LauncherQuickApplet::Bluetooth => {
                self.handle_quick_ipc(QuickAction::Toggle)
            }
        };
    }

    pub(super) fn handle_launcher_key(
        &mut self,
        keysym: Keysym,
        utf8: Option<&str>,
        seat_id: Option<&ObjectId>,
    ) {
        let ctrl = self.keyboard_modifiers.ctrl;
        let alt = self.keyboard_modifiers.alt;
        let logo = self.keyboard_modifiers.logo;

        match keysym {
            Keysym::Escape => self.close_launcher(),
            Keysym::Tab => {
                if let Some(ref mut launcher) = self.launcher {
                    launcher.state.toggle_tab();
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::ISO_Left_Tab => {
                if let Some(ref mut launcher) = self.launcher {
                    launcher.state.toggle_tab_prev();
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::Up => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_up()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::Down => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_down()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::Left => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_left()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::Right => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_right()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::p | Keysym::P if ctrl && !alt && !logo => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_up()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::n | Keysym::N if ctrl && !alt && !logo => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.move_down()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::BackSpace => {
                if let Some(ref mut launcher) = self.launcher
                    && launcher.state.backspace()
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
            Keysym::Return | Keysym::KP_Enter => {
                let selection = self.launcher.as_ref().and_then(|l| l.state.activate());
                self.execute_launcher_selection(selection, seat_id, self.last_key_serial);
            }
            Keysym::_1 | Keysym::_2 | Keysym::_3 | Keysym::_4 | Keysym::_5 | Keysym::_6
                if alt && !ctrl && !logo =>
            {
                let slot = match keysym {
                    Keysym::_1 => 0,
                    Keysym::_2 => 1,
                    Keysym::_3 => 2,
                    Keysym::_4 => 3,
                    Keysym::_5 => 4,
                    _ => 5,
                };
                let selection = self
                    .launcher
                    .as_mut()
                    .and_then(|l| l.state.activate_quick_slot(slot));
                self.execute_launcher_selection(selection, seat_id, self.last_key_serial);
            }
            _ => {
                if !ctrl
                    && !alt
                    && !logo
                    && let Some(text) = utf8
                    && let Some(ref mut launcher) = self.launcher
                    && launcher.state.push_text(text)
                {
                    launcher.surface.redraw.mark_dirty();
                }
            }
        }
    }

    pub(super) fn execute_launcher_selection(
        &mut self,
        selection: Option<LauncherSelection>,
        seat_id: Option<&ObjectId>,
        serial: u32,
    ) {
        let Some(selection) = selection else {
            return;
        };
        self.close_launcher();
        match selection {
            LauncherSelection::LaunchApp(entry) => {
                let argv = build_launch_argv(&entry, &self.config.general.terminal);
                if let Err(err) = spawn_detached(&argv, entry.path.as_deref()) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed spawning `{}`: {err}",
                        evoker_core::APP_ID,
                        entry.name
                    );
                }
            }
            LauncherSelection::CopyAscii(glyph) => {
                let text = glyph.to_owned();
                let _ = self.clipboard_history.push_text(&text);
                let _ = self.clipboard.copy_text(&self.qh, seat_id, text, serial);
            }
            LauncherSelection::CopyClip(text) => {
                let _ = self.clipboard_history.push_text(&text);
                let _ = self.clipboard.copy_text(&self.qh, seat_id, text, serial);
            }
            LauncherSelection::CopyCalc(result) => {
                let _ = self.clipboard_history.push_text(&result);
                if !copy_text_with_wl_copy(&result) {
                    let _ = self.clipboard.copy_text(&self.qh, seat_id, result, serial);
                }
            }
            LauncherSelection::ShellCommand(cmd) => {
                if cmd.trim().is_empty() || cmd.contains('\0') {
                    return;
                }
                let argv = ["sh".to_owned(), "-c".to_owned(), cmd];
                if let Err(err) = spawn_detached(&argv, None) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed spawning shell command: {err}",
                        evoker_core::APP_ID,
                    );
                }
            }
            LauncherSelection::WebSearch(query) => {
                if query.trim().is_empty() || query.contains('\0') {
                    return;
                }
                let url = build_web_search_url(&query);
                let argv = ["xdg-open".to_owned(), url];
                if let Err(err) = spawn_detached(&argv, None) {
                    let mut stderr = io::stderr();
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher failed opening web search: {err}",
                        evoker_core::APP_ID,
                    );
                }
            }
            LauncherSelection::IpcCommand(request) => {
                let mut stderr = io::stderr();
                let response = self.handle_ipc_request(request, &mut stderr);
                if !response.ok {
                    let reason = response
                        .error
                        .unwrap_or_else(|| "error desconocido".to_owned());
                    let _ = writeln!(
                        stderr,
                        "{}: warning: launcher IPC command failed: {reason}",
                        evoker_core::APP_ID,
                    );
                }
            }
        }
    }
}

fn parse_first_u8(raw: &str) -> Option<u8> {
    let digits: String = raw
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse::<u8>().ok()
}

fn parse_metrics_cpu(raw: &str) -> Option<u8> {
    for part in raw.split(['·', '|']) {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("CPU") {
            return parse_first_u8(rest);
        }
    }
    parse_first_u8(raw)
}
