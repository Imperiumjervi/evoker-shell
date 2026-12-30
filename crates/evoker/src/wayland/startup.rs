//! `WaylandState` construction, background source startup, shutdown, and `Drop`.

use super::*;

impl WaylandState {
    pub fn new(
        globals: &GlobalList,
        qh: &QueueHandle<Self>,
        ctx: StartupContext,
    ) -> Result<Self, WaylandError> {
        let global_err = |e: &dyn std::fmt::Display| WaylandError::Global(e.to_string());
        let compositor = CompositorState::bind(globals, qh).map_err(|e| global_err(&e))?;
        let shm = Shm::bind(globals, qh).map_err(|e| global_err(&e))?;
        let layer_shell = LayerShell::bind(globals, qh).map_err(|e| global_err(&e))?;
        let session_lock_manager = globals
            .bind::<ExtSessionLockManagerV1, _, _>(qh, 1..=1, ())
            .ok();
        let idle_notifier = globals.bind::<ExtIdleNotifierV1, _, _>(qh, 1..=1, ()).ok();
        let gamma_control_manager = globals
            .bind::<ZwlrGammaControlManagerV1, _, _>(qh, 1..=1, ())
            .ok();
        let relative_pointer_manager = globals
            .bind::<ZwpRelativePointerManagerV1, _, _>(qh, 1..=1, ())
            .ok();

        // Bind fractional scaling + viewporter only as a pair; otherwise degrade cleanly to
        // integer `wl_surface.set_buffer_scale`.
        let frac_mgr = globals
            .bind::<WpFractionalScaleManagerV1, _, _>(qh, 1..=1, ())
            .ok();
        let viewporter = globals.bind::<WpViewporter, _, _>(qh, 1..=1, ()).ok();
        let fractional_scaling = match (frac_mgr, viewporter) {
            (Some(mgr), Some(vp)) => Some((mgr, vp)),
            (Some(mgr), None) => {
                mgr.destroy();
                None
            }
            (None, Some(vp)) => {
                vp.destroy();
                None
            }
            (None, None) => None,
        };

        let clipboard = ClipboardState::bind(globals, qh);
        let clipboard_history = ClipboardHistory::new(
            ctx.config.clipboard.max_entries,
            ctx.config.clipboard.max_entry_bytes,
        );
        let mpris = MprisState::new(ctx.config.media.player_priority.clone());
        let http_cache = ctx
            .paths
            .as_ref()
            .map(|p| HttpCache::new(p.http_cache_dir()));
        let lyrics_cache = ctx.paths.as_ref().map(|p| {
            LyricsCache::new(
                p.cache_dir.join("lyrics"),
                ctx.config.lyrics.cache_max_entries,
            )
        });

        let mut weather = WeatherState::default();
        if let Some(ref cache) = http_cache {
            weather.sync_config(&ctx.config.weather, cache);
        }

        // SAFETY: `geteuid(2)` has no preconditions and always succeeds.
        #[allow(unsafe_code)]
        let uid = unsafe { libc::geteuid() };
        let capture = CaptureController::new(rec_pid_path(
            ctx.paths.as_ref().and_then(|p| p.runtime_dir.as_deref()),
            uid,
        ));

        let pomodoro_state = PomodoroWidgetState::new(
            ctx.config.widgets.pomodoro_work_mins,
            ctx.config.widgets.pomodoro_break_mins,
        );
        let notes_state = ctx
            .paths
            .as_ref()
            .and_then(|p| NotesWidgetState::load_from_file(&p.widgets_notes_file()).ok())
            .unwrap_or_default();
        let ping_state = PingWidgetState::from_config(&ctx.config.widgets);
        let widgets_layout = ctx
            .paths
            .as_ref()
            .map(|p| WidgetsLayoutStore::load_from_file(&p.widgets_layout_file()))
            .unwrap_or_default();

        let pinned_apps = if ctx
            .config
            .bars
            .top
            .contains(&evoker_core::config::BarModule::PinnedApps)
            && !ctx.config.bars.pinned_apps.is_empty()
        {
            let entries = scan_desktop_entries(ctx.home_dir.as_deref());
            resolve_pinned_apps(&ctx.config.bars.pinned_apps, &entries)
        } else {
            Vec::new()
        };
        let mut state = Self {
            registry_state: RegistryState::new(globals),
            output_state: OutputState::new(globals, qh),
            seat_state: SeatState::new(globals, qh),
            shm,
            compositor,
            layer_shell,
            session_lock_manager,
            idle_notifier,
            idle_notification: None,
            idle_paused: false,
            system_locked: false,
            gamma_control_manager,
            night_light_controls: HashMap::new(),
            night_light_enabled_override: ctx.initial_night_light_enabled_override,
            night_light_temp_override: ctx.initial_night_light_temp_override,
            fractional_scaling,
            tracker: OutputTracker::new(),
            output_ids: HashMap::new(),
            next_output_id: 1,
            surfaces: BTreeMap::new(),
            bar_top_layouts: HashMap::new(),
            bar_top_hover: HashMap::new(),
            pinned_apps,
            bar_bottom_layouts: HashMap::new(),
            bar_bottom_hover: HashMap::new(),
            popup_anchors: PopupAnchorMap::default(),
            wl_outputs: HashMap::new(),
            keyboards: HashMap::new(),
            pointers: HashMap::new(),
            relative_pointer_manager,
            relative_pointers: HashMap::new(),
            keyboard_focus_surface: None,
            keyboard_modifiers: Modifiers::default(),
            last_key_serial: 0,
            clipboard,
            clipboard_history,
            clipboard_read_token: None,
            clipboard_read_timer: None,
            clipboard_read_buf: None,
            gallery: None,
            gallery_generation: 0,
            greeter: None,
            launcher: None,
            osd: None,
            power_profiles: PowerProfilesState::default(),
            power_popup: None,
            power_menu: None,
            settings: None,
            themed_apps: None,
            system_modals: system_modals::SystemModals::default(),
            dnd: ctx.initial_dnd,
            caffeine: false,
            wifi: WifiState::default(),
            bluetooth: BluetoothState::default(),
            quick_panel: None,
            tray: TrayState::default(),
            tray_popup: None,
            mpris,
            media_popup: None,
            lyrics_popup: None,
            calendar_popup: None,
            audio_popup: None,
            metrics_popup: None,
            metrics_popup_timer: None,
            metrics_sampler: DetailedMetricsSampler::default(),
            pomodoro_widget: None,
            notes_widget: None,
            ping_widget: None,
            now_playing_widget: None,
            now_playing_hovered: None,
            now_playing_cover: None,
            now_playing_cover_url: None,
            cover_lru: CoverArtLru::default(),
            clock_widget: None,
            clock_hovered: None,
            matrix_clock_widget: None,
            matrix_clock_hovered: None,
            system_widget: None,
            system_hovered: None,
            weather_widget: None,
            weather_hovered: None,
            calendar_widget: None,
            calendar_widget_state: CalendarWidgetState::new(
                Self::today_local_date(),
                ctx.config.calendar.first_weekday,
            ),
            clipboard_widget: None,
            clipboard_hovered: None,
            clipboard_copied_index: None,
            ai_widget: widgets::AiWidgetSlot::default(),
            lyrics_widget: widgets::LyricsWidgetSlot::default(),
            widgets_layout,
            widget_drag: None,
            pomodoro_state,
            notes_state,
            ping_state,
            pomodoro_timer: None,
            ping_timer: None,
            now_playing_timer: None,
            last_now_playing_tick: None,
            last_media_draw: None,
            last_mpris_pos_refresh: None,
            widget_bg_tx: None,
            widget_bg_token: None,
            widgets_initial_opened: false,
            startup_lock_checked: false,
            startup_greeter_checked: false,
            capture,
            rec_timer: None,
            weather,
            http_client: None,
            http_token: None,
            http_cache,
            lyrics_cache,
            next_http_id: 1,
            pending_http: HashMap::new(),
            notifications: None,
            notification_stack: NotificationStack::new(),
            notif_history: NotificationHistory::default(),
            notif_history_popup: None,
            notification_timer: None,
            session_lock: None,
            live_wp: live_wallpaper::LiveWpState::default(),
            qh: qh.clone(),
            bar_visibility: BarVisibility::new(ctx.config.bars.always_visible),
            bar_pointer_hovered: std::collections::HashSet::new(),
            bar_hover_leave_timers: HashMap::new(),
            bar_sensor_strips: std::collections::HashSet::new(),
            niri: NiriLink::default(),
            clock: ClockState::default(),
            clock_timer: None,
            battery: BatteryState::default(),
            audio: AudioState::default(),
            last_audio_volume: None,
            metrics: MetricsState::default(),
            system_bus_token: None,
            system_bus_handle: None,
            session_bus_token: None,
            session_bus_handle: None,
            audio_token: None,
            audio_handle: None,
            privacy: PrivacyState::default(),
            privacy_token: None,
            privacy_handle: None,
            custom_modules: CustomModulesState::default(),
            custom_modules_token: None,
            custom_modules_handle: None,
            cava_handle: None,
            cava_token: None,
            cava_key: None,
            cava_backoff_until: None,
            cava_fail_streak: 0,
            cava_levels: Vec::new(),
            polkit_child: None,
            gaming: GamingState::default(),
            metrics_timer: None,
            wallpaper: WallpaperController::new(ctx.initial_wallpaper),
            text_engine: ctx.text_engine,
            config: ctx.config,
            paths: ctx.paths,
            home_dir: ctx.home_dir,
            palette: ctx.palette,
            palette_scheme_override: ctx.initial_palette_scheme_override,
            palette_profile_override: ctx.initial_palette_profile_override,
            favorite_wallpapers: ctx.initial_favorite_wallpapers,
            last_exported_palette: None,
            palette_transition: None,
            loop_handle: None,
            crossfade_timer: None,
            palette_timer: None,
            pending_error: None,
            exit: false,
        };

        // Register any outputs already ready in `OutputState` (e.g. `wl_output` < v2).
        let ready_outputs: Vec<wl_output::WlOutput> = state.output_state.outputs().collect();
        for output in ready_outputs {
            state.register_output(qh, &output);
        }

        // Register data devices for any seats already known at startup.
        let ready_seats: Vec<wl_seat::WlSeat> = state.seat_state.seats().collect();
        for seat in ready_seats {
            state.clipboard.register_seat(qh, &seat);
        }

        state.export_palette_and_notify(state.palette);

        Ok(state)
    }

    pub fn set_loop_handle(&mut self, handle: LoopHandle<'static, Self>) {
        self.loop_handle = Some(handle);
    }

    /// Starts the `niri` stream, clock, system D-Bus monitor, audio source, and optional metrics timer.
    pub fn start_sources(&mut self) {
        self.niri_connect();
        self.start_clock();
        self.start_system_bus();
        self.start_session_bus();
        self.start_audio();
        self.start_privacy();
        self.start_custom_modules();
        self.sync_polkit_agent();
        self.sync_metrics_timer();
        self.sync_rec_timer();
        self.maybe_lock_on_startup();
        self.maybe_show_greeter_on_startup();
    }

    pub(super) fn start_custom_modules(&mut self) {
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(token) = self.custom_modules_token.take() {
            handle.remove(token);
        }
        if let Some(mut prev) = self.custom_modules_handle.take() {
            prev.shutdown();
        }
        self.custom_modules
            .retain_configs(&self.config.bars.custom_modules);
        let Some((rx, mod_handle)) =
            custom_modules::spawn_custom_modules(&self.config.bars.custom_modules)
        else {
            self.custom_modules.clear();
            return;
        };
        match handle.insert_source(rx, |event, (), state| {
            if let ChannelEvent::Msg(ev) = event
                && state.custom_modules.apply_event(ev)
            {
                state.mark_bars_dirty();
            }
        }) {
            Ok(token) => {
                self.custom_modules_token = Some(token);
                self.custom_modules_handle = Some(mod_handle);
            }
            Err(_) => {
                let mut mod_handle = mod_handle;
                mod_handle.shutdown();
            }
        }
    }

    /// Spawns or stops the opt-in `evoker polkit-agent` child according to `[system].polkit_agent`.
    pub(super) fn sync_polkit_agent(&mut self) {
        if !self.config.system.polkit_agent {
            self.stop_polkit_agent();
            return;
        }
        if let Some(ref mut child) = self.polkit_child {
            match child.try_wait() {
                Ok(None) => return,
                _ => {
                    self.polkit_child = None;
                }
            }
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        if let Ok(child) = std::process::Command::new(exe)
            .arg("polkit-agent")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            self.polkit_child = Some(child);
        }
    }

    pub(super) fn stop_polkit_agent(&mut self) {
        if let Some(mut child) = self.polkit_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn should_exit(&self) -> bool {
        self.exit
    }

    pub fn request_exit(&mut self) {
        self.exit = true;
    }

    /// Explicitly destroys active timers, per-output surfaces, extension proxies, and `wl_shm` pools.
    pub fn shutdown(&mut self) {
        self.teardown_session_lock(false);
        self.stop_live_wallpaper(false);
        self.stop_visualizer();
        self.stop_polkit_agent();
        self.close_notifications_surface();
        self.close_notif_history_popup();
        self.close_osd();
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
        self.close_all_widgets();
        self.close_launcher();
        self.close_gallery();
        self.close_greeter();
        remove_caffeine_marker(&self.caffeine_marker_path());
        self.caffeine = false;
        self.cancel_rec_timer();
        self.capture.shutdown();
        self.cancel_clipboard_read();
        self.clipboard.shutdown();
        for (_, kb) in self.keyboards.drain() {
            kb.release();
        }
        for (_, ptr) in self.pointers.drain() {
            ptr.release();
        }
        if let Some(mut handle) = self.privacy_handle.take() {
            handle.shutdown();
        }
        if let Some(mut handle) = self.custom_modules_handle.take() {
            handle.shutdown();
        }
        self.bar_top_layouts.clear();
        self.bar_top_hover.clear();
        self.bar_bottom_layouts.clear();
        self.bar_bottom_hover.clear();
        self.keyboard_focus_surface = None;
        if let Some(ref handle) = self.loop_handle {
            if let Some(token) = self.crossfade_timer.take() {
                handle.remove(token);
            }
            if let Some(token) = self.palette_timer.take() {
                handle.remove(token);
            }
            for token in [
                self.clock_timer.take(),
                self.niri.token.take(),
                self.niri.retry.take(),
                self.system_bus_token.take(),
                self.session_bus_token.take(),
                self.notification_timer.take(),
                self.audio_token.take(),
                self.http_token.take(),
                self.metrics_timer.take(),
                self.rec_timer.take(),
                self.pomodoro_timer.take(),
                self.ping_timer.take(),
                self.widget_bg_token.take(),
            ]
            .into_iter()
            .flatten()
            {
                handle.remove(token);
            }
        }
        self.http_client = None;
        self.pending_http.clear();
        self.mpris.clear();
        if let Some(mut audio) = self.audio_handle.take() {
            audio.shutdown();
        }
        if let Some(mut sessbus) = self.session_bus_handle.take() {
            sessbus.shutdown();
        }
        if let Some(mut sysbus) = self.system_bus_handle.take() {
            sysbus.shutdown();
        }
        let _ = self.notification_stack.clear_all();
        self.tray.clear();
        self.metrics_timer = None;
        self.system_bus_token = None;
        self.session_bus_token = None;
        self.notification_timer = None;
        self.audio_token = None;
        self.crossfade_timer = None;
        self.palette_timer = None;
        self.palette_transition = None;
        self.loop_handle = None;
        self.surfaces.clear();
        self.wallpaper.shutdown();
        self.output_ids.clear();
        if let Some((frac_mgr, viewporter)) = self.fractional_scaling.take() {
            frac_mgr.destroy();
            viewporter.destroy();
        }
        self.destroy_all_night_light_controls();
        if let Some(gamma_mgr) = self.gamma_control_manager.take() {
            gamma_mgr.destroy();
        }
        for (_, rel) in self.relative_pointers.drain() {
            rel.destroy();
        }
        if let Some(rel_mgr) = self.relative_pointer_manager.take() {
            rel_mgr.destroy();
        }
        if let Some(lock_mgr) = self.session_lock_manager.take() {
            lock_mgr.destroy();
        }
    }
}

impl Drop for WaylandState {
    fn drop(&mut self) {
        self.shutdown();
    }
}

delegate_registry!(WaylandState);
smithay_client_toolkit::delegate_dispatch2!(WaylandState);
