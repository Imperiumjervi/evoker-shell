//! Live wallpaper playback (`ffmpeg` raw-frame pipe) integrated into the `calloop` event loop
//! with bounded 2-slot SHM double buffering, frame-rate pacing, and immediate heap/memfd release.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::sources::live_wallpaper::{FrameAssembler, FrameStep, LiveStream, is_live_wallpaper};

/// Identity of a running/failed stream: `(video path, physical size, stream size, fps)`.
type LiveKey = (PathBuf, (u32, u32), (u32, u32), u16);

/// Active `ffmpeg` stream, its single reusable frame buffer, and frame-pacing state.
struct RunningLive {
    key: LiveKey,
    token: Option<RegistrationToken>,
    asm: FrameAssembler,
    min_frame_gap: Duration,
    last_painted: Option<Instant>,
    _stream: LiveStream,
}

/// Live wallpaper runtime state owned by [`WaylandState`].
#[derive(Default)]
pub(super) struct LiveWpState {
    running: Option<RunningLive>,
    failed: Option<LiveKey>,
}

impl WaylandState {
    /// Stops the active live stream (removes pipe source, kills & reaps `ffmpeg`, drops
    /// `FrameAssembler` and live SHM `memfd` rings, and trims allocator heap).
    pub(super) fn stop_live_wallpaper(&mut self, restore_poster: bool) {
        if let Some(mut live) = self.live_wp.running.take() {
            if let (Some(handle), Some(token)) = (&self.loop_handle, live.token.take()) {
                handle.remove(token);
            }
            drop(live);
            self.wallpaper.reset_live_pools(restore_poster);
            trim_allocator_heap();
        }
    }

    /// Reconciles the running stream with the desired one; cheap no-op when nothing changed.
    pub(super) fn sync_live_wallpaper(&mut self, stderr: &mut dyn io::Write) {
        let gallery_previewing = self.wallpaper.is_preview_active();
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
                                phys,
                                stream,
                                self.config.wallpaper.live_fps,
                            )
                        })
                })
        };
        if self.live_wp.running.as_ref().map(|r| &r.key) == desired.as_ref() {
            return;
        }
        // Restore crisp static poster if the user paused live playback on the same video,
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
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let (path, _phys, (sw, sh), fps) = key.clone();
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
        let min_frame_gap = Duration::from_millis((1000 / u64::from(fps.max(1))).saturating_sub(4));
        let source = Generic::new(pipe, Interest::READ, Mode::Level);
        let token = handle
            .insert_source(source, |_ready, file, state| {
                let step = {
                    let Some(ref mut live) = state.live_wp.running else {
                        return Ok(PostAction::Remove);
                    };
                    let mut reader: &std::fs::File = file;
                    live.asm.read_available(&mut reader)
                };
                match step {
                    FrameStep::Pending => Ok(PostAction::Continue),
                    FrameStep::Frame => {
                        state.paint_live_frame_paced();
                        Ok(PostAction::Continue)
                    }
                    FrameStep::Eof => {
                        if let Some(live) = state.live_wp.running.take() {
                            state.live_wp.failed = Some(live.key.clone());
                            drop(live);
                            state.wallpaper.reset_live_pools(true);
                            trim_allocator_heap();
                        }
                        Ok(PostAction::Remove)
                    }
                }
            })
            .ok();
        if token.is_none() {
            self.live_wp.failed = Some(key);
            return;
        }
        self.live_wp.running = Some(RunningLive {
            key,
            token,
            asm,
            min_frame_gap,
            last_painted: None,
            _stream: stream,
        });
    }

    fn paint_live_frame_paced(&mut self) {
        let now = Instant::now();
        let Some(ref mut live) = self.live_wp.running else {
            return;
        };
        if let Some(prev) = live.last_painted
            && now.saturating_duration_since(prev) < live.min_frame_gap
        {
            return;
        }
        live.last_painted = Some(now);
        let (pw, ph) = live.key.1;
        let (sw, sh) = live.key.2;
        self.wallpaper
            .paint_live_frame(pw, ph, sw, sh, live.asm.frame());
    }
}
