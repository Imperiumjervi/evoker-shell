//! Live wallpaper playback (`ffmpeg` raw-frame pipe) integrated into the `calloop` event loop
//! with bounded 2-slot SHM double buffering, reader-side frame pacing (zero `-re` burst),
//! per-monitor Niri occlusion, freeze-last-frame `SIGSTOP`/`SIGCONT`, 1.5 s resume hysteresis,
//! and one-time transcoded caching.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use evoker_core::config::LIVE_LOW_BATTERY_PCT;
use evoker_core::ipc::PowerProfileKind;

use super::*;
use crate::sources::live_wallpaper::{
    FrameAssembler, FrameStep, LivePauseAction, LivePauseController, LivePauseInputs, LiveStream,
    TranscodeJob, is_live_wallpaper,
};
use crate::sources::mpvpaper::{MpvpaperSession, ResolvedLiveBackend, resolve_live_backend};
use crate::sources::power_profiles::PowerProfilesStatus;

/// Identity of a running/failed stream: `(video path, backend, physical size, stream size, fps)`.
type LiveKey = (PathBuf, ResolvedLiveBackend, (u32, u32), (u32, u32), u16);

enum LiveRunner {
    Builtin {
        pipe_token: Option<RegistrationToken>,
        frame_timer: Option<RegistrationToken>,
        asm: FrameAssembler,
        frame_interval: Duration,
        last_painted: Option<Instant>,
        stream: LiveStream,
        transcode: Option<TranscodeJob>,
    },
    Mpvpaper {
        session: MpvpaperSession,
    },
}

/// Active live wallpaper backend (`mpvpaper` GPU zero-copy or built-in `ffmpeg` pipe).
struct RunningLive {
    key: LiveKey,
    resume_timer: Option<RegistrationToken>,
    pause_ctrl: LivePauseController,
    runner: LiveRunner,
}

/// Live wallpaper runtime state owned by [`WaylandState`].
#[derive(Default)]
pub(super) struct LiveWpState {
    running: Option<RunningLive>,
    failed: Option<LiveKey>,
}

impl WaylandState {
    /// Stops the active live stream (removes sources/timers, kills & reaps `ffmpeg` + any
    /// background transcode job, drops live SHM `memfd` rings, and trims allocator heap).
    pub(super) fn stop_live_wallpaper(&mut self, restore_poster: bool) {
        if let Some(mut live) = self.live_wp.running.take() {
            let was_builtin = matches!(live.runner, LiveRunner::Builtin { .. });
            if let Some(ref handle) = self.loop_handle {
                if let Some(token) = live.resume_timer.take() {
                    handle.remove(token);
                }
                if let LiveRunner::Builtin {
                    ref mut pipe_token,
                    ref mut frame_timer,
                    ..
                } = live.runner
                {
                    if let Some(token) = pipe_token.take() {
                        handle.remove(token);
                    }
                    if let Some(token) = frame_timer.take() {
                        handle.remove(token);
                    }
                }
            }
            drop(live);
            if was_builtin {
                self.wallpaper.reset_live_pools(restore_poster);
            }
            if self.mpris.set_ignored_live_wallpaper(None) {
                self.mark_all_bars_dirty();
            }
            trim_allocator_heap();
        }
    }

    /// Computes which configured output IDs are currently occluded by Niri windows.
    pub(super) fn occluded_live_outputs(&self) -> (HashSet<u64>, bool) {
        let mode = self.config.wallpaper.live_pause_mode;
        let top_in = self.effective_top_bar_inset().max(0) as u32;
        let bot_in = self.effective_bottom_bar_inset().max(0) as u32;
        let left_in = self.effective_left_bar_inset().max(0) as u32;
        let right_in = self.effective_right_bar_inset().max(0) as u32;
        let mut occluded = HashSet::new();
        let mut configured = 0usize;
        for &id in self.wl_outputs.keys() {
            let Some(out) = self.tracker.get(id) else {
                continue;
            };
            let Some((lw, lh)) = out.logical_size else {
                continue;
            };
            configured += 1;
            let usable = (
                lw.saturating_sub(left_in.saturating_add(right_in)),
                lh.saturating_sub(top_in.saturating_add(bot_in)),
            );
            if self
                .niri
                .state
                .is_output_occluded(out.name.as_deref(), mode, Some(usable))
            {
                occluded.insert(id);
            }
        }
        let all_occluded = configured > 0 && occluded.len() == configured;
        (occluded, all_occluded)
    }

    fn current_live_pause_inputs(&self) -> (HashSet<u64>, LivePauseInputs) {
        let (occluded, all_outputs_occluded) = self.occluded_live_outputs();
        let power_saver = matches!(
            self.power_profiles.status(),
            PowerProfilesStatus::Present {
                active: PowerProfileKind::PowerSaver,
                ..
            }
        );
        let low_battery = self
            .battery
            .reading()
            .is_some_and(|r| !r.charging && r.percent <= LIVE_LOW_BATTERY_PCT);
        let locked_or_dpms = self.session_lock.is_some()
            || self.system_locked
            || self.wl_outputs.is_empty()
            || self.gaming.pauses_live_wallpaper();
        let inputs = LivePauseInputs {
            all_outputs_occluded,
            power_saver,
            low_battery,
            locked_or_dpms,
            user_idle: self.idle_paused,
        };
        (occluded, inputs)
    }

    /// Evaluates occlusion, power-saver, battery, DPMS/lock, and idle signals and freezes
    /// (`SIGSTOP`, keeping last rendered frame) or resumes (`SIGCONT` after 1.5 s hysteresis).
    pub(super) fn evaluate_live_pause(&mut self) {
        self.sync_visualizer();
        if self.live_wp.running.is_none() {
            return;
        }
        let (_, inputs) = self.current_live_pause_inputs();
        let action = {
            let Some(ref mut live) = self.live_wp.running else {
                return;
            };
            live.pause_ctrl.evaluate(inputs, Instant::now())
        };
        match action {
            LivePauseAction::Keep => {
                if inputs.should_pause() {
                    self.cancel_live_resume_timer();
                }
            }
            LivePauseAction::PauseNow => {
                self.cancel_live_frame_timer();
                self.cancel_live_resume_timer();
                let mut pipe_to_disable = None;
                let mut release_builtin_ring = false;
                if let Some(ref mut live) = self.live_wp.running {
                    match live.runner {
                        LiveRunner::Builtin {
                            pipe_token,
                            ref mut stream,
                            ref mut asm,
                            ..
                        } => {
                            pipe_to_disable = pipe_token;
                            stream.pause();
                            asm.release_buffer();
                            release_builtin_ring = true;
                        }
                        LiveRunner::Mpvpaper { ref mut session } => {
                            session.pause();
                        }
                    }
                }
                if let (Some(handle), Some(tok)) = (&self.loop_handle, pipe_to_disable) {
                    let _ = handle.disable(&tok);
                }
                if release_builtin_ring {
                    self.wallpaper.reset_live_pools(false);
                    trim_allocator_heap();
                }
            }
            LivePauseAction::ScheduleResume(delay) => {
                let already_armed = self
                    .live_wp
                    .running
                    .as_ref()
                    .is_some_and(|l| l.resume_timer.is_some());
                if !already_armed
                    && let Some(handle) = self.loop_handle.clone()
                    && let Ok(tok) =
                        handle.insert_source(Timer::from_duration(delay), |_, _, st| {
                            if let Some(ref mut live) = st.live_wp.running {
                                live.resume_timer = None;
                            }
                            st.evaluate_live_pause();
                            TimeoutAction::Drop
                        })
                    && let Some(ref mut live) = self.live_wp.running
                {
                    live.resume_timer = Some(tok);
                }
            }
            LivePauseAction::ResumeNow => {
                self.cancel_live_resume_timer();
                let mut pipe_to_enable = None;
                if let Some(ref mut live) = self.live_wp.running {
                    match live.runner {
                        LiveRunner::Builtin {
                            pipe_token,
                            ref mut stream,
                            ref mut last_painted,
                            ..
                        } => {
                            stream.resume();
                            *last_painted = None;
                            pipe_to_enable = pipe_token;
                        }
                        LiveRunner::Mpvpaper { ref mut session } => {
                            session.resume();
                        }
                    }
                }
                if let (Some(handle), Some(tok)) = (&self.loop_handle, pipe_to_enable) {
                    let _ = handle.enable(&tok);
                }
            }
        }
    }

    fn cancel_live_frame_timer(&mut self) {
        if let Some(ref mut live) = self.live_wp.running
            && let LiveRunner::Builtin {
                ref mut frame_timer,
                ..
            } = live.runner
            && let Some(tok) = frame_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(tok);
        }
    }

    fn cancel_live_resume_timer(&mut self) {
        if let Some(ref mut live) = self.live_wp.running
            && let Some(tok) = live.resume_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(tok);
        }
    }

    /// Reconciles the running stream with the desired one; cheap no-op when nothing changed.
    pub(super) fn sync_live_wallpaper(&mut self, stderr: &mut dyn io::Write) {
        let gallery_previewing = self.wallpaper.is_preview_active();
        let resolved_backend = resolve_live_backend(self.config.wallpaper.live_backend);
        let desired: Option<LiveKey> = if self.session_lock.is_some()
            || gallery_previewing
            || !self.config.wallpaper.live_enabled
        {
            None
        } else {
            self.wallpaper
                .current_path()
                .filter(|p| is_live_wallpaper(p))
                .and_then(|p| {
                    self.wallpaper
                        .primary_live_target(self.config.wallpaper.live_scale_pct)
                        .map(|(phys, stream)| {
                            (
                                p.to_path_buf(),
                                resolved_backend,
                                phys,
                                stream,
                                self.config.wallpaper.live_fps,
                            )
                        })
                })
        };
        if self.live_wp.running.as_ref().map(|r| &r.key) == desired.as_ref() {
            self.evaluate_live_pause();
            return;
        }
        // Restore crisp static poster if the user disabled live playback on the same video,
        // unless gallery live preview is currently displaying another image on `evoker:wallpaper`.
        let restore_poster = desired.is_none()
            && !gallery_previewing
            && self.session_lock.is_none()
            && self.wallpaper.current_path().is_some_and(is_live_wallpaper);
        self.stop_live_wallpaper(restore_poster);
        let Some(key) = desired else {
            self.live_wp.failed = None;
            return;
        };
        if self.live_wp.failed.as_ref() == Some(&key) {
            self.sync_visualizer();
            return;
        }
        let (path, backend, _phys, (sw, sh), fps) = key.clone();
        if backend == ResolvedLiveBackend::Mpvpaper {
            let output_names: Vec<String> = self
                .wl_outputs
                .keys()
                .filter_map(|id| self.tracker.get(*id).and_then(|o| o.name.clone()))
                .collect();
            match MpvpaperSession::spawn(&output_names, &path) {
                Ok(session) => {
                    if self.mpris.set_ignored_live_wallpaper(Some(path.clone())) {
                        self.mark_all_bars_dirty();
                    }
                    self.wallpaper.release_static_buffers_for_live(true);
                    trim_allocator_heap();
                    self.live_wp.running = Some(RunningLive {
                        key,
                        resume_timer: None,
                        pause_ctrl: LivePauseController::default(),
                        runner: LiveRunner::Mpvpaper { session },
                    });
                    self.evaluate_live_pause();
                    return;
                }
                Err(err) => {
                    let _ = writeln!(
                        stderr,
                        "{}: warning: mpvpaper failed for `{}` ({err}); falling back to builtin",
                        evoker_core::APP_ID,
                        path.display()
                    );
                }
            }
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let Some(asm) = FrameAssembler::new(sw, sh) else {
            self.live_wp.failed = Some(key);
            return;
        };
        let (stream, pipe) = match LiveStream::spawn(&path, sw, sh, fps) {
            Ok(pair) => pair,
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: live wallpaper `{}` unavailable: {err}",
                    evoker_core::APP_ID,
                    path.display()
                );
                self.live_wp.failed = Some(key);
                return;
            }
        };
        let transcode = if stream.is_using_cache() {
            None
        } else {
            TranscodeJob::spawn(&path, sw, sh, fps).ok().flatten()
        };
        let frame_interval = Duration::from_millis((1000 / u64::from(fps.max(1))).max(16));
        let source = Generic::new(pipe, Interest::READ, Mode::Level);
        let pipe_token = handle
            .insert_source(source, |_ready, file, state| {
                let step = {
                    let Some(ref mut live) = state.live_wp.running else {
                        return Ok(PostAction::Remove);
                    };
                    if live.pause_ctrl.is_paused() {
                        return Ok(PostAction::Disable);
                    }
                    let LiveRunner::Builtin { ref mut asm, .. } = live.runner else {
                        return Ok(PostAction::Remove);
                    };
                    let mut reader: &std::fs::File = file;
                    asm.read_available(&mut reader)
                };
                match step {
                    FrameStep::Pending => Ok(PostAction::Continue),
                    FrameStep::Frame => {
                        let should_disable = state.paint_live_frame_paced();
                        if should_disable {
                            Ok(PostAction::Disable)
                        } else {
                            Ok(PostAction::Continue)
                        }
                    }
                    FrameStep::Eof => {
                        let failed_key = state.live_wp.running.as_ref().map(|r| r.key.clone());
                        state.stop_live_wallpaper(true);
                        state.live_wp.failed = failed_key;
                        Ok(PostAction::Remove)
                    }
                }
            })
            .ok();
        if pipe_token.is_none() {
            self.live_wp.failed = Some(key);
            return;
        }
        self.wallpaper.release_static_buffers_for_live(false);
        trim_allocator_heap();
        self.live_wp.running = Some(RunningLive {
            key,
            resume_timer: None,
            pause_ctrl: LivePauseController::default(),
            runner: LiveRunner::Builtin {
                pipe_token,
                frame_timer: None,
                asm,
                frame_interval,
                last_painted: None,
                stream,
                transcode,
            },
        });
        self.evaluate_live_pause();
    }

    /// Paints the completed frame to un-occluded outputs and schedules the next frame read
    /// via a single `calloop` timer (disabling the pipe meanwhile so `ffmpeg` blocks at 0 % CPU).
    fn paint_live_frame_paced(&mut self) -> bool {
        let now = Instant::now();
        let (occluded, _) = self.current_live_pause_inputs();
        let (pw, ph, sw, sh, next_delay) = {
            let Some(ref mut live) = self.live_wp.running else {
                return false;
            };
            let (pw, ph) = live.key.2;
            let (sw, sh) = live.key.3;
            let LiveRunner::Builtin {
                ref mut transcode,
                ref mut last_painted,
                frame_interval,
                ..
            } = live.runner
            else {
                return false;
            };
            if let Some(job) = transcode
                && job.poll_finish().is_some()
            {
                *transcode = None;
            }
            let elapsed =
                last_painted.map_or(Duration::ZERO, |prev| now.saturating_duration_since(prev));
            let next_delay = if last_painted.is_some() && elapsed < frame_interval {
                frame_interval.saturating_sub(elapsed)
            } else {
                frame_interval
            };
            *last_painted = Some(now);
            (pw, ph, sw, sh, next_delay)
        };
        if let Some(ref live) = self.live_wp.running
            && let LiveRunner::Builtin { ref asm, .. } = live.runner
        {
            self.wallpaper
                .paint_live_frame(pw, ph, sw, sh, asm.frame(), |id| occluded.contains(&id));
        }
        self.cancel_live_frame_timer();
        let Some(handle) = self.loop_handle.clone() else {
            return false;
        };
        if let Ok(tok) = handle.insert_source(Timer::from_duration(next_delay), |_, _, st| {
            let pipe_tok = if let Some(ref mut live) = st.live_wp.running {
                if let LiveRunner::Builtin {
                    ref mut frame_timer,
                    pipe_token,
                    ..
                } = live.runner
                {
                    *frame_timer = None;
                    if live.pause_ctrl.is_paused() {
                        None
                    } else {
                        pipe_token
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let (Some(h), Some(pt)) = (&st.loop_handle, pipe_tok) {
                let _ = h.enable(&pt);
            }
            TimeoutAction::Drop
        }) && let Some(ref mut live) = self.live_wp.running
            && let LiveRunner::Builtin {
                ref mut frame_timer,
                ..
            } = live.runner
        {
            *frame_timer = Some(tok);
            return true;
        }
        false
    }
}
