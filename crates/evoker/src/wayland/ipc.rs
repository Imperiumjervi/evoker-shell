//! Unix IPC request dispatch, config reload, wallpaper application, and palette export.

use super::reload::dir_files_size_bytes;
use super::*;

impl WaylandState {
    /// Dispatches a validated [`IpcRequest`] against live daemon state (`0` panics).
    pub fn handle_ipc_request(
        &mut self,
        request: IpcRequest,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        if self.session_lock.is_some()
            && !matches!(
                request,
                IpcRequest::Ping | IpcRequest::Status | IpcRequest::Lock
            )
        {
            return IpcResponse::error("command blocked while session is locked");
        }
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
            IpcRequest::Launcher { action, tab, style } => {
                self.handle_launcher_ipc(action, tab, style)
            }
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
            IpcRequest::Greeter { action } => self.handle_greeter_ipc(action),
            IpcRequest::NightLight { action } => self.handle_night_light_ipc(action, stderr),
            IpcRequest::Custom { action, id } => match action {
                CustomModuleAction::Refresh => {
                    if let Some(ref handle) = self.custom_modules_handle {
                        handle.refresh(id.as_deref());
                    }
                    IpcResponse::ok()
                }
            },
            IpcRequest::Gaming { action } => self.handle_gaming_ipc(action),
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
                .map_err(|err| err.to_string())?
                .with_accent_override(self.config.palette.accent),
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
                dnd: self.gaming.persisted_dnd(self.dnd),
                palette_scheme: self.palette_scheme_override,
                night_light_enabled: self.night_light_enabled_override,
                night_light_temp: self.night_light_temp_override,
                palette_profile: self.palette_profile_override,
                favorite_wallpapers: self.favorite_wallpapers.clone(),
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
        let accent = self.config.palette.accent;
        let base = match self.config.palette.mode {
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
        }?;
        Ok(base.with_accent_override(accent))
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
            PaletteProfileAction::Neon => self.set_palette_profile(PaletteProfile::Neon, stderr),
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
}
