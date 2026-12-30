//! `evoker:settings` TUI modal lifecycle, drawing, and outcome application.

use super::*;

impl WaylandState {
    pub(super) fn draw_settings_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut settings) = self.settings else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut settings.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                settings.layout = draw_settings(
                    pixmap,
                    &mut self.text_engine,
                    &settings.state,
                    &self.palette,
                    scale,
                );
                settings
                    .state
                    .sync_scroll_from_layout(settings.layout.scroll_y, settings.layout.max_scroll);
            },
        )
    }

    pub(super) fn handle_settings_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if let Some(ref mut settings) = self.settings {
                    settings.surface.redraw.mark_dirty();
                    return IpcResponse::visible(true);
                }
                match self.open_settings() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_settings();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.settings.is_some() {
                    self.close_settings();
                    return IpcResponse::visible(false);
                }
                match self.open_settings() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.settings.is_some()),
        }
    }

    pub(super) fn open_settings(&mut self) -> Result<(), String> {
        // Mutual exclusion with launcher, gallery, popups, and the power modal.
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_settings();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for settings".to_owned())?;
        let canonical_cfg = self
            .paths
            .as_ref()
            .map(EvokerPaths::config_file)
            .filter(|p| p.is_file())
            .and_then(|p| Config::from_file(&p).ok())
            .unwrap_or_else(|| self.config.clone());
        let active_profile = canonical_cfg.general.active_profile.clone();
        let mut state = SettingsState::new(canonical_cfg);
        state.set_audio_snapshot(self.build_settings_audio_snapshot());
        state.set_gaming_active(self.gaming.is_active());
        state.set_extras(self.probe_extras_snapshot());
        if let Some(ref paths) = self.paths {
            let slugs = evoker_core::config::list_profile_slugs(&paths.profiles_dir());
            state.set_profiles(slugs, active_profile.as_deref());
        }
        let out_size = self.tracker.get(output_id).and_then(|o| o.logical_size);
        let requested_size = settings_logical_size(out_size, state.tab());
        let surface = self.create_overlay_surface(
            output_id,
            "settings",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        self.settings = Some(SettingsOverlay {
            output_id,
            requested_size,
            surface,
            state,
            layout: SettingsLayout::default(),
        });
        Ok(())
    }

    /// Resizes the `evoker:settings` layer surface to match the active tab's content height.
    fn sync_settings_surface_height(&mut self) {
        let Some((output_id, tab, cur_size)) = self
            .settings
            .as_ref()
            .map(|s| (s.output_id, s.state.tab(), s.requested_size))
        else {
            return;
        };
        let out_size = self.tracker.get(output_id).and_then(|o| o.logical_size);
        let target_size = settings_logical_size(out_size, tab);
        if cur_size != target_size
            && let Some(ref mut settings) = self.settings
        {
            settings.requested_size = target_size;
            if let Some(ref layer) = settings.surface.layer {
                layer.set_size(target_size.0, target_size.1);
                layer.commit();
            }
            settings.surface.redraw.mark_dirty();
        }
    }

    /// Destroys `evoker:settings` and its dedicated `SlotPool`, reverting any unsaved live bar,
    /// accent override, or interface-language preview.
    pub(super) fn close_settings(&mut self) {
        if let Some(settings) = self.settings.take() {
            let baseline = settings.state.baseline();
            let baseline_lang = baseline.general.language;
            let baseline_bars = baseline.bars.clone();
            let baseline_palette = baseline.palette.clone();
            let baseline_tui = baseline.tui;
            if self.config.general.language != baseline_lang {
                self.config.general.language = baseline_lang;
                let _ = evoker_core::i18n::set_language(baseline_lang);
                self.mark_all_bars_dirty();
            }
            if self.config.palette != baseline_palette {
                self.config.palette = baseline_palette;
                if let Ok(restored) = self.resolve_active_palette() {
                    self.start_palette_transition(restored);
                }
            }
            if self.config.tui != baseline_tui {
                self.config.tui = baseline_tui;
                self.mark_all_bars_dirty();
                self.mark_all_overlays_dirty();
            }
            if self.config.bars != baseline_bars {
                let prev = std::mem::replace(&mut self.config.bars, baseline_bars);
                self.apply_bars_update(&prev);
            }
        }
    }

    /// Mirrors unsaved `2:BARRAS`, `1:GENERAL` language, and palette accent/profile changes
    /// directly onto the live UI (and reverts cleanly on Discard / Close).
    pub(super) fn sync_live_bars_preview(&mut self) {
        let Some((
            draft_bars,
            bars_unsaved,
            draft_lang,
            lang_unsaved,
            draft_palette,
            palette_unsaved,
            draft_tui,
            tui_unsaved,
        )) = self.settings.as_ref().map(|s| {
            let d = s.state.draft();
            let b = s.state.baseline();
            (
                d.bars.clone(),
                d.bars != b.bars,
                d.general.language,
                d.general.language != b.general.language,
                d.palette.clone(),
                d.palette != b.palette,
                d.tui,
                d.tui != b.tui,
            )
        })
        else {
            return;
        };
        let mut previewed = false;
        if draft_lang != self.config.general.language {
            self.config.general.language = draft_lang;
            let _ = evoker_core::i18n::set_language(draft_lang);
            self.mark_all_bars_dirty();
            previewed |= lang_unsaved;
        }
        if draft_palette != self.config.palette {
            self.config.palette = draft_palette;
            if let Ok(next_palette) = self.resolve_active_palette() {
                self.start_palette_transition(next_palette);
            }
            previewed |= palette_unsaved;
        }
        if draft_tui != self.config.tui {
            self.config.tui = draft_tui;
            self.mark_all_bars_dirty();
            self.mark_all_overlays_dirty();
            previewed |= tui_unsaved;
        }
        if draft_bars != self.config.bars {
            let prev = std::mem::replace(&mut self.config.bars, draft_bars);
            self.apply_bars_update(&prev);
            previewed |= bars_unsaved;
        }
        if previewed
            && let Some(ref mut settings) = self.settings
            && settings.state.banner().is_none()
        {
            settings.state.set_status(evoker_core::i18n::tr_settings(
                evoker_core::i18n::SettingsKey::BannerLivePreview,
            ));
        }
    }

    pub(super) fn apply_settings_outcome(&mut self, outcome: SettingsOutcome) {
        match outcome {
            SettingsOutcome::None => {}
            SettingsOutcome::Redraw => {
                self.sync_settings_surface_height();
                self.sync_live_bars_preview();
                if let Some(ref mut settings) = self.settings {
                    settings.surface.redraw.mark_dirty();
                }
            }
            SettingsOutcome::Close => self.close_settings(),
            SettingsOutcome::OpenThemedApps => {
                let _ = self.open_themed_apps();
            }
            SettingsOutcome::OpenMonitors => {
                let _ = self.open_monitors_modal();
            }
            SettingsOutcome::OpenKeybinds => {
                let _ = self.open_keybinds_modal();
            }
            SettingsOutcome::PreviewGreeter => {
                let draft_greeter = self.settings.as_ref().map(|s| s.state.draft().greeter);
                if let Some(cfg) = draft_greeter {
                    let _ = self.open_greeter(Some(cfg));
                }
            }
            SettingsOutcome::ApplySelectedProfile => {
                self.apply_selected_settings_profile();
            }
            SettingsOutcome::SaveCurrentProfile => {
                self.save_current_settings_profile();
            }
            SettingsOutcome::UpdateSelectedProfile => {
                self.update_selected_settings_profile();
            }
            SettingsOutcome::ExportSelectedProfile => {
                self.export_selected_settings_profile();
            }
            SettingsOutcome::DeleteSelectedProfile => {
                self.delete_selected_settings_profile();
            }
            SettingsOutcome::AudioAction(act) => {
                self.apply_settings_audio_action(act);
            }
            SettingsOutcome::ToggleGamingMode => {
                let next = !self.gaming.is_active();
                self.set_gaming_mode(next);
            }
            SettingsOutcome::RunExtraOp(op) => {
                self.spawn_extra_op(op);
            }
            SettingsOutcome::RefreshPalette => {
                let resp = self.handle_palette_refresh();
                if let Some(ref mut settings) = self.settings {
                    if resp.ok {
                        settings.state.set_status(evoker_core::i18n::tr(
                            evoker_core::i18n::TextKey::BannerPaletteRefreshed,
                        ));
                    } else {
                        settings.state.set_error(
                            resp.error
                                .unwrap_or_else(|| "error al refrescar paleta".to_owned()),
                        );
                    }
                    settings.surface.redraw.mark_dirty();
                }
            }
            SettingsOutcome::SaveAndApply => {
                let Some((
                    mut draft,
                    baseline_tui_frame,
                    on_idle_tab,
                    on_effects_tab,
                    on_system_tab,
                )) = self.settings.as_ref().map(|s| {
                    (
                        s.state.draft().clone(),
                        s.state.baseline().tui.frame_style,
                        s.state.tab() == SettingsTab::Idle,
                        s.state.tab() == SettingsTab::Effects,
                        s.state.tab() == SettingsTab::System,
                    )
                })
                else {
                    return;
                };
                draft.bars.sync_active_layout_preset();
                if let Err(err) = draft.validate() {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(err.to_string());
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                let Some(config_path) = self.paths.as_ref().map(EvokerPaths::config_file) else {
                    if let Some(ref mut settings) = self.settings {
                        settings
                            .state
                            .set_error("ruta de config.toml no disponible");
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                };
                if let Err(err) = draft.save_atomic(&config_path) {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(err.to_string());
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                let idle_changed = self.config.idle != draft.idle;
                let effects_changed = self.config.effects != draft.effects;
                let system_changed = self.config.system != draft.system
                    || self.config.general.terminal != draft.general.terminal;
                let tui_frame_changed = self.config.tui.frame_style != draft.tui.frame_style
                    || baseline_tui_frame != draft.tui.frame_style;
                let mut stderr = io::stderr();
                let resp = self.reload_config_full(&mut stderr, false, true);
                if !resp.ok {
                    if let Some(ref mut settings) = self.settings {
                        settings.state.set_error(
                            resp.error
                                .unwrap_or_else(|| "error al recargar configuración".to_owned()),
                        );
                        settings.surface.redraw.mark_dirty();
                    }
                    return;
                }
                if tui_frame_changed {
                    let palette = self.palette;
                    let frame_style = self.config.tui.frame_style;
                    let _ = std::thread::Builder::new()
                        .name("evoker-tui-app-sync".to_owned())
                        .spawn(move || {
                            crate::modules::themed_apps::sync_active_optin_apps_with_tui(
                                &palette,
                                frame_style,
                            );
                        });
                }
                let gaming_hides = self.gaming.is_active() && self.config.gaming.hide_widgets;
                for kind in WidgetKind::ALL {
                    if self.config.widgets.enabled.contains(&kind) && !gaming_hides {
                        let _ = self.show_widget(kind);
                    } else {
                        self.hide_widget(kind);
                    }
                }
                let idle_sync = if (idle_changed || on_idle_tab)
                    && let Some(ref paths) = self.paths
                {
                    Some(crate::sources::idle::sync_swayidle(
                        &self.config.idle,
                        paths,
                    ))
                } else {
                    None
                };
                let effects_sync = if (effects_changed || on_effects_tab)
                    && let Some(ref paths) = self.paths
                {
                    Some(crate::sources::effects::sync_niri_effects(
                        &self.config.effects,
                        paths,
                    ))
                } else {
                    None
                };
                let system_sync = if (system_changed || on_system_tab)
                    && let Some(ref paths) = self.paths
                {
                    Some(crate::sources::system_manager::sync_niri_system(
                        &self.config.system,
                        &self.config.general.terminal,
                        paths,
                    ))
                } else {
                    None
                };
                let applied = self.config.clone();
                if let Some(ref mut settings) = self.settings {
                    settings.state.mark_saved(applied);
                    match idle_sync {
                        Some(Ok(crate::sources::idle::IdleSyncStatus::Reloaded)) => {
                            settings
                                .state
                                .set_status(evoker_core::i18n::tr(evoker_core::i18n::TextKey::BannerIdleReloaded));
                        }
                        Some(Ok(crate::sources::idle::IdleSyncStatus::Stopped)) => {
                            settings
                                .state
                                .set_status(evoker_core::i18n::tr(evoker_core::i18n::TextKey::BannerIdleStopped));
                        }
                        Some(Ok(crate::sources::idle::IdleSyncStatus::BinaryMissing)) => {
                            settings
                                .state
                                .set_status(evoker_core::i18n::tr(evoker_core::i18n::TextKey::BannerIdleNoBinary));
                        }
                        Some(Err(err)) => {
                            settings
                                .state
                                .set_error(format!("config.toml saved, swayidle error: {err}"));
                        }
                        None => match effects_sync {
                            Some(Ok(crate::sources::effects::EffectsSyncStatus::ActiveInNiri)) => {
                                settings.state.set_status(evoker_core::i18n::tr(
                                    evoker_core::i18n::TextKey::BannerEffectsApplied,
                                ));
                            }
                            Some(Ok(
                                crate::sources::effects::EffectsSyncStatus::NeedsNiriInclude,
                            )) => {
                                settings.state.set_status(evoker_core::i18n::tr(
                                    evoker_core::i18n::TextKey::BannerEffectsInclude,
                                ));
                            }
                            Some(Ok(crate::sources::effects::EffectsSyncStatus::Disabled)) => {
                                settings.state.set_status(evoker_core::i18n::tr(
                                    evoker_core::i18n::TextKey::BannerEffectsSaved,
                                ));
                            }
                            Some(Err(err)) => {
                                settings.state.set_error(format!(
                                    "config.toml saved, niri-effects.kdl error: {err}"
                                ));
                            }
                            None => match system_sync {
                                Some(Ok(
                                    crate::sources::system_manager::SystemSyncStatus::ActiveInNiri,
                                )) => {
                                    settings.state.set_status(evoker_core::i18n::tr(
                                        evoker_core::i18n::TextKey::BannerSystemApplied,
                                    ));
                                }
                                Some(Ok(
                                    crate::sources::system_manager::SystemSyncStatus::NeedsNiriInclude,
                                )) => {
                                    settings.state.set_status(evoker_core::i18n::tr(
                                        evoker_core::i18n::TextKey::BannerSystemInclude,
                                    ));
                                }
                                Some(Ok(
                                    crate::sources::system_manager::SystemSyncStatus::Disabled,
                                )) => {
                                    settings.state.set_status(evoker_core::i18n::tr(
                                        evoker_core::i18n::TextKey::BannerSystemDisabled,
                                    ));
                                }
                                Some(Err(err)) => {
                                    settings.state.set_error(format!(
                                        "config.toml saved, niri-system.kdl error: {err}"
                                    ));
                                }
                                None => {}
                            },
                        },
                    }
                    settings.surface.redraw.mark_dirty();
                }
            }
        }
    }

    fn apply_selected_settings_profile(&mut self) {
        let Some(slug) = self
            .settings
            .as_ref()
            .and_then(|s| s.state.selected_profile().map(str::to_owned))
        else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let profile = match evoker_core::config::load_profile(&paths.profiles_dir(), &slug) {
            Ok(p) => p,
            Err(err) => {
                if let Some(ref mut settings) = self.settings {
                    settings.state.set_error(err.to_string());
                    settings.surface.redraw.mark_dirty();
                }
                return;
            }
        };
        let config_path = paths.config_file();
        let disk_base = if config_path.is_file() {
            Config::from_file(&config_path).unwrap_or_else(|_| self.config.clone())
        } else {
            self.config.clone()
        };
        if let Err(err) = evoker_core::config::apply_profile_and_save(
            &config_path,
            &paths.backups_dir(),
            &disk_base,
            &profile,
        ) {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(err.to_string());
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        let mut stderr = io::stderr();
        let resp = self.reload_config_full(&mut stderr, false, true);
        if !resp.ok {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(
                    resp.error
                        .unwrap_or_else(|| "error al aplicar perfil".to_owned()),
                );
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        let gaming_hides = self.gaming.is_active() && self.config.gaming.hide_widgets;
        for kind in WidgetKind::ALL {
            if self.config.widgets.enabled.contains(&kind) && !gaming_hides {
                let _ = self.show_widget(kind);
            } else {
                self.hide_widget(kind);
            }
        }
        let _ = crate::sources::effects::sync_niri_effects(&self.config.effects, &paths);
        let palette = self.palette;
        let frame_style = self.config.tui.frame_style;
        let _ = std::thread::Builder::new()
            .name("evoker-profile-tui-sync".to_owned())
            .spawn(move || {
                crate::modules::themed_apps::sync_active_optin_apps_with_tui(&palette, frame_style);
            });
        if let Some(ref mut settings) = self.settings {
            settings.state.mark_saved(self.config.clone());
            settings.state.set_status(format!(
                "{} ({slug})",
                evoker_core::i18n::tr_settings(
                    evoker_core::i18n::SettingsKey::BannerProfileApplied
                )
            ));
            settings.surface.redraw.mark_dirty();
        }
    }

    fn save_current_settings_profile(&mut self) {
        let Some((draft, raw_name)) = self.settings.as_ref().map(|s| {
            (
                s.state.draft().clone(),
                s.state.profile_name().trim().to_owned(),
            )
        }) else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let slug = match evoker_core::config::validate_profile_slug(&raw_name) {
            Ok(valid) => valid.to_owned(),
            Err(err) => {
                if let Some(ref mut settings) = self.settings {
                    settings.state.set_error(err.to_string());
                    settings.surface.redraw.mark_dirty();
                }
                return;
            }
        };
        let profile = evoker_core::config::RiceProfile::from_config(
            &draft,
            evoker_core::config::ProfileMeta {
                name: slug.clone(),
                author: String::new(),
                description: "Saved from Evoker Settings".to_owned(),
                evoker_version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            Some(self.palette),
        );
        if let Err(err) =
            evoker_core::config::save_profile_atomic(&paths.profiles_dir(), &slug, &profile)
        {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(err.to_string());
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        let slugs = evoker_core::config::list_profile_slugs(&paths.profiles_dir());
        if let Some(ref mut settings) = self.settings {
            settings.state.clear_profile_name();
            settings.state.set_profiles(slugs, Some(&slug));
            settings.state.set_status(format!(
                "{} ({slug})",
                evoker_core::i18n::tr_settings(evoker_core::i18n::SettingsKey::BannerProfileSaved)
            ));
            settings.surface.redraw.mark_dirty();
        }
    }

    fn update_selected_settings_profile(&mut self) {
        let Some((draft, slug)) = self.settings.as_ref().and_then(|s| {
            Some((
                s.state.draft().clone(),
                s.state.selected_profile()?.to_owned(),
            ))
        }) else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let prev_meta = evoker_core::config::load_profile(&paths.profiles_dir(), &slug)
            .ok()
            .map(|p| p.meta)
            .unwrap_or_else(|| evoker_core::config::ProfileMeta {
                name: slug.clone(),
                author: String::new(),
                description: "Saved from Evoker Settings".to_owned(),
                evoker_version: env!("CARGO_PKG_VERSION").to_owned(),
            });
        let profile = evoker_core::config::RiceProfile::from_config(
            &draft,
            evoker_core::config::ProfileMeta {
                name: slug.clone(),
                ..prev_meta
            },
            Some(self.palette),
        );
        if let Err(err) =
            evoker_core::config::save_profile_atomic(&paths.profiles_dir(), &slug, &profile)
        {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(err.to_string());
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        if let Some(ref mut settings) = self.settings {
            settings.state.set_status(format!(
                "{} ({slug})",
                evoker_core::i18n::tr_settings(
                    evoker_core::i18n::SettingsKey::BannerProfileUpdated
                )
            ));
            settings.surface.redraw.mark_dirty();
        }
    }

    fn export_selected_settings_profile(&mut self) {
        let Some((slug, with_wp)) = self.settings.as_ref().and_then(|s| {
            Some((
                s.state.selected_profile()?.to_owned(),
                s.state.export_with_wallpaper(),
            ))
        }) else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        let profile = match evoker_core::config::load_profile(&paths.profiles_dir(), &slug) {
            Ok(p) => p,
            Err(err) => {
                if let Some(ref mut settings) = self.settings {
                    settings.state.set_error(err.to_string());
                    settings.surface.redraw.mark_dirty();
                }
                return;
            }
        };
        let wallpaper = if with_wp {
            self.wallpaper
                .current_path()
                .and_then(|p| p.to_str())
                .and_then(|s| {
                    crate::cli::profile::resolve_exportable_wallpaper(s, self.home_dir.as_deref())
                })
                .or_else(|| {
                    crate::cli::profile::resolve_exportable_wallpaper(
                        &self.config.wallpaper.current,
                        self.home_dir.as_deref(),
                    )
                })
        } else {
            None
        };
        let dest = paths
            .config_dir
            .join("exports")
            .join(format!("{slug}.evoker-rice.tar.gz"));
        if let Err(err) =
            crate::cli::profile::export_profile_to(&profile, &dest, wallpaper.as_deref())
        {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(err);
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        if let Some(ref mut settings) = self.settings {
            settings.state.set_status(format!(
                "{}: {}",
                evoker_core::i18n::tr_settings(
                    evoker_core::i18n::SettingsKey::BannerProfileExported
                ),
                dest.display()
            ));
            settings.surface.redraw.mark_dirty();
        }
    }

    fn delete_selected_settings_profile(&mut self) {
        let Some(slug) = self
            .settings
            .as_ref()
            .and_then(|s| s.state.selected_profile().map(str::to_owned))
        else {
            return;
        };
        let Some(paths) = self.paths.clone() else {
            return;
        };
        if let Err(err) = evoker_core::config::delete_profile(&paths.profiles_dir(), &slug) {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error(err.to_string());
                settings.surface.redraw.mark_dirty();
            }
            return;
        }
        let slugs = evoker_core::config::list_profile_slugs(&paths.profiles_dir());
        if let Some(ref mut settings) = self.settings {
            settings.state.set_profiles(slugs, None);
            settings.state.set_status(format!(
                "{} ({slug})",
                evoker_core::i18n::tr_settings(
                    evoker_core::i18n::SettingsKey::BannerProfileDeleted
                )
            ));
            settings.surface.redraw.mark_dirty();
        }
    }
}
