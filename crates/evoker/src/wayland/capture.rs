//! Screen capture (`CAP`) and recording (`REC`) Wayland timers and IPC handlers.

use super::*;

impl WaylandState {
    pub(super) fn mark_bottom_bars_dirty(&mut self) {
        let target_kind = if self.config.bars.layout.is_vertical() {
            BarKind::Top
        } else {
            BarKind::Bottom
        };
        for (&(_, kind), entry) in &mut self.surfaces {
            if kind == target_kind {
                entry.redraw.mark_dirty();
            }
        }
    }

    pub(super) fn mark_all_bars_dirty(&mut self) {
        for entry in self.surfaces.values_mut() {
            entry.redraw.mark_dirty();
        }
        if let Some(ref mut gallery) = self.gallery {
            gallery.surface.redraw.mark_dirty();
        }
        if let Some(ref mut launcher) = self.launcher {
            launcher.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.power_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.quick_panel {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.tray_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut menu) = self.power_menu {
            menu.surface.redraw.mark_dirty();
        }
        if let Some(ref mut settings) = self.settings {
            settings.surface.redraw.mark_dirty();
        }
        if let Some(ref mut modal) = self.themed_apps {
            modal.surface.redraw.mark_dirty();
        }
        self.mark_system_modals_dirty();
        if let Some(ref mut popup) = self.media_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.lyrics_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.calendar_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.audio_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut popup) = self.metrics_popup {
            popup.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.pomodoro_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.notes_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.ping_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.now_playing_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.clock_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.system_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.weather_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.calendar_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.clipboard_widget {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.ai_widget.surface {
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut lock) = self.session_lock {
            for entry in lock.surfaces.values_mut() {
                entry.redraw.mark_dirty();
            }
        }
        if let Some(ref mut osd) = self.osd {
            osd.surface.redraw.mark_dirty();
        }
        if let Some(ref mut notif) = self.notifications {
            notif.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn cancel_rec_timer(&mut self) {
        if let Some(token) = self.rec_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
    }

    pub(super) fn sync_rec_timer(&mut self) {
        if !self.capture.is_recording() {
            self.cancel_rec_timer();
            return;
        }
        if self.rec_timer.is_some() {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        if let Ok(token) = handle.insert_source(
            Timer::from_duration(Duration::from_secs(1)),
            |_, _, state| match state.capture.poll_recording() {
                PollOutcome::StillRecording => {
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                }
                PollOutcome::ExitedCleanly => {
                    state.rec_timer = None;
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::Drop
                }
                PollOutcome::ExitedWithError(err) => {
                    state.rec_timer = None;
                    let _ = writeln!(io::stderr(), "{}: warning: {err}", evoker_core::APP_ID);
                    state.mark_bottom_bars_dirty();
                    TimeoutAction::Drop
                }
                PollOutcome::Idle => {
                    state.rec_timer = None;
                    TimeoutAction::Drop
                }
            },
        ) {
            self.rec_timer = Some(token);
        }
    }

    pub(super) fn poll_capture_and_sync(&mut self, stderr: &mut dyn io::Write) {
        match self.capture.poll_recording() {
            PollOutcome::StillRecording | PollOutcome::Idle => {}
            PollOutcome::ExitedCleanly => {
                self.cancel_rec_timer();
                self.mark_bottom_bars_dirty();
            }
            PollOutcome::ExitedWithError(err) => {
                self.cancel_rec_timer();
                let _ = writeln!(stderr, "{}: warning: {err}", evoker_core::APP_ID);
                self.mark_bottom_bars_dirty();
            }
        }
    }

    pub(super) fn handle_cap_ipc(
        &mut self,
        action: CapAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        match self.capture.trigger_capture(action) {
            Ok(()) => {
                self.mark_bottom_bars_dirty();
                IpcResponse::ok()
            }
            Err(CaptureError::Unavailable) => {
                self.mark_bottom_bars_dirty();
                IpcResponse::error("unavailable")
            }
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: capture failed: {err}",
                    evoker_core::APP_ID
                );
                self.mark_bottom_bars_dirty();
                IpcResponse::error(err.to_string())
            }
        }
    }

    pub(super) fn handle_rec_ipc(
        &mut self,
        action: RecAction,
        stderr: &mut dyn io::Write,
    ) -> IpcResponse {
        if self.capture.is_recording() {
            self.poll_capture_and_sync(stderr);
        }

        let start = |this: &mut Self, stderr: &mut dyn io::Write| -> IpcResponse {
            match this
                .capture
                .start_recording(&this.config.capture, this.home_dir.as_deref())
            {
                Ok(_) => {
                    this.sync_rec_timer();
                    this.mark_bottom_bars_dirty();
                    IpcResponse::recording(true)
                }
                Err(CaptureError::Unavailable) => {
                    this.mark_bottom_bars_dirty();
                    IpcResponse::error("unavailable")
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: recording failed: {err}",
                        evoker_core::APP_ID
                    );
                    this.mark_bottom_bars_dirty();
                    IpcResponse::error(err.to_string())
                }
            }
        };

        let stop = |this: &mut Self| -> IpcResponse {
            let _ = this.capture.stop_recording();
            this.cancel_rec_timer();
            this.mark_bottom_bars_dirty();
            IpcResponse::recording(false)
        };

        match action {
            RecAction::Status => IpcResponse::recording(self.capture.is_recording()),
            RecAction::Start => start(self, stderr),
            RecAction::Stop => stop(self),
            RecAction::Toggle => {
                if self.capture.is_recording() {
                    stop(self)
                } else {
                    start(self, stderr)
                }
            }
        }
    }
}
