//! `evoker:apps` (`Apps tematizadas`) TUI modal lifecycle, input handling, and backend actions.

use super::*;
use crate::modules::themed_apps::{
    THEMED_APPS_HEIGHT, THEMED_APPS_WIDTH, ThemedAppKind, ThemedAppsHit, ThemedAppsLayout,
    ThemedAppsOutcome, ThemedAppsPaths, ThemedAppsSnapshot, ThemedAppsState, draw_themed_apps,
    set_app_enabled, set_fastfetch_logo_mode,
};

impl WaylandState {
    pub(super) fn draw_themed_apps_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut modal) = self.themed_apps else {
            return Ok(());
        };
        Self::paint_overlay_surface(
            &self.compositor,
            &mut modal.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                modal.layout = draw_themed_apps(
                    pixmap,
                    &mut self.text_engine,
                    &modal.state,
                    &self.palette,
                    scale,
                    self.config.tui.settings_style,
                );
            },
        )
    }

    pub(super) fn handle_themed_apps_ipc(&mut self, action: SettingsAction) -> IpcResponse {
        match action {
            SettingsAction::Open => {
                if let Some(ref mut modal) = self.themed_apps {
                    modal.state.set_snapshot(ThemedAppsSnapshot::detect());
                    modal.surface.redraw.mark_dirty();
                    return IpcResponse::visible(true);
                }
                match self.open_themed_apps() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Close => {
                self.close_themed_apps();
                IpcResponse::visible(false)
            }
            SettingsAction::Toggle => {
                if self.themed_apps.is_some() {
                    self.close_themed_apps();
                    return IpcResponse::visible(false);
                }
                match self.open_themed_apps() {
                    Ok(()) => IpcResponse::visible(true),
                    Err(err) => IpcResponse::error(err),
                }
            }
            SettingsAction::Status => IpcResponse::visible(self.themed_apps.is_some()),
        }
    }

    pub(super) fn open_themed_apps(&mut self) -> Result<(), String> {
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
        self.close_system_modals();
        self.close_themed_apps();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for themed apps".to_owned())?;
        let requested_size = (THEMED_APPS_WIDTH, THEMED_APPS_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "apps",
            Anchor::empty(),
            (0, 0, 0, 0),
            requested_size,
        )?;
        let snapshot = ThemedAppsSnapshot::detect();
        self.themed_apps = Some(ThemedAppsOverlay {
            output_id,
            requested_size,
            surface,
            state: ThemedAppsState::new(snapshot),
            layout: ThemedAppsLayout::default(),
        });
        Ok(())
    }

    pub(super) fn close_themed_apps(&mut self) {
        let _ = self.themed_apps.take();
    }

    pub(super) fn handle_themed_apps_key(&mut self, event: &KeyEvent) -> bool {
        if self.themed_apps.is_none() {
            return false;
        }
        let outcome = self
            .themed_apps
            .as_mut()
            .map_or(ThemedAppsOutcome::None, |m| match event.keysym {
                Keysym::Escape => ThemedAppsOutcome::Close,
                Keysym::Up => m.state.move_up(),
                Keysym::Down => m.state.move_down(),
                Keysym::Left | Keysym::Right => m.state.move_horizontal(),
                Keysym::Return | Keysym::KP_Enter | Keysym::space => m.state.activate_selected(),
                _ => ThemedAppsOutcome::None,
            });
        self.apply_themed_apps_outcome(outcome);
        true
    }

    pub(super) fn handle_themed_apps_pointer(
        &mut self,
        surface: &wl_surface::WlSurface,
        event: &PointerEvent,
    ) -> bool {
        if !self
            .themed_apps
            .as_ref()
            .is_some_and(|m| m.surface.matches_wl_surface(surface))
        {
            return false;
        }
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if let Some(ref mut modal) = self.themed_apps {
                    let (px, py) =
                        logical_to_physical_point(modal.surface.render_scale(), event.position);
                    let target = modal.layout.hit_test(px, py);
                    if modal.state.set_hovered(target) {
                        modal.surface.redraw.mark_dirty();
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if let Some(ref mut modal) = self.themed_apps
                    && modal.state.set_hovered(None)
                {
                    modal.surface.redraw.mark_dirty();
                }
            }
            PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                let outcome = self.themed_apps.as_mut().and_then(|m| {
                    let (px, py) =
                        logical_to_physical_point(m.surface.render_scale(), event.position);
                    let hit: Option<ThemedAppsHit> = m.layout.hit_test(px, py);
                    hit.map(|h| m.state.click(h))
                });
                if let Some(outcome) = outcome {
                    self.apply_themed_apps_outcome(outcome);
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn apply_themed_apps_outcome(&mut self, outcome: ThemedAppsOutcome) {
        let Some(paths) = ThemedAppsPaths::detect() else {
            if let Some(ref mut modal) = self.themed_apps {
                modal.state.set_error("HOME no disponible en entorno");
                modal.surface.redraw.mark_dirty();
            }
            return;
        };
        let palette = self.palette;
        let result: Option<Result<String, String>> = match outcome {
            ThemedAppsOutcome::None => return,
            ThemedAppsOutcome::Redraw => {
                if let Some(ref mut modal) = self.themed_apps {
                    modal.surface.redraw.mark_dirty();
                }
                return;
            }
            ThemedAppsOutcome::Close => {
                self.close_themed_apps();
                return;
            }
            ThemedAppsOutcome::SetApp(app, en) => {
                Some(set_app_enabled(&paths, app, en, &palette).map(str::to_owned))
            }
            ThemedAppsOutcome::SetFastfetchLogo(mode) => {
                Some(set_fastfetch_logo_mode(&paths, mode, &palette).map(str::to_owned))
            }
            ThemedAppsOutcome::SetAll(en) => {
                let mut err_msg = None;
                for app in ThemedAppKind::ALL {
                    if let Err(err) = set_app_enabled(&paths, app, en, &palette) {
                        err_msg = Some(err);
                        break;
                    }
                }
                Some(match err_msg {
                    Some(e) => Err(e),
                    None if en => Ok("Todas las apps tematizadas activadas".to_owned()),
                    None => Ok("Apps tematizadas desactivadas y respaldos restaurados".to_owned()),
                })
            }
        };

        if let Some(res) = result
            && let Some(ref mut modal) = self.themed_apps
        {
            modal
                .state
                .set_snapshot(ThemedAppsSnapshot::detect_at(&paths));
            match res {
                Ok(msg) => modal.state.set_status(msg),
                Err(err) => modal.state.set_error(err),
            }
            modal.surface.redraw.mark_dirty();
        }
    }
}
