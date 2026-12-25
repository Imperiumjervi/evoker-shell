//! Live wallpaper support (`.gif`, `.mp4`, `.webm`, `.mkv`, `.mov`, `.avi`, `.m4v`) driven by a
//! single `ffmpeg` child process that streams raw `BGRA` frames over a bounded pipe.
//!
//! Zero extra crates and zero background threads: `ffmpeg` drops surplus frames BEFORE fast
//! bilinear scaling (`fps={fps},scale=...:flags=fast_bilinear`), runs with bounded threads
//! (`-threads 2`), and optionally renders at `50%` or `75%` resolution while Wayland's
//! `wp_viewporter` upscales on the GPU at zero CPU cost. A cached static *poster* frame keeps
//! palette extraction, thumbnails and the overview backdrop working like regular images.

use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use evoker_core::config::{LIVE_FPS_MAX, LIVE_FPS_MIN, LIVE_SCALE_PCT_MAX, LIVE_SCALE_PCT_MIN};

use crate::sources::thumbs::{cache_key_for, file_mtime};

static POSTER_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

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

/// Builds the low-CPU `ffmpeg` argv streaming looped, real-time-paced `BGRA` cover frames.
///
/// Key optimizations:
/// - `fps={fps}` runs BEFORE `scale`/`crop` so surplus frames are never scaled.
/// - `flags=fast_bilinear` avoids heavy bicubic scaling on every frame.
/// - `-threads 2` prevents `ffmpeg` from spinning all host CPU cores.
/// - `-an -sn -dn` skips audio, subtitle, and data streams.
#[must_use]
pub fn ffmpeg_stream_args(src: &Path, width: u32, height: u32, fps: u16) -> Vec<String> {
    let fps = fps.clamp(LIVE_FPS_MIN, LIVE_FPS_MAX);
    vec![
        "-v".into(),
        "error".into(),
        "-threads".into(),
        "2".into(),
        "-re".into(),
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

/// Spawned `ffmpeg` process; killed and reaped on drop.
#[derive(Debug)]
pub struct LiveStream {
    child: Child,
}

impl LiveStream {
    /// Spawns `ffmpeg` and returns the stream plus its non-blocking stdout pipe.
    pub fn spawn(src: &Path, width: u32, height: u32, fps: u16) -> io::Result<(Self, File)> {
        let mut child = Command::new("ffmpeg")
            .args(ffmpeg_stream_args(src, width, height, fps))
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
        Ok((Self { child }, File::from(fd)))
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
    fn ffmpeg_args_drop_fps_before_fast_scale_and_cap_threads() {
        let args = ffmpeg_stream_args(Path::new("/v/a.mp4"), 1440, 810, 999);
        assert!(args.windows(2).any(|w| w == ["-threads", "2"]));
        assert!(args.windows(2).any(|w| w == ["-stream_loop", "-1"]));
        assert!(args.contains(&"-re".to_owned()));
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
