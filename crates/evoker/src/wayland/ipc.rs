//! Unix IPC request dispatch, config reload, wallpaper application, and palette export.

use super::*;
use crate::modules::themed_apps::sync_active_optin_apps;

impl WaylandState {
    /// Dispatches a validated [`IpcRequest`] against live daemon state (`0` panics).
    pub fn handle_ipc_request(
        &mut self,
        request: IpcRequest,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match request {
            IpcRequest::Ping => IpcResponse::pong(),
            IpcRequest::Status => {
                if self.capture.is_recording() {
                    self.poll_capture_and_sync(stderr);
                }
                let outputs = self.tracker.len();
                let current_wp = self
                    .wallpaper
                    .current_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let caches = CacheSizesBytes {
                    tray_icons: self.tray.icon_cache_bytes(),
                    wallpaper_buffers: self.wallpaper.heap_buffer_bytes(),
                    thumbs_cache: self
                        .paths
                        .as_ref()
                        .map_or(0, |paths| dir_files_size_bytes(&paths.thumbs_dir())),
                    http_cache: self
                        .paths
                        .as_ref()
                        .map_or(0, |paths| dir_files_size_bytes(&paths.http_cache_dir())),
                };
                IpcResponse::status(outputs, current_wp, self.config.palette.mode)
                    .with_caches(caches)
                    .with_recording(self.capture.is_recording())
            }
            IpcRequest::Quit => {
                if self.session_lock.is_some() {
                    return IpcResponse::error("cannot quit while session is locked");
                }
                self.request_exit();
                IpcResponse::ok()
            }
            IpcRequest::WallpaperSet { path } => self.handle_wallpaper_set(&path, stderr),
            IpcRequest::PaletteRefresh => self.handle_palette_refresh(),
            IpcRequest::PaletteScheme { action } => self.handle_palette_scheme_ipc(action, stderr),
            IpcRequest::PaletteProfile { action } => {
                self.handle_palette_profile_ipc(action, stderr)
            }
            IpcRequest::Reload => self.handle_reload(stderr),
            IpcRequest::BarToggle { target } => self.handle_bar_toggle(target),
            IpcRequest::Gallery { action } => self.handle_gallery_ipc(action),
            IpcRequest::Launcher { action, tab } => self.handle_launcher_ipc(action, tab),
            IpcRequest::Clip { action } => self.handle_clip_ipc(action),
            IpcRequest::Osd {
                action,
                kind,
                value,
                profile,
            } => self.handle_osd_ipc(action, kind, value, profile),
            IpcRequest::Notifications { action } => self.handle_notifications_ipc(action),
            IpcRequest::PowerProfile { action, profile } => {
                self.handle_power_profile_ipc(action, profile)
            }
            IpcRequest::Power { action } => self.handle_power_ipc(action),
            IpcRequest::Media { action } => self.handle_media_ipc(action),
            IpcRequest::Lyrics { action } => self.handle_lyrics_ipc(action),
            IpcRequest::Quick { action } => self.handle_quick_ipc(action),
            IpcRequest::Dnd { action } => self.handle_dnd_ipc(action, stderr),
            IpcRequest::Caffeine { action } => self.handle_caffeine_ipc(action),
            IpcRequest::Wifi { action } => self.handle_wifi_ipc(action),
            IpcRequest::Bluetooth { action } => self.handle_bluetooth_ipc(action),
            IpcRequest::Calendar { action } => self.handle_calendar_ipc(action),
            IpcRequest::Weather { action } => self.handle_weather_ipc(action),
            IpcRequest::Audio { action } => self.handle_audio_ipc(action),
            IpcRequest::Metrics { action } => self.handle_metrics_ipc(action),
            IpcRequest::Cap { action } => self.handle_cap_ipc(action, stderr),
            IpcRequest::Rec { action } => self.handle_rec_ipc(action, stderr),
            IpcRequest::Widget { action } => self.handle_widget_ipc(action),
            IpcRequest::Settings { action } => self.handle_settings_ipc(action),
            IpcRequest::ThemedApps { action } => self.handle_themed_apps_ipc(action),
            IpcRequest::Monitors { action } => self.handle_monitors_ipc(action),
            IpcRequest::Keybinds { action } => self.handle_keybinds_ipc(action),
            IpcRequest::NightLight { action } => self.handle_night_light_ipc(action, stderr),
            IpcRequest::Lock => match self.start_session_lock(stderr) {
                Ok(()) => IpcResponse::ok(),
                Err(err) => IpcResponse::error(err),
            },
        }
    }

    pub(super) fn handle_wallpaper_set(
        &mut self,
        raw_path: &str,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        let expanded = match expand_tilde(raw_path, self.home_dir.as_deref()) {
            Ok(p) => p,
            Err(err) => return IpcResponse::error(err.to_string()),
        };
        let resolved_path = std::fs::canonicalize(&expanded).unwrap_or(expanded);
        match self.apply_wallpaper_path(resolved_path, stderr) {
            Ok(palette_updated) => IpcResponse::wallpaper_set(palette_updated),
            Err(err) => IpcResponse::error(err),
        }
    }

    pub(super) fn apply_wallpaper_path(
        &mut self,
        resolved_path: PathBuf,
        stderr: &mut dyn io::Write,
    ) -> Result<bool, String> {
        let decoded = decode_image(&resolved_path).map_err(|err| err.to_string())?;
        self.apply_wallpaper_decoded(resolved_path, decoded, stderr)
    }

    pub(super) fn apply_wallpaper_decoded(
        &mut self,
        resolved_path: PathBuf,
        decoded: DecodedImage,
        stderr: &mut dyn io::Write,
    ) -> Result<bool, String> {
        let auto_palette = if self.config.palette.mode == PaletteMode::Auto {
            Some(
                extract_palette_from_decoded_with_options(
                    &decoded,
                    self.config.palette.scheme,
                    self.config.palette.profile,
                )
                .map_err(|err| err.to_string())?,
            )
        } else {
            None
        };

        let animate = self.config.general.animations == AnimationsMode::Short;
        match self.wallpaper.apply_wallpaper(
            resolved_path.clone(),
            &decoded,
            animate,
            self.palette.bg,
            Instant::now(),
        ) {
            Ok(needs_timer) => {
                drop(decoded);
                trim_allocator_heap();
                if needs_timer {
                    self.schedule_crossfade_timer();
                } else {
                    self.cancel_crossfade_timer();
                }
            }
            Err(err) => return Err(err.to_string()),
        }

        let palette_updated = if let Some(next_palette) = auto_palette {
            self.start_palette_transition(next_palette);
            true
        } else {
            false
        };

        self.save_shell_state(Some(resolved_path), stderr);

        Ok(palette_updated)
    }

    pub(super) fn save_shell_state(
        &self,
        wallpaper_override: Option<PathBuf>,
        stderr: &mut dyn io::Write,
    ) {
        if let Some(ref paths) = self.paths {
            let last_wallpaper =
                wallpaper_override.or_else(|| self.wallpaper.current_path().map(Path::to_path_buf));
            let persisted = ShellState {
                last_wallpaper,
                dnd: self.dnd,
                palette_scheme: self.palette_scheme_override,
                night_light_enabled: self.night_light_enabled_override,
                night_light_temp: self.night_light_temp_override,
                palette_profile: self.palette_profile_override,
            };
            if let Err(err) = persisted.save(paths) {
                let _ = writeln!(
                    stderr,
                    "{}: warning: failed saving state.toml (`{}`): {err}",
                    evoker_core::APP_ID,
                    paths.state_file().display()
                );
            }
        }
    }

    pub(super) fn effective_palette_is_light(&self) -> bool {
        self.palette_transition
            .as_ref()
            .map_or_else(|| self.palette.is_light(), |tr| tr.to.is_light())
    }

    pub(super) fn resolve_active_palette(&self) -> Result<Palette, String> {
        let scheme = self.config.palette.scheme;
        let profile = self.config.palette.profile;
        match self.config.palette.mode {
            PaletteMode::Fixed => Ok(Palette::fixed_for_options(
                self.config.palette.fixed,
                scheme,
                profile,
            )),
            PaletteMode::Auto => {
                if let Some(path) = self.wallpaper.current_path().map(Path::to_path_buf) {
                    decode_image(&path)
                        .and_then(|img| {
                            extract_palette_from_decoded_with_options(&img, scheme, profile)
                        })
                        .map_err(|err| err.to_string())
                } else {
                    Ok(Palette::fallback_accessible_for_options(scheme, profile))
                }
            }
        }
    }

    pub(super) fn set_palette_scheme(
        &mut self,
        scheme: PaletteScheme,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        self.config.palette.scheme = scheme;
        self.palette_scheme_override = Some(scheme);
        self.save_shell_state(None, stderr);
        match self.resolve_active_palette() {
            Ok(next_palette) => {
                self.start_palette_transition(next_palette);
                self.sync_quick_panel();
                IpcResponse::palette_scheme(scheme)
            }
            Err(err) => IpcResponse::error(err),
        }
    }

    pub(super) fn toggle_palette_scheme(&mut self, stderr: &mut dyn io::Write) -> IpcResponse {
        let next = if self.effective_palette_is_light() {
            PaletteScheme::Dark
        } else {
            PaletteScheme::Light
        };
        self.set_palette_scheme(next, stderr)
    }

    pub(super) fn handle_palette_scheme_ipc(
        &mut self,
        action: PaletteSchemeAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match action {
            PaletteSchemeAction::Status => IpcResponse::palette_scheme(self.config.palette.scheme),
            PaletteSchemeAction::Auto => self.set_palette_scheme(PaletteScheme::Auto, stderr),
            PaletteSchemeAction::Dark => self.set_palette_scheme(PaletteScheme::Dark, stderr),
            PaletteSchemeAction::Light => self.set_palette_scheme(PaletteScheme::Light, stderr),
            PaletteSchemeAction::Toggle => self.toggle_palette_scheme(stderr),
        }
    }

    pub(super) fn set_palette_profile(
        &mut self,
        profile: PaletteProfile,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        self.config.palette.profile = profile;
        self.palette_profile_override = Some(profile);
        self.save_shell_state(None, stderr);
        match self.resolve_active_palette() {
            Ok(next_palette) => {
                self.start_palette_transition(next_palette);
                self.sync_quick_panel();
                IpcResponse::palette_profile(profile)
            }
            Err(err) => IpcResponse::error(err),
        }
    }

    pub(super) fn handle_palette_profile_ipc(
        &mut self,
        action: PaletteProfileAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match action {
            PaletteProfileAction::Status => {
                IpcResponse::palette_profile(self.config.palette.profile)
            }
            PaletteProfileAction::Auto => self.set_palette_profile(PaletteProfile::Auto, stderr),
            PaletteProfileAction::Vivid => self.set_palette_profile(PaletteProfile::Vivid, stderr),
            PaletteProfileAction::Wide => self.set_palette_profile(PaletteProfile::Wide, stderr),
            PaletteProfileAction::Monochrome => {
                self.set_palette_profile(PaletteProfile::Monochrome, stderr)
            }
            PaletteProfileAction::Cycle => {
                self.set_palette_profile(self.config.palette.profile.next(), stderr)
            }
        }
    }

    pub(super) fn handle_palette_refresh(&mut self) -> IpcResponse {
        match self.resolve_active_palette() {
            Ok(next_palette) => {
                self.start_palette_transition(next_palette);
                self.sync_quick_panel();
                IpcResponse::ok()
            }
            Err(err) => IpcResponse::error(err),
        }
    }

    pub(super) fn handle_reload(&mut self, stderr: &mut dyn io::Write) -> IpcResponse {
        self.reload_config_inner(stderr, true)
    }

    pub(super) fn reload_config_inner(
        &mut self,
        stderr: &mut dyn io::Write,
        sync_idle_if_changed: bool,
    ) -> IpcResponse {
        let new_cfg = match self.paths.as_ref().map(EvokerPaths::config_file) {
            Some(cfg_file) if cfg_file.is_file() => match Config::from_file(&cfg_file) {
                Ok(cfg) => cfg,
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: reload rejected invalid config.toml: {err}",
                        evoker_core::APP_ID
                    );
                    return IpcResponse::error(err.to_string());
                }
            },
            _ => Config::default(),
        };

        let prev_bars = self.config.bars.clone();
        let idle_changed = self.config.idle != new_cfg.idle;
        let effects_changed = self.config.effects != new_cfg.effects;
        let _ = evoker_core::i18n::set_language(new_cfg.general.language);
        self.config = new_cfg;
        let cleared_scheme = self.palette_scheme_override.take().is_some();
        let cleared_profile = self.palette_profile_override.take().is_some();
        let cleared_nl_en = self.night_light_enabled_override.take().is_some();
        let cleared_nl_tmp = self.night_light_temp_override.take().is_some();
        if cleared_scheme || cleared_profile || cleared_nl_en || cleared_nl_tmp {
            self.save_shell_state(None, stderr);
        }
        self.sync_night_light_outputs();
        if self.clipboard_history.reconfigure(
            self.config.clipboard.max_entries,
            self.config.clipboard.max_entry_bytes,
        ) {
            self.sync_open_launcher_clipboard();
        }
        self.apply_bars_update(&prev_bars);
        self.sync_metrics_timer();
        if self.config.general.animations == AnimationsMode::Off {
            self.cancel_crossfade_timer();
            self.wallpaper.finish_crossfade();
            self.cancel_gallery_slide_timer();
        }
        if let Some(ref mut gallery) = self.gallery {
            gallery.state.set_animations(self.config.general.animations);
            gallery.surface.redraw.mark_dirty();
        }
        if let Some(ref mut launcher) = self.launcher {
            if let Some(ref layer) = launcher.surface.layer {
                let bottom_margin = i32::from(self.config.bars.height).saturating_add(8);
                layer.set_margin(0, 0, bottom_margin, 0);
                layer.commit();
            }
            launcher.surface.redraw.mark_dirty();
        }
        let popup_margin = self.power_popup_top_margin();
        if let Some(ref mut popup) = self.power_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(popup_margin, POWER_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let quick_margin = self.quick_panel_top_margin();
        if let Some(ref mut popup) = self.quick_panel {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(quick_margin, QUICK_PANEL_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let tray_margin = self.tray_popup_top_margin();
        if let Some(ref mut popup) = self.tray_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(tray_margin, TRAY_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let osd_margin = self.osd_top_margin();
        if let Some(ref mut osd) = self.osd {
            if let Some(ref layer) = osd.surface.layer {
                layer.set_margin(osd_margin, 0, 0, 0);
                layer.commit();
            }
            osd.surface.redraw.mark_dirty();
        }
        let media_margin = self.media_popup_bottom_margin();
        if let Some(ref mut popup) = self.media_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, media_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let lyrics_margin = self.lyrics_popup_bottom_margin();
        if let Some(ref mut popup) = self.lyrics_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, lyrics_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let cal_margin = self.calendar_popup_top_margin();
        if let Some(ref mut popup) = self.calendar_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(cal_margin, CALENDAR_POPUP_RIGHT_MARGIN, 0, 0);
                layer.commit();
            }
            popup.state.first_weekday = self.config.calendar.first_weekday;
            popup.surface.redraw.mark_dirty();
        }
        let audio_margin = self.audio_popup_bottom_margin();
        if let Some(ref mut popup) = self.audio_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, AUDIO_POPUP_RIGHT_MARGIN, audio_margin, 0);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        let metrics_margin = self.metrics_popup_bottom_margin();
        if let Some(ref mut popup) = self.metrics_popup {
            if let Some(ref layer) = popup.surface.layer {
                layer.set_margin(0, 0, metrics_margin, METRICS_POPUP_LEFT_MARGIN);
                layer.commit();
            }
            popup.surface.redraw.mark_dirty();
        }
        self.reconfigure_widgets();
        if let Some(ref cache) = self.http_cache {
            self.weather.sync_config(&self.config.weather, cache);
        }
        let _ = self
            .mpris
            .set_priority(self.config.media.player_priority.clone());
        self.lyrics_cache = self.paths.as_ref().map(|p| {
            LyricsCache::new(
                p.cache_dir.join("lyrics"),
                self.config.lyrics.cache_max_entries,
            )
        });
        if sync_idle_if_changed
            && effects_changed
            && let Some(ref paths) = self.paths
            && let Err(err) =
                crate::sources::effects::sync_niri_effects(&self.config.effects, paths)
        {
            let _ = writeln!(
                stderr,
                "{}: warning: failed syncing niri-effects.kdl: {err}",
                evoker_core::APP_ID
            );
        }
        if sync_idle_if_changed
            && idle_changed
            && let Some(ref paths) = self.paths
            && let Err(err) = crate::sources::idle::sync_swayidle(&self.config.idle, paths)
        {
            let _ = writeln!(
                stderr,
                "{}: warning: failed to sync swayidle.conf: {err}",
                evoker_core::APP_ID
            );
        }

        let configured_wp = self.config.wallpaper.current.trim().to_owned();
        if !configured_wp.is_empty() {
            match expand_tilde(&configured_wp, self.home_dir.as_deref()) {
                Ok(expanded) => {
                    let resolved = std::fs::canonicalize(&expanded).unwrap_or(expanded);
                    if self.wallpaper.current_path() != Some(resolved.as_path()) {
                        match decode_image(&resolved) {
                            Ok(decoded) => {
                                let animate =
                                    self.config.general.animations == AnimationsMode::Short;
                                match self.wallpaper.apply_wallpaper(
                                    resolved,
                                    &decoded,
                                    animate,
                                    self.palette.bg,
                                    Instant::now(),
                                ) {
                                    Ok(true) => self.schedule_crossfade_timer(),
                                    Ok(false) => self.cancel_crossfade_timer(),
                                    Err(err) => return IpcResponse::error(err.to_string()),
                                }
                            }
                            Err(err) => {
                                let _ = writeln!(
                                    stderr,
                                    "{}: warning: reload failed decoding `wallpaper.current`: {err}",
                                    evoker_core::APP_ID
                                );
                                return IpcResponse::error(err.to_string());
                            }
                        }
                    }
                }
                Err(err) => return IpcResponse::error(err.to_string()),
            }
        }

        if let Ok(next_palette) = self.resolve_active_palette() {
            self.start_palette_transition(next_palette);
            self.sync_quick_panel();
        }
        self.mark_all_bars_dirty();

        IpcResponse::ok()
    }

    pub(super) fn cancel_crossfade_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.crossfade_timer.take()) {
            handle.remove(token);
        }
    }

    pub(super) fn schedule_crossfade_timer(&mut self) {
        self.cancel_crossfade_timer();
        let Some(ref handle) = self.loop_handle else {
            self.wallpaper.finish_crossfade();
            return;
        };
        match handle.insert_source(
            Timer::from_duration(VSYNC_FALLBACK_INTERVAL),
            |_deadline, _meta, state| {
                if !state.wallpaper.is_crossfading() {
                    state.crossfade_timer = None;
                    return TimeoutAction::Drop;
                }
                if state.wallpaper.tick_crossfade(Instant::now()) {
                    TimeoutAction::ToDuration(VSYNC_FALLBACK_INTERVAL)
                } else {
                    state.crossfade_timer = None;
                    TimeoutAction::Drop
                }
            },
        ) {
            Ok(token) => {
                self.crossfade_timer = Some(token);
            }
            Err(_) => {
                self.wallpaper.finish_crossfade();
            }
        }
    }

    pub(super) fn cancel_palette_timer(&mut self) {
        if let (Some(handle), Some(token)) = (&self.loop_handle, self.palette_timer.take()) {
            handle.remove(token);
        }
        self.palette_transition = None;
    }

    pub(super) fn export_palette_and_notify(&mut self, palette: Palette) {
        if self.last_exported_palette == Some(palette) {
            return;
        }
        self.last_exported_palette = Some(palette);
        if let Some(ref paths) = self.paths {
            let cache_dir = paths.cache_dir.clone();
            let config_dir = paths.config_dir.clone();
            // Run palette JSON write, opt-in app theme sync, and user hook off-thread so
            // wallpaper crossfades and UI palette transitions never stall on disk I/O.
            let _ = std::thread::Builder::new()
                .name("evoker-palette-sync".to_owned())
                .spawn(move || {
                    if write_palette_json_atomic(&cache_dir, &palette).is_ok() {
                        sync_active_optin_apps(&palette);
                        run_palette_change_hook(&config_dir);
                    }
                });
        }
    }

    pub(super) fn start_palette_transition(&mut self, target: Palette) {
        self.cancel_palette_timer();
        self.export_palette_and_notify(target);
        let animate = self.config.general.animations == AnimationsMode::Short;
        if !animate || self.palette == target {
            if self.palette != target {
                self.palette = target;
                self.mark_all_bars_dirty();
                self.wallpaper.mark_solid_dirty();
            }
            return;
        }

        let Some(ref handle) = self.loop_handle else {
            self.palette = target;
            self.mark_all_bars_dirty();
            self.wallpaper.mark_solid_dirty();
            return;
        };

        self.palette_transition = Some(PaletteTransition {
            from: self.palette,
            to: target,
            started_at: Instant::now(),
        });

        match handle.insert_source(
            Timer::from_duration(ANIMATION_FRAME_INTERVAL),
            |_deadline, _meta, state| {
                let Some(tr) = state.palette_transition else {
                    state.palette_timer = None;
                    return TimeoutAction::Drop;
                };
                let elapsed = Instant::now().saturating_duration_since(tr.started_at);
                let t = (elapsed.as_secs_f32() / PALETTE_TRANSITION_DURATION.as_secs_f32())
                    .clamp(0.0, 1.0);
                if t >= 1.0 {
                    state.palette = tr.to;
                    state.palette_transition = None;
                    state.palette_timer = None;
                    state.mark_all_bars_dirty();
                    state.wallpaper.mark_solid_dirty();
                    TimeoutAction::Drop
                } else {
                    state.palette = tr.from.lerp(&tr.to, smoothstep(t));
                    state.mark_all_bars_dirty();
                    state.wallpaper.mark_solid_dirty();
                    TimeoutAction::ToDuration(ANIMATION_FRAME_INTERVAL)
                }
            },
        ) {
            Ok(token) => {
                self.palette_timer = Some(token);
            }
            Err(_) => {
                self.palette_transition = None;
                self.palette = target;
                self.mark_all_bars_dirty();
                self.wallpaper.mark_solid_dirty();
            }
        }
    }
}

pub(super) fn dir_files_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

pub(super) fn palette_to_json(palette: &Palette) -> String {
    format!(
        "{{\n  \"bg\": \"{}\",\n  \"surface\": \"{}\",\n  \"chip_bg\": \"{}\",\n  \"border\": \"{}\",\n  \"fg\": \"{}\",\n  \"muted\": \"{}\",\n  \"accent1\": \"{}\",\n  \"accent2\": \"{}\"\n}}\n",
        palette.bg.to_hex(),
        palette.surface.to_hex(),
        palette.chip_bg.to_hex(),
        palette.border.to_hex(),
        palette.fg.to_hex(),
        palette.muted.to_hex(),
        palette.accent1.to_hex(),
        palette.accent2.to_hex(),
    )
}

pub(super) fn write_palette_json_atomic(
    cache_dir: &Path,
    palette: &Palette,
) -> io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    std::fs::create_dir_all(cache_dir)?;
    let target = cache_dir.join("palette.json");
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = cache_dir.join(format!(".palette.json.tmp.{}.{seq}", std::process::id()));
    let payload = palette_to_json(palette);

    let write_res = (|| -> io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    Ok(target)
}

pub(super) fn run_palette_change_hook(config_dir: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    use std::process::{Command, Stdio};

    let sh_hook = config_dir.join("hooks").join("on-palette-change.sh");
    let hook_path = if sh_hook.is_file() {
        sh_hook
    } else {
        config_dir.join("hooks").join("on-palette-change.fish")
    };
    let Ok(meta) = std::fs::metadata(&hook_path) else {
        return;
    };
    if !meta.is_file() || (meta.permissions().mode() & 0o111) == 0 {
        return;
    }

    if let Ok(mut child) = Command::new(&hook_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        let _ = child.wait();
    }
}
