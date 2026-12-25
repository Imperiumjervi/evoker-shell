//! Live wallpaper support (`.gif`, `.mp4`, `.webm`, `.mkv`, `.mov`, `.avi`, `.m4v`) driven by a
//! single `ffmpeg` child process that streams raw `BGRA` frames over a bounded pipe.
//!
//! Zero extra crates and zero background threads:
//! - `calloop` paces reads at `1000 / fps` ms instead of `ffmpeg -re`, so pausing with
//!   `SIGSTOP`/`SIGCONT` freezes the last rendered frame and resumes without any `-re` catch-up
//!   burst.
//! - A one-time transcoded cache (`$XDG_CACHE_HOME/evoker/live-cache/`) stores a compact target-size
//!   target-FPS clip (bounded to 6 entries) so 4K/60 FPS/GIF sources stop scaling on every frame.
//! - **VAAPI evaluation (measured on `/dev/dri/renderD128`, 720p@15fps -> raw BGRA pipe):**
//!   2-thread software decode took `0.297 s` wall / `0.473 s` CPU vs VAAPI readback `0.392 s` wall /
//!   `0.709 s` CPU (+62% CPU due to GPU->CPU surface download + NV12->BGRA conversion). VAAPI is
//!   therefore intentionally kept disabled by default.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use evoker_core::config::{LIVE_FPS_MAX, LIVE_FPS_MIN, LIVE_SCALE_PCT_MAX, LIVE_SCALE_PCT_MIN};

use crate::sources::thumbs::{cache_key_for, file_mtime};

static POSTER_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Hysteresis delay before resuming live playback after pause conditions clear (`1.5 s`).
pub const LIVE_RESUME_HYSTERESIS: Duration = Duration::from_millis(1500);

/// Maximum cached pre-transcoded clips kept under `$XDG_CACHE_HOME/evoker/live-cache`.
const MAX_LIVE_CACHE_ENTRIES: usize = 6;

/// `true` when `path` has an animated/video extension handled through `ffmpeg`.
#[must_use]
pub fn is_live_wallpaper(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ["gif", "mp4", "webm", "mkv", "mov", "avi", "m4v"]
                .iter()
                .any(|v| ext.eq_ignore_ascii_case(v))
        })
}

/// Computes the target `ffmpeg` stream size honoring `scale_pct` (`50..=100`).
///
/// Always rounds to even pixel dimensions (`>= 64`). When `has_viewport == false` (compositor
/// lacks `wp_viewporter`), returns `(physical_w, physical_h)` unchanged so frames never clip.
#[must_use]
pub fn compute_live_stream_size(
    physical_w: u32,
    physical_h: u32,
    scale_pct: u8,
    has_viewport: bool,
) -> (u32, u32) {
    let pct = scale_pct.clamp(LIVE_SCALE_PCT_MIN, LIVE_SCALE_PCT_MAX);
    if !has_viewport || pct >= 100 {
        return (physical_w, physical_h);
    }
    let scale_dim = |d: u32| -> u32 {
        let scaled = u32::try_from((u64::from(d) * u64::from(pct)) / 100).unwrap_or(d);
        let even = (scaled & !1).max(64);
        even.min(d)
    };
    (scale_dim(physical_w), scale_dim(physical_h))
}

/// Directory holding cached poster frames (`$XDG_CACHE_HOME/evoker/live-posters`).
#[must_use]
pub fn poster_dir() -> PathBuf {
    let base = env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("evoker/live-posters")
}

/// Deterministic poster path for `canonical` keyed by `(path, mtime)`.
#[must_use]
pub fn poster_path_for(dir: &Path, canonical: &Path, mtime_secs: u64, mtime_nanos: u32) -> PathBuf {
    dir.join(format!(
        "{}.png",
        cache_key_for(canonical, mtime_secs, mtime_nanos)
    ))
}

/// Returns (extracting once with `ffmpeg`, then cached) a static `PNG` poster of the first frame.
pub fn ensure_poster(src: &Path) -> io::Result<PathBuf> {
    let canonical = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let (secs, nanos) = file_mtime(&canonical)
        .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
    let dir = poster_dir();
    let target = poster_path_for(&dir, &canonical, secs, nanos);
    if target.is_file() {
        return Ok(target);
    }
    fs::create_dir_all(&dir)?;
    let seq = POSTER_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".poster.{}.{seq}.tmp.png", std::process::id()));
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&canonical)
        .args(["-frames:v", "1"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| io::Error::new(e.kind(), format!("ffmpeg no disponible: {e}")))?;
    if !status.success() || !tmp.is_file() {
        let _ = fs::remove_file(&tmp);
        return Err(io::Error::other(
            "ffmpeg no pudo extraer el primer fotograma",
        ));
    }
    fs::rename(&tmp, &target)?;
    Ok(target)
}

/// Directory holding one-time transcoded live clips (`$XDG_CACHE_HOME/evoker/live-cache`).
#[must_use]
pub fn live_cache_dir() -> PathBuf {
    let base = env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("evoker/live-cache")
}

/// Deterministic transcoded cache path keyed by `(canonical_path, mtime, width, height, fps)`.
#[must_use]
pub fn transcoded_path_for(
    dir: &Path,
    canonical: &Path,
    mtime_secs: u64,
    mtime_nanos: u32,
    width: u32,
    height: u32,
    fps: u16,
) -> PathBuf {
    let fps = fps.clamp(LIVE_FPS_MIN, LIVE_FPS_MAX);
    dir.join(format!(
        "{}_{}x{}_{}.mp4",
        cache_key_for(canonical, mtime_secs, mtime_nanos),
        width,
        height,
        fps
    ))
}

/// Returns the pre-transcoded cache file path when already built and non-empty.
#[must_use]
pub fn resolve_cached_source(src: &Path, width: u32, height: u32, fps: u16) -> Option<PathBuf> {
    let canonical = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let (secs, nanos) = file_mtime(&canonical).ok()?;
    let path = transcoded_path_for(
        &live_cache_dir(),
        &canonical,
        secs,
        nanos,
        width,
        height,
        fps,
    );
    fs::metadata(&path)
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)
        .map(|_| path)
}

/// Builds `ffmpeg` argv for streaming raw `BGRA` frames from `src` (un-cached source).
///
/// Deliberately omits `-re`: frame cadence is paced by `calloop` on the read side of the bounded
/// pipe so `SIGSTOP`/`SIGCONT` freeze-resume never triggers `-re` catch-up bursts.
#[must_use]
pub fn ffmpeg_stream_args(src: &Path, width: u32, height: u32, fps: u16) -> Vec<String> {
    let fps = fps.clamp(LIVE_FPS_MIN, LIVE_FPS_MAX);
    vec![
        "-v".into(),
        "error".into(),
        "-threads".into(),
        "2".into(),
        "-stream_loop".into(),
        "-1".into(),
        "-i".into(),
        src.to_string_lossy().into_owned(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        format!(
            "fps={fps},scale={width}:{height}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={width}:{height}"
        ),
        "-pix_fmt".into(),
        "bgra".into(),
        "-f".into(),
        "rawvideo".into(),
        "pipe:1".into(),
    ]
}

/// Builds `ffmpeg` argv for streaming a pre-transcoded cache clip (already at target size & FPS).
#[must_use]
pub fn ffmpeg_cached_stream_args(cached: &Path) -> Vec<String> {
    vec![
        "-v".into(),
        "error".into(),
        "-threads".into(),
        "2".into(),
        "-stream_loop".into(),
        "-1".into(),
        "-i".into(),
        cached.to_string_lossy().into_owned(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-pix_fmt".into(),
        "bgra".into(),
        "-f".into(),
        "rawvideo".into(),
        "pipe:1".into(),
    ]
}

/// Builds one-time background transcode argv (low-priority `-threads 1` H.264 clip at target FPS/size).
#[must_use]
pub fn ffmpeg_transcode_args(
    src: &Path,
    dst_tmp: &Path,
    width: u32,
    height: u32,
    fps: u16,
) -> Vec<String> {
    let fps = fps.clamp(LIVE_FPS_MIN, LIVE_FPS_MAX);
    vec![
        "-v".into(),
        "error".into(),
        "-y".into(),
        "-threads".into(),
        "1".into(),
        "-i".into(),
        src.to_string_lossy().into_owned(),
        "-an".into(),
        "-sn".into(),
        "-dn".into(),
        "-vf".into(),
        format!(
            "fps={fps},scale={width}:{height}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={width}:{height}"
        ),
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "veryfast".into(),
        "-crf".into(),
        "22".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-movflags".into(),
        "+faststart".into(),
        dst_tmp.to_string_lossy().into_owned(),
    ]
}

/// Background one-time transcoding job owned by `LiveWpState`; killed and cleaned up on drop.
#[derive(Debug)]
pub struct TranscodeJob {
    child: Child,
    tmp_path: PathBuf,
    target_path: PathBuf,
    done: bool,
}

impl TranscodeJob {
    /// Spawns a background transcode job for `(src, width, height, fps)` if not already cached.
    pub fn spawn(src: &Path, width: u32, height: u32, fps: u16) -> io::Result<Option<Self>> {
        let canonical = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
        let (secs, nanos) = file_mtime(&canonical)
            .map_err(|e| io::Error::new(io::ErrorKind::NotFound, e.to_string()))?;
        let dir = live_cache_dir();
        let target_path = transcoded_path_for(&dir, &canonical, secs, nanos, width, height, fps);
        if fs::metadata(&target_path).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Ok(None);
        }
        fs::create_dir_all(&dir)?;
        let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = dir.join(format!(".live.{}.{seq}.tmp.mp4", std::process::id()));
        let child = Command::new("ffmpeg")
            .args(ffmpeg_transcode_args(
                &canonical, &tmp_path, width, height, fps,
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Some(Self {
            child,
            tmp_path,
            target_path,
            done: false,
        }))
    }

    /// Non-blocking completion check. Atomically installs the cached file when done.
    /// Returns `Some(true)` if the cache file is now ready, `Some(false)` on failure, `None` while running.
    pub fn poll_finish(&mut self) -> Option<bool> {
        if self.done {
            return Some(self.target_path.is_file());
        }
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.done = true;
                if status.success()
                    && fs::metadata(&self.tmp_path).is_ok_and(|m| m.is_file() && m.len() > 0)
                    && fs::rename(&self.tmp_path, &self.target_path).is_ok()
                {
                    if let Some(dir) = self.target_path.parent() {
                        prune_live_cache(dir, MAX_LIVE_CACHE_ENTRIES);
                    }
                    Some(true)
                } else {
                    let _ = fs::remove_file(&self.tmp_path);
                    Some(false)
                }
            }
            Ok(None) => None,
            Err(_) => {
                self.done = true;
                let _ = fs::remove_file(&self.tmp_path);
                Some(false)
            }
        }
    }
}

impl Drop for TranscodeJob {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = fs::remove_file(&self.tmp_path);
        }
    }
}

fn prune_live_cache(dir: &Path, max_entries: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_str()?;
            if name.starts_with('.') || !name.ends_with(".mp4") {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((mtime, path))
        })
        .collect();
    if files.len() <= max_entries {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    for (_, old) in files.iter().take(files.len().saturating_sub(max_entries)) {
        let _ = fs::remove_file(old);
    }
}

/// Snapshot of runtime signals that can auto-pause live wallpaper playback.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LivePauseInputs {
    pub all_outputs_occluded: bool,
    pub power_saver: bool,
    pub low_battery: bool,
    pub locked_or_dpms: bool,
    pub user_idle: bool,
}

impl LivePauseInputs {
    /// Returns `true` when any power/occlusion/idle condition requires pausing.
    #[must_use]
    pub const fn should_pause(self) -> bool {
        self.all_outputs_occluded
            || self.power_saver
            || self.low_battery
            || self.locked_or_dpms
            || self.user_idle
    }
}

/// Side effect requested by [`LivePauseController::evaluate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivePauseAction {
    /// Keep current running/paused state unchanged.
    Keep,
    /// Freeze the last rendered frame and `SIGSTOP` `ffmpeg` immediately.
    PauseNow,
    /// Conditions cleared: arm (or keep) a resume hysteresis timer for `Duration`.
    ScheduleResume(Duration),
    /// Hysteresis elapsed with clear conditions: `SIGCONT` `ffmpeg` and resume reading.
    ResumeNow,
}

/// Pure pause/resume state machine with immediate pause and 1.5 s resume hysteresis.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LivePauseController {
    paused: bool,
    resume_since: Option<Instant>,
}

impl LivePauseController {
    /// `true` while live playback is currently frozen/paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Evaluates current `inputs` at `now` and returns the state transition to apply.
    pub fn evaluate(&mut self, inputs: LivePauseInputs, now: Instant) -> LivePauseAction {
        if inputs.should_pause() {
            self.resume_since = None;
            if !self.paused {
                self.paused = true;
                return LivePauseAction::PauseNow;
            }
            return LivePauseAction::Keep;
        }
        if !self.paused {
            return LivePauseAction::Keep;
        }
        let since = *self.resume_since.get_or_insert(now);
        let elapsed = now.saturating_duration_since(since);
        if elapsed >= LIVE_RESUME_HYSTERESIS {
            self.paused = false;
            self.resume_since = None;
            LivePauseAction::ResumeNow
        } else {
            LivePauseAction::ScheduleResume(LIVE_RESUME_HYSTERESIS.saturating_sub(elapsed))
        }
    }
}

/// Result of draining the non-blocking frame pipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameStep {
    /// No complete frame yet (would block).
    Pending,
    /// One full frame is available through [`FrameAssembler::frame`].
    Frame,
    /// Pipe closed (`ffmpeg` exited).
    Eof,
}

/// Accumulates raw `BGRA` bytes into exactly one reusable frame buffer (no per-frame allocation).
#[derive(Debug)]
pub struct FrameAssembler {
    buf: Vec<u8>,
    filled: usize,
}

impl FrameAssembler {
    /// Allocates a buffer for `width * height * 4` bytes (`None` on overflow or allocation failure).
    #[must_use]
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let len = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        if len == 0 {
            return None;
        }
        let mut buf = Vec::new();
        buf.try_reserve_exact(len).ok()?;
        buf.resize(len, 0);
        Some(Self { buf, filled: 0 })
    }

    /// Reads from `reader` until a frame completes, the pipe would block, or EOF.
    pub fn read_available<R: Read>(&mut self, reader: &mut R) -> FrameStep {
        if self.filled >= self.buf.len() {
            self.filled = 0;
        }
        loop {
            match reader.read(&mut self.buf[self.filled..]) {
                Ok(0) => return FrameStep::Eof,
                Ok(n) => {
                    self.filled += n;
                    if self.filled >= self.buf.len() {
                        return FrameStep::Frame;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return FrameStep::Pending,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return FrameStep::Eof,
            }
        }
    }

    /// Last completed frame bytes.
    #[must_use]
    pub fn frame(&self) -> &[u8] {
        &self.buf
    }
}

/// Spawned `ffmpeg` process; supports freeze/resume via `SIGSTOP`/`SIGCONT` and reaps on drop.
#[derive(Debug)]
pub struct LiveStream {
    child: Child,
    paused: bool,
    using_cache: bool,
}

impl LiveStream {
    /// Spawns `ffmpeg` (preferring pre-transcoded cache when present) and returns its non-blocking pipe.
    pub fn spawn(src: &Path, width: u32, height: u32, fps: u16) -> io::Result<(Self, File)> {
        let (args, using_cache) =
            if let Some(cached) = resolve_cached_source(src, width, height, fps) {
                (ffmpeg_cached_stream_args(&cached), true)
            } else {
                (ffmpeg_stream_args(src, width, height, fps), false)
            };
        let mut child = Command::new("ffmpeg")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("ffmpeg sin stdout"));
        };
        let fd = OwnedFd::from(stdout);
        if let Err(err) = set_nonblocking_and_pipe_size(&fd) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        Ok((
            Self {
                child,
                paused: false,
                using_cache,
            },
            File::from(fd),
        ))
    }

    /// `true` when streaming from the pre-transcoded cache file.
    #[must_use]
    pub const fn is_using_cache(&self) -> bool {
        self.using_cache
    }

    /// Freezes `ffmpeg` with `SIGSTOP` (`0 %` CPU while paused).
    #[allow(unsafe_code)]
    pub fn pause(&mut self) {
        if self.paused {
            return;
        }
        if let Ok(pid) = libc::pid_t::try_from(self.child.id())
            && pid > 1
        {
            // SAFETY: `pid` is the live direct child `ffmpeg` process owned by `self.child`.
            unsafe {
                let _ = libc::kill(pid, libc::SIGSTOP);
            }
            self.paused = true;
        }
    }

    /// Resumes `ffmpeg` with `SIGCONT` (no `-re` catch-up burst because `calloop` paces reads).
    #[allow(unsafe_code)]
    pub fn resume(&mut self) {
        if !self.paused {
            return;
        }
        if let Ok(pid) = libc::pid_t::try_from(self.child.id())
            && pid > 1
        {
            // SAFETY: `pid` is the live direct child `ffmpeg` process owned by `self.child`.
            unsafe {
                let _ = libc::kill(pid, libc::SIGCONT);
            }
            self.paused = false;
        }
    }
}

impl Drop for LiveStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[allow(unsafe_code)]
fn set_nonblocking_and_pipe_size(fd: &OwnedFd) -> io::Result<()> {
    use std::os::fd::AsRawFd as _;
    let raw = fd.as_raw_fd();
    // SAFETY: `raw` is a valid open pipe fd owned by `fd` for the duration of these calls.
    unsafe {
        let flags = libc::fcntl(raw, libc::F_GETFL);
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(io::Error::last_os_error());
        }
        // Bounded 256 KiB pipe keeps kernel backpressure tight so ffmpeg never buffers bursts ahead.
        let _ = libc::fcntl(raw, libc::F_SETPIPE_SZ, 1 << 18);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn detects_live_extensions_case_insensitively() {
        for name in [
            "a.gif", "b.MP4", "c.webm", "d.mkv", "e.Mov", "f.avi", "g.m4v",
        ] {
            assert!(is_live_wallpaper(Path::new(name)), "{name}");
        }
        for name in ["a.png", "b.jpg", "c.webp", "noext"] {
            assert!(!is_live_wallpaper(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn compute_stream_size_scales_evenly_and_respects_viewport() {
        assert_eq!(compute_live_stream_size(1920, 1080, 50, true), (960, 540));
        assert_eq!(compute_live_stream_size(1920, 1080, 75, true), (1440, 810));
        assert_eq!(
            compute_live_stream_size(1920, 1080, 100, true),
            (1920, 1080)
        );
        assert_eq!(
            compute_live_stream_size(1920, 1080, 50, false),
            (1920, 1080)
        );
    }

    #[test]
    fn ffmpeg_args_drop_fps_before_fast_scale_cap_threads_and_omit_re() {
        let args = ffmpeg_stream_args(Path::new("/v/a.mp4"), 1440, 810, 999);
        assert!(args.windows(2).any(|w| w == ["-threads", "2"]));
        assert!(args.windows(2).any(|w| w == ["-stream_loop", "-1"]));
        // `-re` is intentionally omitted so SIGSTOP/SIGCONT never causes catch-up bursts.
        assert!(!args.contains(&"-re".to_owned()));
        assert!(args.contains(&"-dn".to_owned()));
        let vf = args
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].as_str())
            .expect("-vf arg");
        assert!(vf.starts_with("fps=30,scale=1440:810"));
        assert!(vf.contains("flags=fast_bilinear"));
        assert!(vf.ends_with("crop=1440:810"));
        assert!(args.windows(2).any(|w| w == ["-pix_fmt", "bgra"]));
        let slow = ffmpeg_stream_args(Path::new("a.gif"), 10, 10, 1);
        assert!(slow.iter().any(|a| a.starts_with("fps=5,")));

        let cached = ffmpeg_cached_stream_args(Path::new("/cache/a.mp4"));
        assert!(!cached.contains(&"-vf".to_owned()));
        assert!(!cached.contains(&"-re".to_owned()));
        assert!(cached.windows(2).any(|w| w == ["-pix_fmt", "bgra"]));
    }

    #[test]
    fn pause_controller_pauses_immediately_and_applies_resume_hysteresis() {
        let mut ctrl = LivePauseController::default();
        let t0 = Instant::now();
        assert_eq!(
            ctrl.evaluate(LivePauseInputs::default(), t0),
            LivePauseAction::Keep
        );
        assert!(!ctrl.is_paused());

        // Immediate pause on power-saver or occlusion.
        let occluded = LivePauseInputs {
            all_outputs_occluded: true,
            ..LivePauseInputs::default()
        };
        assert_eq!(ctrl.evaluate(occluded, t0), LivePauseAction::PauseNow);
        assert!(ctrl.is_paused());
        assert_eq!(ctrl.evaluate(occluded, t0), LivePauseAction::Keep);

        // Clearing condition schedules 1.5 s hysteresis instead of resuming immediately.
        let t1 = t0 + Duration::from_millis(500);
        assert_eq!(
            ctrl.evaluate(LivePauseInputs::default(), t1),
            LivePauseAction::ScheduleResume(LIVE_RESUME_HYSTERESIS)
        );
        assert!(ctrl.is_paused());

        // Re-triggering low battery cancels pending resume.
        let t2 = t1 + Duration::from_millis(800);
        let low_bat = LivePauseInputs {
            low_battery: true,
            ..LivePauseInputs::default()
        };
        assert_eq!(ctrl.evaluate(low_bat, t2), LivePauseAction::Keep);

        // Clearing again starts a fresh 1.5 s window and resumes once elapsed.
        let t3 = t2 + Duration::from_millis(100);
        assert_eq!(
            ctrl.evaluate(LivePauseInputs::default(), t3),
            LivePauseAction::ScheduleResume(LIVE_RESUME_HYSTERESIS)
        );
        let t4 = t3 + LIVE_RESUME_HYSTERESIS;
        assert_eq!(
            ctrl.evaluate(LivePauseInputs::default(), t4),
            LivePauseAction::ResumeNow
        );
        assert!(!ctrl.is_paused());
    }

    #[test]
    fn transcoded_path_depends_on_size_fps_and_mtime() {
        let dir = Path::new("/c");
        let a = transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 15);
        assert_eq!(
            a,
            transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 15)
        );
        assert_ne!(
            a,
            transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1920, 1080, 15)
        );
        assert_ne!(
            a,
            transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 30)
        );
    }

    #[test]
    fn assembler_collects_frames_across_chunks_and_detects_eof() {
        let mut asm = FrameAssembler::new(2, 2).expect("assembler");
        let mut data = Cursor::new((0..16u8).collect::<Vec<_>>());
        assert_eq!(asm.read_available(&mut data), FrameStep::Frame);
        assert_eq!(asm.frame()[15], 15);
        assert_eq!(asm.read_available(&mut data), FrameStep::Eof);
        assert!(FrameAssembler::new(0, 5).is_none());
    }

    #[test]
    fn poster_path_is_deterministic_and_mtime_sensitive() {
        let dir = Path::new("/c");
        let a = poster_path_for(dir, Path::new("/v/a.mp4"), 10, 0);
        assert_eq!(a, poster_path_for(dir, Path::new("/v/a.mp4"), 10, 0));
        assert_ne!(a, poster_path_for(dir, Path::new("/v/a.mp4"), 11, 0));
    }

    #[test]
    fn real_ffmpeg_extracts_poster_when_available() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let tmp = env::temp_dir().join(format!("evoker-live-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let gif = tmp.join("t.gif");
        let ok = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=64x48:rate=5:duration=1",
            ])
            .arg(&gif)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            let poster = ensure_poster(&gif).expect("poster");
            assert!(poster.is_file());
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
