//! Pointer click, hover, and scroll handling for top/bottom/rail bars.

use super::super::*;
use super::{axis_step, logical_to_physical_point};

const BAR_HOVER_LEAVE_DELAY: Duration = Duration::from_millis(350);

impl WaylandState {
    pub(super) fn handle_bar_pointer_event(&mut self, event: &PointerEvent) {
        let surface = &event.surface;
        let Some((output_id, kind)) = self.find_bar_output_by_surface(surface) else {
            return;
        };
        let Some(scale) = self
            .surfaces
            .get(&(output_id, kind))
            .map(OutputSurface::render_scale)
        else {
            return;
        };
        let (px, py) = logical_to_physical_point(scale, event.position);

        match event.kind {
            PointerEventKind::Enter { .. } => {
                if let Some(token) = self.bar_hover_leave_timers.remove(&(output_id, kind))
                    && let Some(ref handle) = self.loop_handle
                {
                    handle.remove(token);
                }
                self.bar_pointer_hovered.insert((output_id, kind));
                if self.config.bars.visibility == evoker_core::config::BarVisibilityMode::OnHover {
                    let _ = self.sync_bar_surfaces();
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.config.bars.visibility == evoker_core::config::BarVisibilityMode::OnHover
                    && let Some(handle) = self.loop_handle.clone()
                {
                    if let Some(prev) = self.bar_hover_leave_timers.remove(&(output_id, kind)) {
                        handle.remove(prev);
                    }
                    if let Ok(token) = handle.insert_source(
                        Timer::from_duration(BAR_HOVER_LEAVE_DELAY),
                        move |_, _, st| {
                            st.bar_hover_leave_timers.remove(&(output_id, kind));
                            if st.bar_pointer_hovered.remove(&(output_id, kind))
                                && st.config.bars.visibility
                                    == evoker_core::config::BarVisibilityMode::OnHover
                            {
                                let _ = st.sync_bar_surfaces();
                            }
                            TimeoutAction::Drop
                        },
                    ) {
                        self.bar_hover_leave_timers.insert((output_id, kind), token);
                    }
                } else {
                    self.bar_pointer_hovered.remove(&(output_id, kind));
                    if self.config.bars.visibility
                        == evoker_core::config::BarVisibilityMode::OnHover
                    {
                        let _ = self.sync_bar_surfaces();
                    }
                }
            }
            _ => {}
        }

        match kind {
            BarKind::Top => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_top_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_top_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_top_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_top_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Top))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    self.record_bar_click_anchor(output_id, BarKind::Top, scale, px, py);
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let action = match target {
                        Some(TopHitTarget::Launcher) => {
                            let _ = self.handle_launcher_ipc(LauncherAction::Toggle, None, None);
                            None
                        }
                        Some(TopHitTarget::Workspace(id)) => {
                            Some(NiriAction::FocusWorkspace { id })
                        }
                        Some(TopHitTarget::App(id)) => Some(NiriAction::FocusWindow { id }),
                        Some(TopHitTarget::PinnedApp(idx)) => {
                            if let Some(pinned) = self.pinned_apps.get(idx) {
                                let argv =
                                    build_launch_argv(&pinned.entry, &self.config.general.terminal);
                                if let Err(err) =
                                    spawn_detached(&argv, pinned.entry.path.as_deref())
                                {
                                    let _ = writeln!(
                                        io::stderr(),
                                        "{}: warning: failed launching pinned app `{}`: {err}",
                                        evoker_core::APP_ID,
                                        pinned.entry.desktop_id
                                    );
                                }
                            }
                            None
                        }
                        Some(TopHitTarget::Clock) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, false, px, py);
                            None
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                            None
                        }
                        Some(TopHitTarget::Media) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Metrics) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Volume) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Mic) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.toggle_mic_mute();
                            }
                            None
                        }
                        Some(TopHitTarget::PowerProfile) => {
                            let _ = self.handle_power_profile_ipc(PowerProfileAction::Toggle, None);
                            None
                        }
                        Some(TopHitTarget::QuickPanel) => {
                            let _ = self.handle_quick_ipc(QuickAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::Power) => {
                            let _ = self.handle_power_ipc(PowerAction::Toggle);
                            None
                        }
                        Some(TopHitTarget::GamingChip) => {
                            self.set_gaming_mode(false);
                            None
                        }
                        Some(TopHitTarget::CustomModule(idx)) => {
                            if let Some(cfg) = self.config.bars.custom_modules.get(idx)
                                && let Some(ref handle) = self.custom_modules_handle
                            {
                                handle.trigger_click(&cfg.id, false);
                            }
                            None
                        }
                        None => None,
                    };
                    if let Some(action) = action
                        && let Err(err) = niri::send_action(action)
                    {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: warning: failed sending niri IPC action ({action:?}): {err}",
                            evoker_core::APP_ID
                        );
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_MIDDLE => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(TopHitTarget::Volume)
                        && let Some(ref audio) = self.audio_handle
                    {
                        audio.toggle_mute();
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(TopHitTarget::Volume) {
                        let step = axis_step(vertical.discrete, vertical.absolute);
                        if let Some(ref audio) = self.audio_handle {
                            if step < 0 {
                                audio.adjust_volume(VOLUME_SCROLL_STEP_PERCENT);
                            } else if step > 0 {
                                audio.adjust_volume(-VOLUME_SCROLL_STEP_PERCENT);
                            }
                        }
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    self.record_bar_click_anchor(output_id, BarKind::Top, scale, px, py);
                    let target = self
                        .bar_top_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    match target {
                        Some(TopHitTarget::TrayItem(idx)) => {
                            self.handle_tray_bar_click(idx, true, px, py);
                        }
                        Some(TopHitTarget::TrayOverflow) => {
                            self.toggle_tray_hidden_popup();
                        }
                        Some(TopHitTarget::Mic | TopHitTarget::Volume) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                        }
                        Some(TopHitTarget::CustomModule(idx)) => {
                            if let Some(cfg) = self.config.bars.custom_modules.get(idx)
                                && let Some(ref handle) = self.custom_modules_handle
                            {
                                handle.trigger_click(&cfg.id, true);
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            BarKind::Bottom => match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let prev = self.bar_bottom_hover.get(&output_id).copied();
                    if prev != target {
                        match target {
                            Some(t) => {
                                self.bar_bottom_hover.insert(output_id, t);
                            }
                            None => {
                                self.bar_bottom_hover.remove(&output_id);
                            }
                        }
                        if let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom)) {
                            entry.redraw.mark_dirty();
                        }
                    }
                }
                PointerEventKind::Leave { .. } => {
                    if self.bar_bottom_hover.remove(&output_id).is_some()
                        && let Some(entry) = self.surfaces.get_mut(&(output_id, BarKind::Bottom))
                    {
                        entry.redraw.mark_dirty();
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    self.record_bar_click_anchor(output_id, BarKind::Bottom, scale, px, py);
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    let niri_action = match (button, target) {
                        (BTN_LEFT, Some(BottomHitTarget::Launcher)) => {
                            let _ = self.handle_launcher_ipc(LauncherAction::Toggle, None, None);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Media)) => {
                            let _ = self.handle_media_ipc(MediaAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Metrics)) => {
                            let _ = self.handle_metrics_ipc(MetricsAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Cap)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_cap_ipc(CapAction::Ui, &mut stderr);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Rec)) => {
                            let mut stderr = io::stderr();
                            let _ = self.handle_rec_ipc(RecAction::Toggle, &mut stderr);
                            None
                        }
                        (BTN_LEFT | BTN_RIGHT, Some(BottomHitTarget::Volume)) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Mic)) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.toggle_mic_mute();
                            }
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::GamingChip)) => {
                            self.set_gaming_mode(false);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::CustomModule(idx))) => {
                            if let Some(cfg) = self.config.bars.custom_modules.get(idx)
                                && let Some(ref handle) = self.custom_modules_handle
                            {
                                handle.trigger_click(&cfg.id, false);
                            }
                            None
                        }
                        (BTN_RIGHT, Some(BottomHitTarget::CustomModule(idx))) => {
                            if let Some(cfg) = self.config.bars.custom_modules.get(idx)
                                && let Some(ref handle) = self.custom_modules_handle
                            {
                                handle.trigger_click(&cfg.id, true);
                            }
                            None
                        }
                        (BTN_RIGHT, Some(BottomHitTarget::Mic)) => {
                            let _ = self.handle_audio_ipc(AudioAction::Toggle);
                            None
                        }
                        (BTN_MIDDLE, Some(BottomHitTarget::Volume)) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.toggle_mute();
                            }
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Workspace(id))) => {
                            Some(NiriAction::FocusWorkspace { id })
                        }
                        (BTN_LEFT, Some(BottomHitTarget::App(id))) => {
                            Some(NiriAction::FocusWindow { id })
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Clock)) => {
                            let _ = self.handle_calendar_ipc(CalendarAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::TrayItem(idx))) => {
                            self.handle_tray_bar_click(idx, false, px, py);
                            None
                        }
                        (BTN_RIGHT, Some(BottomHitTarget::TrayItem(idx))) => {
                            self.handle_tray_bar_click(idx, true, px, py);
                            None
                        }
                        (BTN_LEFT | BTN_RIGHT, Some(BottomHitTarget::TrayOverflow)) => {
                            self.toggle_tray_hidden_popup();
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::PowerProfile)) => {
                            let _ = self.handle_power_profile_ipc(PowerProfileAction::Toggle, None);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::QuickPanel)) => {
                            let _ = self.handle_quick_ipc(QuickAction::Toggle);
                            None
                        }
                        (BTN_LEFT, Some(BottomHitTarget::Power)) => {
                            let _ = self.handle_power_ipc(PowerAction::Toggle);
                            None
                        }
                        _ => None,
                    };
                    if let Some(action) = niri_action
                        && let Err(err) = niri::send_action(action)
                    {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: warning: failed sending niri IPC action ({action:?}): {err}",
                            evoker_core::APP_ID
                        );
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let target = self
                        .bar_bottom_layouts
                        .get(&output_id)
                        .and_then(|l| l.hit_test(px, py));
                    if target == Some(BottomHitTarget::Volume) {
                        let step = axis_step(vertical.discrete, vertical.absolute);
                        if let Some(ref audio) = self.audio_handle {
                            if step < 0 {
                                audio.adjust_volume(VOLUME_SCROLL_STEP_PERCENT);
                            } else if step > 0 {
                                audio.adjust_volume(-VOLUME_SCROLL_STEP_PERCENT);
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }
}
