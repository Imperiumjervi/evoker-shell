//! Reversible in-memory Gaming / Performance Minimal mode (`evoker ctl gaming`).
//!
//! Activating Gaming Mode captures a memory-only [`GamingSnapshot`] of the previous DND state,
//! visible desktop widgets, live wallpaper pause state, and active power profile — never
//! overwriting `config.toml`. Deactivating restores the exact previous state from the snapshot.

use evoker_core::config::{GamingConfig, WidgetKind};
use evoker_core::ipc::{IpcResponse, PowerProfileKind, ToggleAction};

use super::*;

/// In-memory snapshot of shell state captured when Gaming Mode is activated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamingSnapshot {
    pub prev_dnd: bool,
    pub hidden_widgets: Vec<WidgetKind>,
    pub paused_live_wallpaper: bool,
    pub prev_power_profile: Option<PowerProfileKind>,
}

/// Side effects to execute when activating Gaming Mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamingApplyPlan {
    pub set_dnd: Option<bool>,
    pub hide_widgets: Vec<WidgetKind>,
    pub pause_live_wallpaper: bool,
    pub set_power_profile: Option<PowerProfileKind>,
}

/// Side effects to execute when deactivating Gaming Mode and restoring the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamingRestorePlan {
    pub restore_dnd: Option<bool>,
    pub restore_widgets: Vec<WidgetKind>,
    pub resume_live_wallpaper: bool,
    pub restore_power_profile: Option<PowerProfileKind>,
}

/// Pure, reversible in-memory state machine for Gaming Mode.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GamingState {
    active: bool,
    dnd_overridden: bool,
    snapshot: Option<GamingSnapshot>,
}

impl GamingState {
    /// Returns `true` while Gaming Mode is active.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Returns the DND flag that should be persisted to `state.toml` so Gaming Mode's temporary
    /// override never leaks across restarts.
    #[must_use]
    pub fn persisted_dnd(&self, current_dnd: bool) -> bool {
        if self.active && self.dnd_overridden {
            self.snapshot.as_ref().map_or(current_dnd, |s| s.prev_dnd)
        } else {
            current_dnd
        }
    }

    /// Returns `true` when Gaming Mode is currently forcing live wallpaper pause.
    #[must_use]
    pub fn pauses_live_wallpaper(&self) -> bool {
        self.active
            && self
                .snapshot
                .as_ref()
                .is_some_and(|s| s.paused_live_wallpaper)
    }

    /// Activates Gaming Mode, storing an in-memory snapshot of the current shell state.
    /// Returns `None` if already active.
    pub fn activate(
        &mut self,
        cfg: GamingConfig,
        cur_dnd: bool,
        visible_widgets: Vec<WidgetKind>,
        cur_power_profile: Option<PowerProfileKind>,
        performance_available: bool,
    ) -> Option<GamingApplyPlan> {
        if self.active {
            return None;
        }
        let hidden_widgets = if cfg.hide_widgets {
            visible_widgets
        } else {
            Vec::new()
        };
        let want_perf = cfg.performance_power_profile && performance_available;
        let prev_power_profile = if want_perf { cur_power_profile } else { None };
        let set_power_profile =
            if want_perf && cur_power_profile != Some(PowerProfileKind::Performance) {
                Some(PowerProfileKind::Performance)
            } else {
                None
            };

        self.snapshot = Some(GamingSnapshot {
            prev_dnd: cur_dnd,
            hidden_widgets: hidden_widgets.clone(),
            paused_live_wallpaper: cfg.pause_live_wallpaper,
            prev_power_profile,
        });
        self.active = true;
        self.dnd_overridden = cfg.enable_dnd;

        Some(GamingApplyPlan {
            set_dnd: cfg.enable_dnd.then_some(true),
            hide_widgets: hidden_widgets,
            pause_live_wallpaper: cfg.pause_live_wallpaper,
            set_power_profile,
        })
    }

    /// Deactivates Gaming Mode and returns the exact restoration plan from the snapshot.
    /// Returns `None` if not currently active.
    pub fn deactivate(&mut self) -> Option<GamingRestorePlan> {
        if !self.active {
            return None;
        }
        self.active = false;
        let dnd_overridden = self.dnd_overridden;
        self.dnd_overridden = false;
        let snap = self.snapshot.take()?;

        Some(GamingRestorePlan {
            restore_dnd: dnd_overridden.then_some(snap.prev_dnd),
            restore_widgets: snap.hidden_widgets,
            resume_live_wallpaper: snap.paused_live_wallpaper,
            restore_power_profile: snap.prev_power_profile,
        })
    }
}

impl WaylandState {
    pub(super) fn handle_gaming_ipc(&mut self, action: ToggleAction) -> IpcResponse {
        match action {
            ToggleAction::Status => IpcResponse::enabled(self.gaming.is_active()),
            ToggleAction::On => IpcResponse::enabled(self.set_gaming_mode(true)),
            ToggleAction::Off => IpcResponse::enabled(self.set_gaming_mode(false)),
            ToggleAction::Toggle => {
                let next = !self.gaming.is_active();
                IpcResponse::enabled(self.set_gaming_mode(next))
            }
        }
    }

    /// Activates or deactivates Gaming Mode in memory without modifying `config.toml`.
    pub(super) fn set_gaming_mode(&mut self, enable: bool) -> bool {
        if enable {
            let visible_widgets: Vec<WidgetKind> = WidgetKind::ALL
                .into_iter()
                .filter(|&kind| self.is_widget_visible(kind))
                .collect();
            let cur_profile = self.power_profiles.active();
            let perf_available = self.power_profiles.is_present()
                && self
                    .power_profiles
                    .options()
                    .iter()
                    .any(|o| o.kind == PowerProfileKind::Performance && o.enabled);

            if let Some(plan) = self.gaming.activate(
                self.config.gaming,
                self.dnd,
                visible_widgets,
                cur_profile,
                perf_available,
            ) {
                if let Some(dnd) = plan.set_dnd {
                    self.dnd = dnd;
                }
                for kind in plan.hide_widgets {
                    self.hide_widget(kind);
                }
                if plan.pause_live_wallpaper {
                    self.evaluate_live_pause();
                }
                if let Some(profile) = plan.set_power_profile {
                    let _ = self.send_system_command(SystemBusCommand::SetPowerProfile(profile));
                }
                self.sync_after_gaming_change();
            }
        } else if let Some(plan) = self.gaming.deactivate() {
            if let Some(prev_dnd) = plan.restore_dnd {
                self.dnd = prev_dnd;
            }
            for kind in plan.restore_widgets {
                let _ = self.show_widget(kind);
            }
            if plan.resume_live_wallpaper {
                self.evaluate_live_pause();
            }
            if let Some(profile) = plan.restore_power_profile {
                let _ = self.send_system_command(SystemBusCommand::SetPowerProfile(profile));
            }
            self.sync_after_gaming_change();
        }
        self.gaming.is_active()
    }

    fn sync_after_gaming_change(&mut self) {
        if let Some(ref mut modal) = self.settings {
            modal.state.set_gaming_active(self.gaming.is_active());
            modal.surface.redraw.mark_dirty();
        }
        self.mark_all_bars_dirty();
        self.sync_quick_panel();
        self.sync_visualizer();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaming_mode_snapshots_and_restores_exact_previous_state() {
        let mut state = GamingState::default();
        assert!(!state.is_active());
        assert!(!state.pauses_live_wallpaper());

        let cfg = GamingConfig::default();
        let prev_widgets = vec![WidgetKind::Clock, WidgetKind::System];
        let plan = state
            .activate(
                cfg,
                false,
                prev_widgets.clone(),
                Some(PowerProfileKind::Balanced),
                true,
            )
            .expect("activate plan");

        assert!(state.is_active());
        assert!(state.pauses_live_wallpaper());
        assert_eq!(plan.set_dnd, Some(true));
        assert!(
            !state.persisted_dnd(true),
            "temporary gaming DND override must not leak into state.toml"
        );
        assert_eq!(plan.hide_widgets, prev_widgets);
        assert!(plan.pause_live_wallpaper);
        assert_eq!(plan.set_power_profile, Some(PowerProfileKind::Performance));

        // Re-activating while active is a no-op.
        assert!(
            state
                .activate(cfg, true, vec![], Some(PowerProfileKind::Performance), true)
                .is_none()
        );

        let restore = state.deactivate().expect("restore plan");
        assert!(!state.is_active());
        assert!(!state.pauses_live_wallpaper());
        assert_eq!(restore.restore_dnd, Some(false));
        assert_eq!(restore.restore_widgets, prev_widgets);
        assert!(restore.resume_live_wallpaper);
        assert_eq!(
            restore.restore_power_profile,
            Some(PowerProfileKind::Balanced)
        );

        // Deactivating while inactive is a no-op.
        assert!(state.deactivate().is_none());
    }

    #[test]
    fn gaming_mode_respects_disabled_cuts() {
        let mut state = GamingState::default();
        let cfg = GamingConfig {
            enable_dnd: false,
            hide_widgets: false,
            pause_live_wallpaper: false,
            performance_power_profile: false,
        };
        let plan = state
            .activate(
                cfg,
                true,
                vec![WidgetKind::Pomodoro],
                Some(PowerProfileKind::PowerSaver),
                true,
            )
            .expect("activate plan");
        assert_eq!(plan.set_dnd, None);
        assert!(plan.hide_widgets.is_empty());
        assert!(!plan.pause_live_wallpaper);
        assert!(!state.pauses_live_wallpaper());
        assert_eq!(plan.set_power_profile, None);

        let restore = state.deactivate().expect("restore plan");
        assert_eq!(restore.restore_dnd, None);
        assert!(restore.restore_widgets.is_empty());
        assert!(!restore.resume_live_wallpaper);
        assert_eq!(restore.restore_power_profile, None);
    }
}
