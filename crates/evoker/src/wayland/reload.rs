//! Config reload, palette transitions, crossfade timers, and palette export hooks.

use super::*;
use crate::modules::themed_apps::sync_active_optin_apps_with_tui;

impl WaylandState {
    pub(super) fn handle_reload(&mut self, stderr: &mut dyn io::Write) -> IpcResponse {
        self.reload_config_full(stderr, true, true)
    }

    pub(super) fn reload_config_inner(
        &mut self,
        stderr: &mut dyn io::Write,
        sync_idle_if_changed: bool,
    ) -> IpcResponse {
        self.reload_config_full(stderr, sync_idle_if_changed, false)
    }

    pub(super) fn reload_config_full(
        &mut self,
        stderr: &mut dyn io::Write,
        sync_idle_if_changed: bool,
        force_rebuild_bars: bool,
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

        // Decode any new `wallpaper.current` without letting a missing/unreadable wallpaper
        // abort reloading bars, profiles, palette, or language from disk.
        let configured_wp = new_cfg.wallpaper.current.trim().to_owned();
        let pending_wp = if configured_wp.is_empty() {
            None
        } else {
            match expand_tilde(&configured_wp, self.home_dir.as_deref()) {
                Ok(expanded) => {
                    let resolved = std::fs::canonicalize(&expanded).unwrap_or(expanded);
                    if self.wallpaper.current_path() != Some(resolved.as_path()) {
                        match decode_image(&resolved) {
                            Ok(decoded) => Some((resolved, decoded)),
                            Err(err) => {
                                let _ = writeln!(
                                    stderr,
                                    "{}: warning: reload failed decoding `wallpaper.current`: {err}",
                                    evoker_core::APP_ID
                                );
                                None
                            }
                        }
                    } else {
                        None
                    }
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: reload invalid `wallpaper.current`: {err}",
                        evoker_core::APP_ID
                    );
                    None
                }
            }
        };

        let prev_bars = self.config.bars.clone();
        let idle_changed = self.config.idle != new_cfg.idle;
        let effects_changed = self.config.effects != new_cfg.effects;
        let system_changed = self.config.system != new_cfg.system
            || self.config.general.terminal != new_cfg.general.terminal;
        let widgets_enabled_changed = self.config.widgets.enabled != new_cfg.widgets.enabled;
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
        if force_rebuild_bars {
            self.bar_visibility = BarVisibility::new(self.config.bars.always_visible);
            self.refresh_pinned_apps_cache();
            self.apply_bar_geometry();
            self.sync_metrics_timer();
            if prev_bars.show_privacy_indicators != self.config.bars.show_privacy_indicators
                || prev_bars.show_cam_indicator != self.config.bars.show_cam_indicator
            {
                self.start_privacy();
            }
            if prev_bars.custom_modules != self.config.bars.custom_modules {
                self.start_custom_modules();
            }
        } else {
            self.apply_bars_update(&prev_bars);
            self.sync_metrics_timer();
        }
        if self.config.general.animations == AnimationsMode::Off {
            self.cancel_crossfade_timer();
            self.wallpaper.finish_crossfade();
            self.cancel_gallery_slide_timer();
        }
        if let Some(ref mut gallery) = self.gallery {
            gallery.state.set_animations(self.config.general.animations);
            gallery.surface.redraw.mark_dirty();
        }
        fn update_margin(surface: &mut OutputSurface, t: i32, r: i32, b: i32, l: i32) {
            if let Some(ref layer) = surface.layer {
                layer.set_margin(t, r, b, l);
                layer.commit();
            }
            surface.redraw.mark_dirty();
        }
        fn update_placement(
            surface: &mut OutputSurface,
            placement: super::popup_anchor::PopupPlacement,
        ) {
            if let Some(ref layer) = surface.layer {
                layer.set_anchor(placement.anchor);
                layer.set_margin(
                    placement.margin.0,
                    placement.margin.1,
                    placement.margin.2,
                    placement.margin.3,
                );
                layer.commit();
            }
            surface.redraw.mark_dirty();
        }
        let right_inset = self.effective_right_bar_inset();
        let left_inset = self.effective_left_bar_inset();
        let bottom_margin = self.effective_bottom_bar_inset().saturating_add(8);
        let top_margin = self.effective_top_bar_inset().saturating_add(4);
        if let Some(ref mut launcher) = self.launcher {
            match compute_launcher_geometry(launcher.state.style(), None).placement {
                LauncherPlacement::Bottom => {
                    update_margin(&mut launcher.surface, 0, 0, bottom_margin, 0);
                }
                LauncherPlacement::Top => {
                    update_margin(&mut launcher.surface, top_margin, 0, 0, 0);
                }
                LauncherPlacement::Center => {
                    update_margin(&mut launcher.surface, 0, 0, 0, 0);
                }
            }
        }
        if let Some(output_id) = self.power_popup.as_ref().map(|p| p.output_id) {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::PowerProfile,
                (POWER_POPUP_WIDTH, POWER_POPUP_HEIGHT),
                POWER_POPUP_TOP_GAP,
                PopupFallback::TopRight {
                    top_margin: self.power_popup_top_margin(),
                    right_margin: POWER_POPUP_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.power_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some((output_id, size)) = self
            .quick_panel
            .as_ref()
            .map(|p| (p.output_id, p.requested_size))
        {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::QuickPanel,
                size,
                QUICK_PANEL_TOP_GAP,
                PopupFallback::TopRight {
                    top_margin: self.quick_panel_top_margin(),
                    right_margin: QUICK_PANEL_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.quick_panel {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some((output_id, size)) = self
            .tray_popup
            .as_ref()
            .map(|p| (p.output_id, p.requested_size))
        {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Tray,
                size,
                TRAY_POPUP_TOP_GAP,
                PopupFallback::TopRight {
                    top_margin: self.tray_popup_top_margin(),
                    right_margin: TRAY_POPUP_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.tray_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        let osd_margin = self.osd_top_margin();
        if let Some(ref mut osd) = self.osd {
            update_margin(&mut osd.surface, osd_margin, 0, 0, 0);
        }
        let notif_margin = self.notifications_top_margin();
        let notif_right = NOTIF_RIGHT_MARGIN.saturating_add(right_inset);
        if let Some(ref mut notif) = self.notifications {
            update_margin(&mut notif.surface, notif_margin, notif_right, 0, 0);
        }
        if let Some((output_id, size)) = self
            .notif_history_popup
            .as_ref()
            .map(|p| (p.output_id, p.requested_size))
        {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Notifications,
                size,
                NOTIF_HISTORY_TOP_GAP,
                PopupFallback::TopRight {
                    top_margin: self
                        .effective_top_bar_inset()
                        .saturating_add(NOTIF_HISTORY_TOP_GAP),
                    right_margin: NOTIF_HISTORY_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.notif_history_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some(output_id) = self.media_popup.as_ref().map(|p| p.output_id) {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Media,
                (MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT),
                MEDIA_POPUP_BOTTOM_GAP,
                PopupFallback::BottomCenter {
                    bottom_margin: self.media_popup_bottom_margin(),
                },
            );
            if let Some(ref mut popup) = self.media_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some(output_id) = self.lyrics_popup.as_ref().map(|p| p.output_id) {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Media,
                (LYRICS_POPUP_WIDTH, LYRICS_POPUP_HEIGHT),
                LYRICS_POPUP_BOTTOM_GAP,
                PopupFallback::BottomCenter {
                    bottom_margin: self.lyrics_popup_bottom_margin(),
                },
            );
            if let Some(ref mut popup) = self.lyrics_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some(output_id) = self.calendar_popup.as_ref().map(|p| p.output_id) {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Clock,
                (CALENDAR_POPUP_WIDTH, CALENDAR_POPUP_HEIGHT),
                CALENDAR_POPUP_TOP_GAP,
                PopupFallback::TopRight {
                    top_margin: self.calendar_popup_top_margin(),
                    right_margin: CALENDAR_POPUP_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.calendar_popup {
                popup.state.first_weekday = self.config.calendar.first_weekday;
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some((output_id, size)) = self
            .audio_popup
            .as_ref()
            .map(|p| (p.output_id, p.requested_size))
        {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Audio,
                size,
                AUDIO_POPUP_BOTTOM_GAP,
                PopupFallback::BottomRight {
                    bottom_margin: self.audio_popup_bottom_margin(),
                    right_margin: AUDIO_POPUP_RIGHT_MARGIN.saturating_add(right_inset),
                },
            );
            if let Some(ref mut popup) = self.audio_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        if let Some((output_id, size)) = self
            .metrics_popup
            .as_ref()
            .map(|p| (p.output_id, p.requested_size))
        {
            let placement = self.resolve_popup_placement(
                output_id,
                PopupTrigger::Metrics,
                size,
                METRICS_POPUP_BOTTOM_GAP,
                PopupFallback::BottomLeft {
                    bottom_margin: self.metrics_popup_bottom_margin(),
                    left_margin: METRICS_POPUP_LEFT_MARGIN.saturating_add(left_inset),
                },
            );
            if let Some(ref mut popup) = self.metrics_popup {
                update_placement(&mut popup.surface, placement);
            }
        }
        self.reconfigure_widgets();
        if widgets_enabled_changed {
            let gaming_hides = self.gaming.is_active() && self.config.gaming.hide_widgets;
            for kind in WidgetKind::ALL {
                if self.config.widgets.enabled.contains(&kind) && !gaming_hides {
                    let _ = self.show_widget(kind);
                } else {
                    self.hide_widget(kind);
                }
            }
        }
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
            && system_changed
            && let Some(ref paths) = self.paths
            && let Err(err) = crate::sources::system_manager::sync_niri_system(
                &self.config.system,
                &self.config.general.terminal,
                paths,
            )
        {
            let _ = writeln!(
                stderr,
                "{}: warning: failed syncing niri-system.kdl: {err}",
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

        if let Some((resolved, decoded)) = pending_wp {
            let animate = self.config.general.animations == AnimationsMode::Short;
            match self.wallpaper.apply_wallpaper(
                resolved,
                &decoded,
                animate,
                self.palette.bg,
                Instant::now(),
            ) {
                Ok(true) => self.schedule_crossfade_timer(),
                Ok(false) => self.cancel_crossfade_timer(),
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: reload failed applying wallpaper: {err}",
                        evoker_core::APP_ID
                    );
                }
            }
        }
        self.sync_live_wallpaper(stderr);
        self.sync_visualizer();
        self.sync_polkit_agent();

        self.refresh_pinned_apps_cache();
        if let Ok(next_palette) = self.resolve_active_palette() {
            self.start_palette_transition(next_palette);
        }
        self.sync_quick_panel();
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
            let frame_style = self.config.tui.frame_style;
            // Run palette JSON write, opt-in app theme sync, and user hook off-thread so
            // wallpaper crossfades and UI palette transitions never stall on disk I/O.
            let _ = std::thread::Builder::new()
                .name("evoker-palette-sync".to_owned())
                .spawn(move || {
                    if write_palette_json_atomic(&cache_dir, &palette).is_ok() {
                        sync_active_optin_apps_with_tui(&palette, frame_style);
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
    let target = cache_dir.join("palette.json");
    let payload = palette_to_json(palette);
    evoker_core::write_atomic_0600(&target, payload.as_bytes())?;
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
