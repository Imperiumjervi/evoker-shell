//! Dedicated `evoker:monitors` (drag-and-drop Monitor Manager) and `evoker:keybinds`
//! (Keybinds & Windows Manager) TUI modal lifecycles, input handling, and Niri synchronization.

use super::*;
use crate::modules::keybinds_modal::{
    KEYBINDS_HEIGHT, KEYBINDS_WIDTH, KeybindsHit, KeybindsLayout, KeybindsOutcome, KeybindsState,
    draw_keybinds_modal,
};
use crate::modules::monitors_modal::{
    MONITORS_HEIGHT, MONITORS_WIDTH, MonitorsHit, MonitorsLayout, MonitorsOutcome, MonitorsState,
    draw_monitors_modal,
};
use crate::sources::system_manager::{
    SystemSyncStatus, apply_niri_outputs_live, detect_niri_outputs,
};

pub(super) struct MonitorsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: MonitorsState,
    pub(super) layout: MonitorsLayout,
}

pub(super) struct KeybindsOverlay {
    pub(super) output_id: u64,
    pub(super) requested_size: (u32, u32),
    pub(super) surface: OutputSurface,
    pub(super) state: KeybindsState,
    pub(super) layout: KeybindsLayout,
}

/// Grouped container keeping both dedicated system modals out of `WaylandState` field sprawl.
#[derive(Default)]
pub(super) struct SystemModals {
    pub(super) monitors: Option<MonitorsOverlay>,
    pub(super) keybinds: Option<KeybindsOverlay>,
}

impl WaylandState {
    pub(super) fn draw_system_modals_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let tui = self.config.tui;
        if let Some(ref mut modal) = self.system_modals.monitors {
            Self::paint_overlay_surface(
                &self.compositor,
                &mut modal.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    modal.layout = draw_monitors_modal(
                        pixmap,
                        &mut self.text_engine,
                        &modal.state,
                        &self.palette,
                        scale,
                        &tui,
                    );
                },
            )?;
        }
        if let Some(ref mut modal) = self.system_modals.keybinds {
            Self::paint_overlay_surface(
                &self.compositor,
                &mut modal.surface,
                self.palette.bg,
                opacity,
                |pixmap, scale| {
                    modal.layout = draw_keybinds_modal(
                        pixmap,
                        &mut self.text_engine,
                        &modal.state,
                        &self.palette,
                        scale,
                        &tui,
                    );
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn close_system_modals(&mut self) {
        let _ = self.system_modals.monitors.take();
        let _ = self.system_modals.keybinds.take();
    }

    pub(super) fn close_monitors_modal(&mut self) {
        let _ = self.system_modals.monitors.take();
    }

    pub(super) fn close_keybinds_modal(&mut self) {
        let _ = self.system_modals.keybinds.take();
    }

    pub(super) fn mark_system_modals_dirty(&mut self) {
        if let Some(ref mut m) = self.system_modals.monitors {
            m.surface.redraw.mark_dirty();
        }
        if let Some(ref mut k) = self.system_modals.keybinds {
            k.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn update_system_modals_scale(&mut self, output_id: u64, scale: ScaleFactor) {
        if let Some(ref mut m) = self.system_modals.monitors
            && m.output_id == output_id
        {
            m.surface.scale = scale;
            m.surface.redraw.mark_dirty();
        }
        if let Some(ref mut k) = self.system_modals.keybinds
            && k.output_id == output_id
        {
            k.surface.scale = scale;
            k.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn close_system_modals_for_output(&mut self, output_id: u64) {
        if self
            .system_modals
            .monitors
            .as_ref()
            .is_some_and(|m| m.output_id == output_id)
        {
            self.close_monitors_modal();
        }
        if self
            .system_modals
            .keybinds
            .as_ref()
            .is_some_and(|k| k.output_id == output_id)
        {
            self.close_keybinds_modal();
        }
    }

    pub(super) fn find_system_modal_output(&self, surface: &wl_surface::WlSurface) -> Option<u64> {
        self.system_modals
            .monitors
            .as_ref()
            .filter(|m| m.surface.matches_wl_surface(surface))
            .map(|m| m.output_id)
            .or_else(|| {
                self.system_modals
                    .keybinds
                    .as_ref()
                    .filter(|k| k.surface.matches_wl_surface(surface))
                    .map(|k| k.output_id)
            })
    }

    pub(super) fn handle_system_modal_closed(&mut self, surface: &wl_surface::WlSurface) -> bool {
        if self
            .system_modals
            .monitors
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(surface))
        {
            self.close_monitors_modal();
            return true;
        }
        if self
            .system_modals
            .keybinds
            .as_ref()
            .is_some_and(|k| k.surface.matches_wl_surface(surface))
        {
            self.close_keybinds_modal();
            return true;
        }
        false
    }

    pub(super) fn handle_system_modal_configure(
        &mut self,
        surface: &wl_surface::WlSurface,
        configure: &LayerSurfaceConfigure,
    ) -> bool {
        if let Some(ref mut m) = self.system_modals.monitors
            && m.surface.matches_wl_surface(surface)
        {
            let w = if configure.new_size.0 == 0 {
                m.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                m.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                m.surface.redraw.configure(w, h);
            }
            return true;
        }
        if let Some(ref mut k) = self.system_modals.keybinds
            && k.surface.matches_wl_surface(surface)
        {
            let w = if configure.new_size.0 == 0 {
                k.requested_size.0
            } else {
                configure.new_size.0
            };
            let h = if configure.new_size.1 == 0 {
                k.requested_size.1
            } else {
                configure.new_size.1
            };
            if w > 0 && h > 0 {
                k.surface.redraw.configure(w, h);
            }
            return true;
        }
        false
    }

    pub(super) fn handle_monitors_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if let Some(ref mut modal) = self.system_modals.monitors {
                    let detected = detect_niri_outputs();
                    modal.state =
                        MonitorsState::from_detected(&detected, &self.config.system.monitors);
                    modal.surface.redraw.mark_dirty();
                    return IpcResponse::visible(true);
                }
                match self.open_monitors_modal() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_monitors_modal();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.system_modals.monitors.is_some() {
                    self.close_monitors_modal();
                    return IpcResponse::visible(false);
                }
                match self.open_monitors_modal() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.system_modals.monitors.is_some()),
        }
    }

    pub(super) fn handle_keybinds_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if let Some(ref mut modal) = self.system_modals.keybinds {
                    modal.surface.redraw.mark_dirty();
                    return IpcResponse::visible(true);
                }
                match self.open_keybinds_modal() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_keybinds_modal();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.system_modals.keybinds.is_some() {
                    self.close_keybinds_modal();
                    return IpcResponse::visible(false);
                }
                match self.open_keybinds_modal() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.system_modals.keybinds.is_some()),
        }
    }

    fn close_other_overlays_for_system_modal(&mut self) {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_media_popup();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_themed_apps();
        self.close_system_modals();
    }

    fn sync_locale_from_disk_config(&mut self) {
        let lang = self
            .paths
            .as_ref()
            .map(EvokerPaths::config_file)
            .filter(|p| p.is_file())
            .and_then(|p| Config::from_file(&p).ok())
            .map_or(self.config.general.language, |c| c.general.language);
        let _ = evoker_core::i18n::set_language(lang);
    }

    pub(super) fn open_monitors_modal(&mut self) -> Result<(), String> {
        self.close_other_overlays_for_system_modal();
        self.sync_locale_from_disk_config();
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for monitors".to_owned())?;
        let requested_size = (MONITORS_WIDTH, MONITORS_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "monitors",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        let detected = detect_niri_outputs();
        self.system_modals.monitors = Some(MonitorsOverlay {
            output_id,
            requested_size,
            surface,
            state: MonitorsState::from_detected(&detected, &self.config.system.monitors),
            layout: MonitorsLayout::default(),
        });
        Ok(())
    }

    pub(super) fn open_keybinds_modal(&mut self) -> Result<(), String> {
        self.close_other_overlays_for_system_modal();
        self.sync_locale_from_disk_config();
        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for keybinds".to_owned())?;
        let requested_size = (KEYBINDS_WIDTH, KEYBINDS_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "keybinds",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        let discovered =
            crate::sources::niri_binds_parser::discover_niri_binds(self.paths.as_ref());
        let canonical_system = self
            .paths
            .as_ref()
            .map(EvokerPaths::config_file)
            .filter(|p| p.is_file())
            .and_then(|p| Config::from_file(&p).ok())
            .map_or_else(|| self.config.system.clone(), |c| c.system);
        self.system_modals.keybinds = Some(KeybindsOverlay {
            output_id,
            requested_size,
            surface,
            state: KeybindsState::new(canonical_system, discovered),
            layout: KeybindsLayout::default(),
        });
        Ok(())
    }

    pub(super) fn handle_system_modals_key(&mut self, event: &KeyEvent) -> bool {
        if self.system_modals.monitors.is_some() {
            let outcome = self
                .system_modals
                .monitors
                .as_mut()
                .map_or(MonitorsOutcome::None, |m| match event.keysym {
                    Keysym::Escape => MonitorsOutcome::Close,
                    Keysym::Tab => m.state.select_next(),
                    Keysym::Left => m.state.nudge_selected(-1, 0),
                    Keysym::Right => m.state.nudge_selected(1, 0),
                    Keysym::Up => m.state.nudge_selected(0, -1),
                    Keysym::Down => m.state.nudge_selected(0, 1),
                    Keysym::r | Keysym::R => {
                        m.state
                            .click(MonitorsHit::Rotate, 0, 0, m.layout.projection)
                    }
                    Keysym::a | Keysym::A => {
                        m.state
                            .click(MonitorsHit::AutoAlign, 0, 0, m.layout.projection)
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        m.state
                            .click(MonitorsHit::ApplySave, 0, 0, m.layout.projection)
                    }
                    _ => MonitorsOutcome::None,
                });
            self.apply_monitors_outcome(outcome);
            return true;
        }

        if self.system_modals.keybinds.is_some() {
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;
            let plain = !ctrl && !alt && !logo;
            let outcome = self
                .system_modals
                .keybinds
                .as_mut()
                .map_or(KeybindsOutcome::None, |k| {
                    if ctrl && !alt && !logo && matches!(event.keysym, Keysym::s | Keysym::S) {
                        return k.state.press_save();
                    }
                    if ctrl && !alt && !logo && matches!(event.keysym, Keysym::n | Keysym::N) {
                        return k.state.add_custom_bind();
                    }
                    if k.state.is_editing() {
                        match event.keysym {
                            Keysym::Escape => k.state.press_escape(),
                            Keysym::Return | Keysym::KP_Enter => k.state.press_enter(),
                            Keysym::Tab => k.state.press_tab(),
                            Keysym::BackSpace => k.state.backspace(),
                            _ if plain => event
                                .utf8
                                .as_deref()
                                .map_or(KeybindsOutcome::None, |u| k.state.push_text(u)),
                            _ => KeybindsOutcome::None,
                        }
                    } else {
                        match event.keysym {
                            Keysym::Escape => k.state.press_escape(),
                            Keysym::Up => k.state.move_up(),
                            Keysym::Down => k.state.move_down(),
                            Keysym::Page_Up => k.state.page_move(-8),
                            Keysym::Page_Down => k.state.page_move(8),
                            Keysym::Tab => k.state.press_tab(),
                            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                                k.state.press_enter()
                            }
                            Keysym::slash if plain => k.state.start_search(),
                            Keysym::plus | Keysym::KP_Add if plain => k.state.add_custom_bind(),
                            _ => KeybindsOutcome::None,
                        }
                    }
                });
            self.apply_keybinds_outcome(outcome);
            return true;
        }

        false
    }

    pub(super) fn finish_monitors_drag(&mut self) {
        if let Some(ref mut modal) = self.system_modals.monitors
            && modal.state.end_drag()
        {
            modal.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn handle_system_modals_pointer(
        &mut self,
        surface: &wl_surface::WlSurface,
        event: &PointerEvent,
    ) -> bool {
        if self
            .system_modals
            .monitors
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut modal) = self.system_modals.monitors {
                        let (px, py) =
                            logical_to_physical_point(modal.surface.render_scale(), event.position);
                        if modal.state.dragging_index().is_some() {
                            if modal.state.update_drag(px, py) {
                                modal.surface.redraw.mark_dirty();
                            }
                        } else {
                            let target = modal.layout.hit_test(px, py);
                            if modal.state.set_hovered(target) {
                                modal.surface.redraw.mark_dirty();
                            }
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut modal) = self.system_modals.monitors {
                        let mut dirty = modal.state.set_hovered(None);
                        if modal.state.end_drag() {
                            dirty = true;
                        }
                        if dirty {
                            modal.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.system_modals.monitors.as_mut().and_then(|m| {
                        let (px, py) =
                            logical_to_physical_point(m.surface.render_scale(), event.position);
                        let proj = m.layout.projection;
                        let hit: Option<MonitorsHit> = m.layout.hit_test(px, py);
                        hit.map(|h| m.state.click(h, px, py, proj))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_monitors_outcome(outcome);
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.finish_monitors_drag();
                }
                _ => {}
            }
            return true;
        }

        if self
            .system_modals
            .keybinds
            .as_ref()
            .is_some_and(|k| k.surface.matches_wl_surface(surface))
        {
            match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    if let Some(ref mut modal) = self.system_modals.keybinds {
                        let (px, py) =
                            logical_to_physical_point(modal.surface.render_scale(), event.position);
                        let target = modal.layout.hit_test(px, py);
                        if modal.state.set_hovered(target) {
                            modal.surface.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if let Some(ref mut modal) = self.system_modals.keybinds
                        && modal.state.set_hovered(None)
                    {
                        modal.surface.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let outcome = self.system_modals.keybinds.as_mut().and_then(|k| {
                        let (px, py) =
                            logical_to_physical_point(k.surface.render_scale(), event.position);
                        let hit: Option<KeybindsHit> = k.layout.hit_test(px, py);
                        hit.map(|h| k.state.click(h))
                    });
                    if let Some(outcome) = outcome {
                        self.apply_keybinds_outcome(outcome);
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let step = axis_step(vertical.discrete, vertical.absolute);
                    if step != 0
                        && let Some(ref mut modal) = self.system_modals.keybinds
                        && modal.state.scroll_rows(isize::from(step) * 2)
                    {
                        modal.surface.redraw.mark_dirty();
                    }
                }
                _ => {}
            }
            return true;
        }

        false
    }

    fn persist_system_config(
        &mut self,
        next_system: evoker_core::config::SystemConfig,
        sync_outputs: bool,
    ) -> Result<SystemSyncStatus, String> {
        let mut draft = self.config.clone();
        draft.system = next_system;
        draft.validate().map_err(|e| e.to_string())?;
        let Some(ref paths) = self.paths else {
            return Err("ruta de config.toml no disponible".to_owned());
        };
        let sync_status = crate::sources::system_manager::sync_niri_system_opts(
            &draft.system,
            &draft.general.terminal,
            paths,
            sync_outputs,
        )
        .map_err(|e| e.to_string())?;
        draft
            .save_atomic(&paths.config_file())
            .map_err(|e| e.to_string())?;
        let mut stderr = io::stderr();
        let resp = self.reload_config_inner(&mut stderr, false);
        if !resp.ok {
            return Err(resp
                .error
                .unwrap_or_else(|| "error al recargar configuración".to_owned()));
        }
        Ok(sync_status)
    }

    fn apply_monitors_outcome(&mut self, outcome: MonitorsOutcome) {
        match outcome {
            MonitorsOutcome::None => {}
            MonitorsOutcome::Redraw => {
                if let Some(ref mut m) = self.system_modals.monitors {
                    m.surface.redraw.mark_dirty();
                }
            }
            MonitorsOutcome::Close => self.close_monitors_modal(),
            MonitorsOutcome::Refresh => {
                let detected = detect_niri_outputs();
                if let Some(ref mut m) = self.system_modals.monitors {
                    m.state = MonitorsState::from_detected(&detected, &self.config.system.monitors);
                    m.state.set_status("Monitores actualizados desde Niri");
                    m.surface.redraw.mark_dirty();
                }
            }
            MonitorsOutcome::ApplySave => {
                let Some(configs) = self
                    .system_modals
                    .monitors
                    .as_ref()
                    .map(|m| m.state.to_configs())
                else {
                    return;
                };
                apply_niri_outputs_live(&configs);
                let mut next_sys = self.config.system.clone();
                next_sys.enabled = true;
                next_sys.monitors = configs;
                let res = self.persist_system_config(next_sys, true);
                if let Some(ref mut m) = self.system_modals.monitors {
                    match res {
                        Ok(SystemSyncStatus::ActiveInNiri) => {
                            m.state
                                .set_status("Monitores aplicados en vivo y guardados en Niri");
                        }
                        Ok(SystemSyncStatus::NeedsNiriInclude) => {
                            m.state.set_status(
                                "Aplicados en vivo · añade include \"../evoker/niri-system.kdl\"",
                            );
                        }
                        Ok(SystemSyncStatus::Disabled) => {
                            m.state.set_status("Monitores guardados en config.toml");
                        }
                        Err(err) => m.state.set_error(err),
                    }
                    m.surface.redraw.mark_dirty();
                }
            }
        }
    }

    fn apply_keybinds_outcome(&mut self, outcome: KeybindsOutcome) {
        match outcome {
            KeybindsOutcome::None => {}
            KeybindsOutcome::Redraw => {
                if let Some(ref mut k) = self.system_modals.keybinds {
                    k.surface.redraw.mark_dirty();
                }
            }
            KeybindsOutcome::Close => self.close_keybinds_modal(),
            KeybindsOutcome::SaveApply => {
                let Some(mut next_sys) = self
                    .system_modals
                    .keybinds
                    .as_ref()
                    .map(|k| k.state.draft().clone())
                else {
                    return;
                };
                next_sys.enabled = true;
                let res = self.persist_system_config(next_sys, false);
                let applied = self.config.system.clone();
                if let Some(ref mut k) = self.system_modals.keybinds {
                    match res {
                        Ok(SystemSyncStatus::ActiveInNiri) => {
                            k.state.mark_saved(
                                applied,
                                "Atajos guardados y recargados en Niri (niri-system.kdl)",
                            );
                        }
                        Ok(SystemSyncStatus::NeedsNiriInclude) => {
                            k.state.mark_saved(
                                applied,
                                "Guardados · añade include \"../evoker/niri-system.kdl\" en Niri",
                            );
                        }
                        Ok(SystemSyncStatus::Disabled) => {
                            k.state
                                .mark_saved(applied, "Atajos guardados en config.toml");
                        }
                        Err(err) => k.state.set_error(err),
                    }
                    k.surface.redraw.mark_dirty();
                }
            }
        }
    }
}
