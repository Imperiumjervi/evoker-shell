//! Off-thread Extras worker wiring for `evoker:settings` (`9: EXTRAS`, zero Wayland blocking).

use super::*;
use crate::extras::{ExtraOp, ExtrasPaths, execute_extra_op, probe_all_extras};

impl WaylandState {
    pub(super) fn probe_extras_snapshot(&self) -> Vec<crate::extras::ExtraSnapshotItem> {
        ExtrasPaths::from_env()
            .map(|p| probe_all_extras(&p))
            .unwrap_or_default()
    }

    pub(super) fn spawn_extra_op(&mut self, op: ExtraOp) {
        let Some(paths) = ExtrasPaths::from_env() else {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_error("Extras paths unavailable");
                settings.surface.redraw.mark_dirty();
            }
            return;
        };
        let Some(loop_handle) = self.loop_handle.clone() else {
            return;
        };
        if let Some(ref mut settings) = self.settings {
            settings.state.set_extras_busy(true);
            settings.state.set_status(evoker_core::i18n::tr_settings(
                evoker_core::i18n::SettingsKey::ExtrasWorking,
            ));
            settings.surface.redraw.mark_dirty();
        }
        let (tx, rx) = calloop::channel::channel::<crate::extras::ExtraOpResult>();
        let palette = self.palette;
        let Ok(token) = loop_handle.insert_source(rx, |event, (), state| match event {
            ChannelEvent::Msg(res) => {
                if let Some(ref mut settings) = state.settings {
                    settings.state.set_extras(res.snapshot);
                    settings.state.set_extras_busy(false);
                    match res.outcome {
                        Ok(msg) => settings.state.set_status(msg),
                        Err(err) => settings.state.set_error(err),
                    }
                    settings.surface.redraw.mark_dirty();
                }
            }
            ChannelEvent::Closed => {
                if let Some(ref mut settings) = state.settings {
                    settings.state.set_extras_busy(false);
                    settings.surface.redraw.mark_dirty();
                }
            }
        }) else {
            if let Some(ref mut settings) = self.settings {
                settings.state.set_extras_busy(false);
                settings.state.set_error("failed registering extras worker");
                settings.surface.redraw.mark_dirty();
            }
            return;
        };
        if std::thread::Builder::new()
            .name("evoker-extras-worker".to_owned())
            .spawn(move || {
                let res = execute_extra_op(&paths, &palette, op);
                let _ = tx.send(res);
            })
            .is_err()
        {
            loop_handle.remove(token);
            if let Some(ref mut settings) = self.settings {
                settings.state.set_extras_busy(false);
                settings.state.set_error("failed spawning extras worker");
                settings.surface.redraw.mark_dirty();
            }
        }
    }
}
