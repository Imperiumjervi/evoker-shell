//! Native `ext-session-lock-v1` lockscreen lifecycle, PAM auth worker, and protocol dispatch.

use super::*;

impl WaylandState {
    /// Activates the multi-monitor `ext-session-lock-v1` lockscreen and dedicated PAM worker.
    pub(super) fn maybe_lock_on_startup(&mut self) {
        if self.startup_lock_checked
            || !self.config.general.lock_on_startup
            || self.session_lock.is_some()
            || !self.widgets_initial_opened
        {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        self.startup_lock_checked = true;
        let _ = handle.insert_source(
            Timer::from_duration(Duration::from_millis(150)),
            |_, _, st| {
                st.run_startup_lock();
                TimeoutAction::Drop
            },
        );
    }

    pub(super) fn run_startup_lock(&mut self) {
        if !self.config.general.lock_on_startup || self.session_lock.is_some() {
            return;
        }
        let session_id = std::env::var("NIRI_SOCKET")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                std::env::var("WAYLAND_DISPLAY")
                    .ok()
                    .filter(|v| !v.is_empty())
            })
            .unwrap_or_else(|| "default".to_owned());
        let marker = self
            .paths
            .as_ref()
            .and_then(|p| p.runtime_dir.as_deref())
            .map(|dir| dir.join("session-locked"));
        if let Some(ref path) = marker
            && let Ok(prev) = std::fs::read_to_string(path)
            && prev.trim() == session_id
        {
            return;
        }
        let mut stderr = io::stderr();
        match self.start_session_lock(&mut stderr) {
            Ok(()) => {
                if let Some(path) = marker {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(path, format!("{session_id}\n"));
                }
            }
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: lock_on_startup failed: {err}",
                    evoker_core::APP_ID
                );
            }
        }
    }

    pub(super) fn start_session_lock(&mut self, stderr: &mut dyn io::Write) -> Result<(), String> {
        if self.session_lock.is_some() {
            return Ok(());
        }

        // Close every open overlay before acquiring the session lock.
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

        let Some(ref manager) = self.session_lock_manager else {
            let msg = "ext-session-lock-v1 protocol unavailable in compositor";
            let _ = writeln!(stderr, "{}: warning: {msg}", evoker_core::APP_ID);
            return Err(msg.to_owned());
        };

        let lock = manager.lock(&self.qh, ());
        // Spawn the PAM worker lazily on submit so it is created fresh after suspend/resume.

        let primary_output_id = self
            .tracker
            .active_overlay_output()
            .or_else(|| self.wl_outputs.keys().copied().min())
            .unwrap_or(0);
        let (clock_time, clock_date) = sample_lock_clock();
        let lock_state = LockState::new(
            current_username(),
            current_hostname(),
            clock_time,
            clock_date,
            self.keyboard_modifiers.caps_lock,
        );

        self.session_lock = Some(SessionLockSession {
            lock: Some(lock),
            locked: false,
            primary_output_id,
            surfaces: BTreeMap::new(),
            state: lock_state,
            pam_worker: None,
            pam_token: None,
            lockout_timer: None,
            auth_timeout_timer: None,
        });

        let outputs_snapshot: Vec<(u64, ScaleFactor, wl_output::WlOutput)> = self
            .wl_outputs
            .iter()
            .map(|(&id, output)| {
                let scale = self
                    .tracker
                    .get(id)
                    .map_or_else(ScaleFactor::default, |info| info.scale);
                (id, scale, output.clone())
            })
            .collect();

        for (id, scale, output) in outputs_snapshot {
            if let Err(err) = self.create_lock_surface_for_output(id, scale, &output) {
                self.teardown_session_lock(false);
                let msg = format!("failed creating lock surface for output {id}: {err}");
                let _ = writeln!(stderr, "{}: warning: {msg}", evoker_core::APP_ID);
                return Err(msg);
            }
        }

        Ok(())
    }

    pub(super) fn create_lock_surface_for_output(
        &mut self,
        id: u64,
        scale: ScaleFactor,
        output: &wl_output::WlOutput,
    ) -> Result<(), ShmError> {
        let Some(ref mut session) = self.session_lock else {
            return Ok(());
        };
        if session.surfaces.contains_key(&id) {
            return Ok(());
        }
        let Some(ref lock) = session.lock else {
            return Ok(());
        };

        let canvas = ShmCanvas::new(&self.shm)?;
        let wl_surface = self.compositor.create_surface(&self.qh);
        let (fractional_scale, viewport) =
            if let Some((frac_mgr, viewporter)) = self.fractional_scaling.as_ref() {
                let frac = frac_mgr.get_fractional_scale(&wl_surface, &self.qh, id);
                let vp = viewporter.get_viewport(&wl_surface, &self.qh, ());
                (Some(frac), Some(vp))
            } else {
                (None, None)
            };
        let lock_surface = lock.get_lock_surface(&wl_surface, output, &self.qh, id);
        if session.primary_output_id == 0 {
            session.primary_output_id = id;
        }
        session.surfaces.insert(
            id,
            LockSurfaceEntry {
                fractional_scale,
                viewport,
                lock_surface: Some(lock_surface),
                wl_surface: Some(wl_surface),
                canvas,
                pixmap: None,
                scale,
                redraw: Redraw::default(),
            },
        );
        Ok(())
    }

    /// Releases all lock surfaces, `SlotPool`s, timers, PAM worker, and the `ext_session_lock_v1`.
    ///
    /// Calls `unlock_and_destroy()` only when `unlock == true` and the compositor confirmed `Locked`;
    /// otherwise calls `destroy()` to comply with `ext-session-lock-v1`.
    pub(super) fn teardown_session_lock(&mut self, unlock: bool) {
        let Some(mut session) = self.session_lock.take() else {
            return;
        };
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = session.pam_token.take() {
                handle.remove(token);
            }
            if let Some(token) = session.lockout_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = session.auth_timeout_timer.take() {
                handle.remove(token);
            }
        }
        let _ = session.pam_worker.take();
        session.surfaces.clear();
        if let Some(lock) = session.lock.take() {
            if unlock && session.locked {
                lock.unlock_and_destroy();
            } else {
                lock.destroy();
            }
        }
        self.mark_all_bars_dirty();
    }

    pub(super) fn draw_session_lock_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref mut session) = self.session_lock else {
            return Ok(());
        };
        let now = Instant::now();
        let primary_id = session.primary_output_id;
        for (&id, entry) in &mut session.surfaces {
            let Some((logical_w, logical_h)) = entry.redraw.take() else {
                continue;
            };
            if logical_w == 0 || logical_h == 0 {
                continue;
            }
            let Some(ref wl_surface) = entry.wl_surface else {
                continue;
            };

            if let Ok(region) = Region::new(&self.compositor) {
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    region.add(0, 0, lw, lh);
                }
                wl_surface.set_opaque_region(Some(region.wl_region()));
            }

            let render_scale = if let Some(ref viewport) = entry.viewport {
                wl_surface.set_buffer_scale(1);
                if let (Ok(lw), Ok(lh)) = (i32::try_from(logical_w), i32::try_from(logical_h)) {
                    viewport.set_destination(lw, lh);
                }
                entry.scale
            } else {
                let buf_scale = entry.scale.fallback_buffer_scale();
                wl_surface.set_buffer_scale(buf_scale);
                ScaleFactor::from_integer(buf_scale)
            };

            let (physical_w, physical_h) = render_scale.physical_size(logical_w, logical_h);
            let needs_alloc = entry
                .pixmap
                .as_ref()
                .is_none_or(|p| p.width() != physical_w || p.height() != physical_h);
            if needs_alloc {
                entry.pixmap = Some(new_opaque_pixmap(physical_w, physical_h, self.palette.bg)?);
            }
            if let Some(ref mut pixmap) = entry.pixmap {
                draw_lock_screen(
                    pixmap,
                    &mut self.text_engine,
                    &session.state,
                    &self.palette,
                    render_scale,
                    id == primary_id,
                    now,
                );
                entry.canvas.paint_pixmap(wl_surface, pixmap)?;
            }
        }
        Ok(())
    }

    pub(super) fn handle_lock_key_press(&mut self, event: &KeyEvent) {
        let now = Instant::now();
        let ctrl = self.keyboard_modifiers.ctrl;
        let alt = self.keyboard_modifiers.alt;
        let logo = self.keyboard_modifiers.logo;
        let mut submit_job = None;
        let mut redraw_primary = false;

        if let Some(ref mut session) = self.session_lock {
            let (lock_time, lock_date) = sample_lock_clock();
            if session.state.update_clock(lock_time, lock_date) {
                for entry in session.surfaces.values_mut() {
                    entry.redraw.mark_dirty();
                }
            }
            match event.keysym {
                Keysym::Return | Keysym::KP_Enter => {
                    if let LockSubmitOutcome::Authenticate {
                        request_id,
                        password,
                    } = session.state.submit(now)
                    {
                        redraw_primary = true;
                        let username = session.state.username().to_owned();
                        submit_job = Some((request_id, username, password));
                    }
                }
                Keysym::BackSpace => {
                    redraw_primary = session.state.backspace(now);
                }
                Keysym::Escape => {
                    redraw_primary = session.state.clear_password();
                }
                Keysym::u | Keysym::U if ctrl => {
                    redraw_primary = session.state.clear_password();
                }
                _ if !ctrl && !alt && !logo => {
                    if let Some(ref utf8) = event.utf8 {
                        redraw_primary = session.state.push_text(utf8, now);
                    }
                }
                _ => {}
            }

            if redraw_primary {
                let primary = session.primary_output_id;
                if let Some(entry) = session.surfaces.get_mut(&primary) {
                    entry.redraw.mark_dirty();
                }
            }
        }

        if let Some((request_id, username, password)) = submit_job {
            let sent = self.ensure_pam_worker()
                && self
                    .session_lock
                    .as_ref()
                    .and_then(|s| s.pam_worker.as_ref())
                    .is_some_and(|w| w.verify(request_id, username, password));
            if sent {
                self.schedule_auth_timeout(request_id);
            } else {
                let _ = self.respawn_pam_worker();
                self.on_pam_event(PamAuthEvent {
                    request_id,
                    result: crate::sources::pam_auth::PamAuthResult::Error(
                        "hilo PAM no disponible".to_owned(),
                    ),
                });
            }
        }
    }

    pub(super) fn on_pam_event(&mut self, event: PamAuthEvent) {
        let now = Instant::now();
        let outcome = self
            .session_lock
            .as_mut()
            .map_or(LockAuthOutcome::Ignored, |session| {
                session
                    .state
                    .on_auth_result(event.request_id, event.result, now)
            });
        if outcome != LockAuthOutcome::Ignored {
            self.cancel_auth_timeout();
        }
        match outcome {
            LockAuthOutcome::Ignored => {}
            LockAuthOutcome::Unlock => {
                self.teardown_session_lock(true);
            }
            LockAuthOutcome::Failed => {
                self.mark_primary_lock_surface_dirty();
            }
            LockAuthOutcome::LockoutStarted => {
                self.mark_primary_lock_surface_dirty();
                self.schedule_lockout_timer();
            }
        }
    }

    pub(super) fn ensure_pam_worker(&mut self) -> bool {
        let has_worker = self
            .session_lock
            .as_ref()
            .is_some_and(|s| s.pam_worker.is_some() && s.pam_token.is_some());
        if has_worker {
            return true;
        }
        self.respawn_pam_worker()
    }

    pub(super) fn respawn_pam_worker(&mut self) -> bool {
        let Some(handle) = self.loop_handle.clone() else {
            return false;
        };
        let Some(ref mut session) = self.session_lock else {
            return false;
        };
        if let Some(token) = session.pam_token.take() {
            handle.remove(token);
        }
        let _ = session.pam_worker.take();

        let (pam_rx, pam_worker) = PamAuthWorker::spawn();
        let Ok(pam_token) = handle.insert_source(pam_rx, |event, (), state| match event {
            ChannelEvent::Msg(pam_event) => state.on_pam_event(pam_event),
            ChannelEvent::Closed => state.on_pam_worker_closed(),
        }) else {
            return false;
        };
        session.pam_worker = Some(pam_worker);
        session.pam_token = Some(pam_token);
        true
    }

    pub(super) fn cancel_auth_timeout(&mut self) {
        if let Some(ref mut session) = self.session_lock
            && let Some(token) = session.auth_timeout_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    pub(super) fn schedule_auth_timeout(&mut self, request_id: u64) {
        self.cancel_auth_timeout();
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(AUTH_TIMEOUT_SECS)),
            move |_, _, state| {
                state.on_pam_timeout(request_id);
                TimeoutAction::Drop
            },
        ) && let Some(ref mut session) = self.session_lock
        {
            session.auth_timeout_timer = Some(token);
        }
    }

    pub(super) fn on_pam_timeout(&mut self, request_id: u64) {
        self.cancel_auth_timeout();
        let timed_out = self
            .session_lock
            .as_mut()
            .is_some_and(|session| session.state.on_auth_timeout(request_id));
        if timed_out {
            let _ = writeln!(
                io::stderr(),
                "{}: warning: PAM verification timed out after {}s; respawning worker",
                evoker_core::APP_ID,
                AUTH_TIMEOUT_SECS
            );
            let _ = self.respawn_pam_worker();
            self.mark_primary_lock_surface_dirty();
        }
    }

    pub(super) fn on_pam_worker_closed(&mut self) {
        self.cancel_auth_timeout();
        if let Some(ref mut session) = self.session_lock {
            if let Some(ref handle) = self.loop_handle
                && let Some(token) = session.pam_token.take()
            {
                handle.remove(token);
            }
            let _ = session.pam_worker.take();
            if session.state.on_worker_disconnected() {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: PAM worker closed during verification; ready to retry",
                    evoker_core::APP_ID
                );
                let primary = session.primary_output_id;
                if let Some(entry) = session.surfaces.get_mut(&primary) {
                    entry.redraw.mark_dirty();
                }
            }
        }
    }

    pub(super) fn mark_primary_lock_surface_dirty(&mut self) {
        if let Some(ref mut session) = self.session_lock {
            let primary = session.primary_output_id;
            if let Some(entry) = session.surfaces.get_mut(&primary) {
                entry.redraw.mark_dirty();
            }
        }
    }

    pub(super) fn schedule_lockout_timer(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(ref mut session) = self.session_lock
            && let Some(token) = session.lockout_timer.take()
        {
            handle.remove(token);
        }
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(1)),
            |_, _, state| {
                let now = Instant::now();
                let keep_going = if let Some(ref mut session) = state.session_lock {
                    let changed = session.state.tick_lockout(now);
                    if changed {
                        let primary = session.primary_output_id;
                        if let Some(entry) = session.surfaces.get_mut(&primary) {
                            entry.redraw.mark_dirty();
                        }
                    }
                    session.state.is_locked_out(now)
                } else {
                    false
                };
                if keep_going {
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    if let Some(ref mut session) = state.session_lock {
                        session.lockout_timer = None;
                    }
                    TimeoutAction::Drop
                }
            },
        ) && let Some(ref mut session) = self.session_lock
        {
            session.lockout_timer = Some(token);
        }
    }
}

impl Dispatch<ExtSessionLockManagerV1, ()> for WaylandState {
    fn event(
        _state: &mut Self,
        _proxy: &ExtSessionLockManagerV1,
        _event: ext_session_lock_manager_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtSessionLockV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _proxy: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => {
                if let Some(ref mut session) = state.session_lock {
                    session.locked = true;
                    for entry in session.surfaces.values_mut() {
                        entry.redraw.mark_dirty();
                    }
                }
            }
            ext_session_lock_v1::Event::Finished => {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: compositor finished ext-session-lock-v1 (another locker may already be active)",
                    evoker_core::APP_ID
                );
                state.teardown_session_lock(false);
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, u64> for WaylandState {
    fn event(
        state: &mut Self,
        proxy: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        output_id: &u64,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            proxy.ack_configure(serial);
            if let Some(ref mut session) = state.session_lock
                && let Some(entry) = session.surfaces.get_mut(output_id)
            {
                entry.redraw.configure(width, height);
            }
        }
    }
}
