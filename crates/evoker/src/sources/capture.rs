//! Screen capture (`niri msg action screenshot*`) and screen recording (`wf-recorder`).
//!
//! All external commands are invoked directly without a shell, `rec_dir` is validated to stay
//! strictly inside `$HOME`, and `wf-recorder` is stopped via `SIGINT` to its exact PID (waiting
//! up to 6 s for `.mkv` container finalization before escalating to `SIGTERM`).

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use evoker_core::{config::CaptureConfig, ipc::CapAction};
use thiserror::Error;

use crate::sources::desktop_entries::spawn_detached;

/// Default PID file name inside `$XDG_RUNTIME_DIR/evoker/`.
pub const REC_PID_FILENAME: &str = "rec.pid";

/// Maximum wait after `SIGINT` so `wf-recorder` can flush and close the `.mkv` container cleanly.
const SIGINT_GRACE_TIMEOUT: Duration = Duration::from_millis(6000);
/// Wait after escalating to `SIGTERM` before giving up on reaping.
const SIGTERM_GRACE_TIMEOUT: Duration = Duration::from_millis(500);
/// Polling interval while waiting for `wf-recorder` to exit during stop.
const STOP_POLL_STEP: Duration = Duration::from_millis(50);

/// Errors returned by capture and recording operations.
#[derive(Debug, Error)]
pub enum CaptureError {
    /// Required external binary (`niri` or `wf-recorder`) is not installed in `PATH`.
    #[error("unavailable")]
    Unavailable,

    /// Configured `[capture].rec_dir` is invalid or escapes `$HOME`.
    #[error("invalid capture.rec_dir: {0}")]
    InvalidRecDir(String),

    /// Failed spawning or managing external process / filesystem resources.
    #[error("{0}")]
    Process(String),
}

/// Result of reconciling an existing `rec.pid` file at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PidReconcile {
    /// No `rec.pid` file was present.
    None,
    /// An active `wf-recorder` process matched `rec.pid` and was adopted.
    Adopted(u32),
    /// A stale, malformed, or non-`wf-recorder` `rec.pid` file was removed.
    CleanedStale,
}

/// Current state of the screen recorder state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingState {
    Idle,
    Recording {
        pid: u32,
        output_path: Option<PathBuf>,
        started_at: Instant,
    },
    Error(String),
}

/// Outcome of polling an active `wf-recorder` process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PollOutcome {
    /// Not currently recording.
    Idle,
    /// `wf-recorder` is still running.
    StillRecording,
    /// `wf-recorder` exited cleanly (status 0 or adopted process ended).
    ExitedCleanly,
    /// `wf-recorder` exited unexpectedly with a non-zero status or wait error.
    ExitedWithError(String),
}

/// Resolves `$XDG_RUNTIME_DIR/evoker/rec.pid` with fallback `/tmp/evoker-<uid>/rec.pid`.
#[must_use]
pub fn rec_pid_path(runtime_evoker_dir: Option<&Path>, uid: u32) -> PathBuf {
    match runtime_evoker_dir {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(REC_PID_FILENAME),
        _ => PathBuf::from(format!("/tmp/evoker-{uid}/{REC_PID_FILENAME}")),
    }
}

/// Maps a [`CapAction`] to the exact `niri msg action <subaction>` argument.
#[must_use]
pub const fn cap_niri_subaction(action: CapAction) -> &'static str {
    match action {
        CapAction::Ui => "screenshot",
        CapAction::Screen => "screenshot-screen",
        CapAction::Window => "screenshot-window",
    }
}

/// Formats elapsed recording time as `MM:SS` (never panics).
#[must_use]
pub fn format_elapsed_mm_ss(elapsed: Duration) -> String {
    let total_secs = elapsed.as_secs();
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}

/// Formats a recording filename as `evoker-YYYYMMDD-HHMMSS.mkv`.
#[must_use]
pub fn format_recording_filename(now: DateTime<Local>) -> String {
    format!("evoker-{}.mkv", now.format("%Y%m%d-%H%M%S"))
}

/// Finds an executable binary named `program` in `path_env`.
#[must_use]
pub fn find_in_path(program: &str, path_env: Option<&OsStr>) -> Option<PathBuf> {
    if program.is_empty() || program.contains('/') || program.contains('\0') {
        return None;
    }
    let paths = path_env?;
    for dir in env::split_paths(paths) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(program);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

/// Expands `~`, rejects `..` traversal, normalizes `.` components, resolves symlinks on the
/// deepest existing ancestor, and verifies the resulting directory is strictly inside `home_dir`.
pub fn validate_rec_dir(raw_dir: &str, home_dir: Option<&Path>) -> Result<PathBuf, CaptureError> {
    let trimmed = raw_dir.trim();
    if trimmed.is_empty() {
        return Err(CaptureError::InvalidRecDir(
            "path must not be empty".to_owned(),
        ));
    }
    if trimmed.contains('\0') {
        return Err(CaptureError::InvalidRecDir(
            "path must not contain NUL bytes".to_owned(),
        ));
    }

    let Some(home) = home_dir.filter(|p| p.is_absolute()) else {
        return Err(CaptureError::InvalidRecDir(
            "HOME is unset or not an absolute path".to_owned(),
        ));
    };

    let expanded = if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home.join(rest)
    } else if trimmed.starts_with('~') {
        return Err(CaptureError::InvalidRecDir(
            "~user paths are not supported".to_owned(),
        ));
    } else {
        PathBuf::from(trimmed)
    };

    if !expanded.is_absolute() {
        return Err(CaptureError::InvalidRecDir(
            "rec_dir must be absolute or start with `~/`".to_owned(),
        ));
    }

    let mut normalized = PathBuf::new();
    for component in expanded.components() {
        match component {
            Component::ParentDir => {
                return Err(CaptureError::InvalidRecDir(
                    "parent directory traversal (`..`) is not allowed".to_owned(),
                ));
            }
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }

    let canonical_home = fs::canonicalize(home).unwrap_or_else(|_| normalize_no_parent(home));
    let resolved = canonicalize_with_nonexistent_tail(&normalized);

    if !resolved.starts_with(&canonical_home) || resolved == canonical_home {
        return Err(CaptureError::InvalidRecDir(format!(
            "`{trimmed}` must resolve strictly inside `$HOME`"
        )));
    }

    Ok(resolved)
}

fn normalize_no_parent(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        if component != Component::CurDir {
            out.push(component.as_os_str());
        }
    }
    out
}

fn canonicalize_with_nonexistent_tail(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut tail = Vec::new();
    loop {
        if let Ok(canon) = fs::canonicalize(existing) {
            let mut full = canon;
            for seg in tail.into_iter().rev() {
                full.push(seg);
            }
            return full;
        }
        let Some(name) = existing.file_name() else {
            return path.to_path_buf();
        };
        tail.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            return path.to_path_buf();
        };
        existing = parent;
    }
}

/// Parses a `rec.pid` file's text into a valid user-space PID (`> 1` and `<= i32::MAX`).
#[must_use]
pub fn parse_pid_text(content: &str) -> Option<u32> {
    let pid = content.trim().parse::<u32>().ok()?;
    let pid_i32 = i32::try_from(pid).ok()?;
    if pid_i32 <= 1 {
        return None;
    }
    Some(pid)
}

/// Checks whether `<proc_root>/<pid>` is a live (non-zombie) `wf-recorder` process.
#[must_use]
pub fn is_wf_recorder_proc(proc_root: &Path, pid: u32) -> bool {
    if pid <= 1 || i32::try_from(pid).is_err() {
        return false;
    }
    let proc_dir = proc_root.join(pid.to_string());
    if !proc_dir.is_dir() {
        return false;
    }

    // Reject zombie processes (dead, awaiting reap).
    if let Ok(status) = fs::read_to_string(proc_dir.join("status"))
        && status
            .lines()
            .any(|line| line.starts_with("State:") && line.contains('\t') && line.contains("Z"))
    {
        return false;
    }

    if let Ok(comm) = fs::read_to_string(proc_dir.join("comm"))
        && comm.trim() == "wf-recorder"
    {
        return true;
    }

    if let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) {
        let first = cmdline.split(|&b| b == 0).next().unwrap_or_default();
        if let Ok(arg0) = std::str::from_utf8(first)
            && Path::new(arg0)
                .file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| name == "wf-recorder")
        {
            return true;
        }
    }

    false
}

/// Inspects `pid_path` against `proc_root`: adopts a live `wf-recorder` PID or cleans up
/// malformed/dead/reused PID files.
pub fn reconcile_pid_file(pid_path: &Path, proc_root: &Path) -> PidReconcile {
    let content = match fs::read_to_string(pid_path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return PidReconcile::None,
        Err(_) => {
            let _ = fs::remove_file(pid_path);
            return PidReconcile::CleanedStale;
        }
    };

    if let Some(pid) = parse_pid_text(&content)
        && is_wf_recorder_proc(proc_root, pid)
    {
        return PidReconcile::Adopted(pid);
    }

    let _ = fs::remove_file(pid_path);
    PidReconcile::CleanedStale
}

fn write_pid_file(pid_path: &Path, pid: u32) -> io::Result<()> {
    if let Some(parent) = pid_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(pid_path, format!("{pid}\n"))
}

fn send_posix_signal(pid: u32, signal: libc::c_int) -> Result<(), io::Error> {
    let pid_t = libc::pid_t::try_from(pid).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "PID out of range for libc::pid_t",
        )
    })?;
    if pid_t <= 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "refusing to signal PID <= 1",
        ));
    }
    // SAFETY: `pid_t > 1` targets a single verified process with a standard POSIX signal.
    #[allow(unsafe_code)]
    let rc = unsafe { libc::kill(pid_t, signal) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Controller for `CAP` (`niri msg action screenshot*`) and `REC` (`wf-recorder`).
pub struct CaptureController {
    pid_path: PathBuf,
    cap_available: bool,
    rec_available: bool,
    state: RecordingState,
    child: Option<Child>,
}

impl CaptureController {
    /// Probes `niri` and `wf-recorder` in `PATH` and reconciles any orphaned `rec.pid`.
    #[must_use]
    pub fn new(pid_path: PathBuf) -> Self {
        let path_env = env::var_os("PATH");
        let cap_available = find_in_path("niri", path_env.as_deref()).is_some();
        let rec_available = find_in_path("wf-recorder", path_env.as_deref()).is_some();

        let state = match reconcile_pid_file(&pid_path, Path::new("/proc")) {
            PidReconcile::Adopted(pid) => RecordingState::Recording {
                pid,
                output_path: None,
                started_at: Instant::now(),
            },
            PidReconcile::None | PidReconcile::CleanedStale => RecordingState::Idle,
        };

        Self {
            pid_path,
            cap_available,
            rec_available,
            state,
            child: None,
        }
    }

    /// Creates a controller with explicit availability flags (useful for pure unit tests).
    #[cfg(test)]
    #[must_use]
    pub fn for_test(pid_path: PathBuf, cap_available: bool, rec_available: bool) -> Self {
        Self {
            pid_path,
            cap_available,
            rec_available,
            state: RecordingState::Idle,
            child: None,
        }
    }

    #[must_use]
    pub const fn cap_available(&self) -> bool {
        self.cap_available
    }

    #[must_use]
    pub const fn rec_available(&self) -> bool {
        self.rec_available
    }

    #[must_use]
    pub const fn is_recording(&self) -> bool {
        matches!(self.state, RecordingState::Recording { .. })
    }

    #[must_use]
    pub const fn has_error(&self) -> bool {
        matches!(self.state, RecordingState::Error(_))
    }

    #[cfg(test)]
    #[must_use]
    pub const fn state(&self) -> &RecordingState {
        &self.state
    }

    /// Returns `"REC MM:SS"` while recording, or `"REC"` otherwise.
    #[must_use]
    pub fn rec_bar_label(&self, now: Instant) -> String {
        match &self.state {
            RecordingState::Recording { started_at, .. } => {
                let elapsed = now.saturating_duration_since(*started_at);
                format!("REC {}", format_elapsed_mm_ss(elapsed))
            }
            RecordingState::Idle | RecordingState::Error(_) => "REC".to_owned(),
        }
    }

    /// Launches `niri msg action screenshot|screenshot-screen|screenshot-window` detached.
    pub fn trigger_capture(&mut self, action: CapAction) -> Result<(), CaptureError> {
        let path_env = env::var_os("PATH");
        let Some(niri_bin) = find_in_path("niri", path_env.as_deref()) else {
            self.cap_available = false;
            return Err(CaptureError::Unavailable);
        };
        self.cap_available = true;

        let argv = [
            niri_bin.to_string_lossy().into_owned(),
            "msg".to_owned(),
            "action".to_owned(),
            cap_niri_subaction(action).to_owned(),
        ];
        spawn_detached(&argv, None).map_err(|err| CaptureError::Process(err.to_string()))
    }

    /// Starts `wf-recorder` directly (no shell) into a validated `rec_dir` inside `$HOME`.
    /// Idempotent when already recording.
    pub fn start_recording(
        &mut self,
        config: &CaptureConfig,
        home_dir: Option<&Path>,
    ) -> Result<Option<PathBuf>, CaptureError> {
        let _ = self.poll_recording();
        if let RecordingState::Recording { output_path, .. } = &self.state {
            return Ok(output_path.clone());
        }

        let path_env = env::var_os("PATH");
        let Some(wf_bin) = find_in_path("wf-recorder", path_env.as_deref()) else {
            self.rec_available = false;
            return Err(CaptureError::Unavailable);
        };
        self.rec_available = true;

        let rec_dir = validate_rec_dir(&config.rec_dir, home_dir)?;
        fs::create_dir_all(&rec_dir).map_err(|err| {
            let msg = format!("failed creating rec_dir `{}`: {err}", rec_dir.display());
            self.state = RecordingState::Error(msg.clone());
            CaptureError::Process(msg)
        })?;

        let output_path = rec_dir.join(format_recording_filename(Local::now()));
        let mut cmd = Command::new(&wf_bin);
        cmd.args(&config.rec_args)
            .arg("-f")
            .arg(&output_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        let child = cmd.spawn().map_err(|err| {
            let msg = format!("failed spawning wf-recorder: {err}");
            self.state = RecordingState::Error(msg.clone());
            CaptureError::Process(msg)
        })?;

        let pid = child.id();
        let _ = write_pid_file(&self.pid_path, pid);

        self.child = Some(child);
        self.state = RecordingState::Recording {
            pid,
            output_path: Some(output_path.clone()),
            started_at: Instant::now(),
        };
        Ok(Some(output_path))
    }

    /// Stops an active `wf-recorder` process by sending `SIGINT` to its exact PID, waiting up to
    /// 6 s so the `.mkv` container flushes cleanly, and escalating to `SIGTERM` only if
    /// it is still running. Always removes `rec.pid`.
    pub fn stop_recording(&mut self) -> Result<bool, CaptureError> {
        let RecordingState::Recording { pid, .. } = self.state else {
            let _ = fs::remove_file(&self.pid_path);
            if matches!(self.state, RecordingState::Error(_)) {
                self.state = RecordingState::Idle;
            }
            return Ok(false);
        };

        let _ = send_posix_signal(pid, libc::SIGINT);
        let exited_on_int = self.wait_for_exit(pid, SIGINT_GRACE_TIMEOUT);

        if !exited_on_int {
            let _ = send_posix_signal(pid, libc::SIGTERM);
            let _ = self.wait_for_exit(pid, SIGTERM_GRACE_TIMEOUT);
        }

        self.child = None;
        let _ = fs::remove_file(&self.pid_path);
        self.state = RecordingState::Idle;
        Ok(true)
    }

    /// Polls the active recording child (or adopted PID) to detect unexpected exit.
    pub fn poll_recording(&mut self) -> PollOutcome {
        let RecordingState::Recording { pid, .. } = self.state else {
            return PollOutcome::Idle;
        };

        if let Some(ref mut child) = self.child {
            match child.try_wait() {
                Ok(None) => PollOutcome::StillRecording,
                Ok(Some(status)) => {
                    self.child = None;
                    let _ = fs::remove_file(&self.pid_path);
                    if status.success() {
                        self.state = RecordingState::Idle;
                        PollOutcome::ExitedCleanly
                    } else {
                        let msg = format!("wf-recorder exited with {status}");
                        self.state = RecordingState::Error(msg.clone());
                        PollOutcome::ExitedWithError(msg)
                    }
                }
                Err(err) => {
                    self.child = None;
                    let _ = fs::remove_file(&self.pid_path);
                    let msg = format!("failed polling wf-recorder: {err}");
                    self.state = RecordingState::Error(msg.clone());
                    PollOutcome::ExitedWithError(msg)
                }
            }
        } else if is_wf_recorder_proc(Path::new("/proc"), pid) {
            PollOutcome::StillRecording
        } else {
            let _ = fs::remove_file(&self.pid_path);
            self.state = RecordingState::Idle;
            PollOutcome::ExitedCleanly
        }
    }

    /// Stops any active recording and removes `rec.pid` during daemon shutdown.
    pub fn shutdown(&mut self) {
        let _ = self.stop_recording();
    }

    fn wait_for_exit(&mut self, pid: u32, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(ref mut child) = self.child {
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => return true,
                    Ok(None) => {}
                }
            } else if !is_wf_recorder_proc(Path::new("/proc"), pid) {
                return true;
            }

            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(STOP_POLL_STEP);
        }
    }

    #[cfg(test)]
    fn transition_for_test(&mut self, next: RecordingState) {
        self.state = next;
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use chrono::{Local, TimeZone as _};
    use evoker_core::ipc::CapAction;

    use super::{
        CaptureController, PidReconcile, PollOutcome, RecordingState, cap_niri_subaction,
        format_elapsed_mm_ss, format_recording_filename, is_wf_recorder_proc, parse_pid_text,
        rec_pid_path, reconcile_pid_file, validate_rec_dir,
    };

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Option<Self> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-capture-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            fs::create_dir_all(&dir).ok()?;
            Some(Self(dir))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn validate_rec_dir_accepts_paths_inside_home_and_rejects_escapes() {
        let Some(home) = TempDirGuard::new("home") else {
            return;
        };
        let Some(outside) = TempDirGuard::new("outside") else {
            return;
        };

        // Valid paths inside $HOME (existing and non-existing).
        let videos = validate_rec_dir("~/Videos", Some(home.path()));
        assert!(videos.is_ok());
        assert_eq!(videos.ok(), Some(home.path().join("Videos")));

        let nested = validate_rec_dir("~/Videos/./clips", Some(home.path()));
        assert_eq!(nested.ok(), Some(home.path().join("Videos/clips")));

        let abs_inside = home.path().join("Captures");
        let abs_str = abs_inside.to_string_lossy().into_owned();
        assert_eq!(
            validate_rec_dir(&abs_str, Some(home.path())).ok(),
            Some(abs_inside)
        );

        // Reject outside $HOME, HOME itself, relative paths, ~user, and `..` escapes.
        assert!(validate_rec_dir("~", Some(home.path())).is_err());
        assert!(validate_rec_dir("/tmp/evoker-outside", Some(home.path())).is_err());
        assert!(validate_rec_dir("Videos", Some(home.path())).is_err());
        assert!(validate_rec_dir("~other/Videos", Some(home.path())).is_err());
        assert!(validate_rec_dir("~/Videos/../../etc", Some(home.path())).is_err());
        assert!(validate_rec_dir("~/../outside", Some(home.path())).is_err());
        assert!(validate_rec_dir("", Some(home.path())).is_err());
        assert!(validate_rec_dir("~/Videos", None).is_err());

        // Symlink inside $HOME pointing outside $HOME must be rejected.
        let link_path = home.path().join("escape_link");
        if symlink(outside.path(), &link_path).is_ok() {
            assert!(validate_rec_dir("~/escape_link", Some(home.path())).is_err());
            assert!(validate_rec_dir("~/escape_link/sub", Some(home.path())).is_err());
        }
    }

    #[test]
    fn recording_filename_and_elapsed_formatting() {
        let dt = Local.with_ymd_and_hms(2026, 4, 15, 9, 5, 3).single();
        assert!(dt.is_some());
        if let Some(dt) = dt {
            assert_eq!(format_recording_filename(dt), "evoker-20260415-090503.mkv");
        }

        assert_eq!(format_elapsed_mm_ss(Duration::from_secs(0)), "00:00");
        assert_eq!(format_elapsed_mm_ss(Duration::from_secs(12)), "00:12");
        assert_eq!(format_elapsed_mm_ss(Duration::from_secs(65)), "01:05");
        assert_eq!(format_elapsed_mm_ss(Duration::from_secs(3661)), "61:01");
    }

    #[test]
    fn cap_subactions_and_pid_path_resolution() {
        assert_eq!(cap_niri_subaction(CapAction::Ui), "screenshot");
        assert_eq!(cap_niri_subaction(CapAction::Screen), "screenshot-screen");
        assert_eq!(cap_niri_subaction(CapAction::Window), "screenshot-window");

        assert_eq!(
            rec_pid_path(Some(Path::new("/run/user/1000/evoker")), 1000),
            PathBuf::from("/run/user/1000/evoker/rec.pid")
        );
        assert_eq!(
            rec_pid_path(None, 1000),
            PathBuf::from("/tmp/evoker-1000/rec.pid")
        );
    }

    #[test]
    fn orphan_pid_reconcile_adopts_wf_recorder_and_cleans_stale_or_foreign() {
        let Some(tmp) = TempDirGuard::new("pid") else {
            return;
        };
        let proc_root = tmp.path().join("proc");
        let pid_file = tmp.path().join("rec.pid");

        // 1. Missing PID file -> None.
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::None
        );

        // 2. Malformed PID file -> cleaned.
        assert!(fs::write(&pid_file, "not-a-pid\n").is_ok());
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::CleanedStale
        );
        assert!(!pid_file.exists());

        // 3. Dead PID (no /proc/<pid>) -> cleaned.
        assert!(fs::write(&pid_file, "42424\n").is_ok());
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::CleanedStale
        );
        assert!(!pid_file.exists());

        // 4. Foreign process in /proc/<pid>/comm -> cleaned.
        let foreign_dir = proc_root.join("42425");
        assert!(fs::create_dir_all(&foreign_dir).is_ok());
        assert!(fs::write(foreign_dir.join("comm"), "firefox\n").is_ok());
        assert!(fs::write(&pid_file, "42425\n").is_ok());
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::CleanedStale
        );
        assert!(!pid_file.exists());

        // 5. Zombie wf-recorder -> cleaned.
        let zombie_dir = proc_root.join("42426");
        assert!(fs::create_dir_all(&zombie_dir).is_ok());
        assert!(fs::write(zombie_dir.join("comm"), "wf-recorder\n").is_ok());
        assert!(fs::write(zombie_dir.join("status"), "State:\tZ (zombie)\n").is_ok());
        assert!(!is_wf_recorder_proc(&proc_root, 42426));
        assert!(fs::write(&pid_file, "42426\n").is_ok());
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::CleanedStale
        );
        assert!(!pid_file.exists());

        // 6. Live wf-recorder -> adopted and file preserved.
        let live_dir = proc_root.join("42427");
        assert!(fs::create_dir_all(&live_dir).is_ok());
        assert!(fs::write(live_dir.join("comm"), "wf-recorder\n").is_ok());
        assert!(fs::write(live_dir.join("status"), "State:\tS (sleeping)\n").is_ok());
        assert!(fs::write(&pid_file, "42427\n").is_ok());
        assert_eq!(
            reconcile_pid_file(&pid_file, &proc_root),
            PidReconcile::Adopted(42427)
        );
        assert!(pid_file.exists());

        // PID parser edge cases.
        assert_eq!(parse_pid_text("0"), None);
        assert_eq!(parse_pid_text("1"), None);
        assert_eq!(parse_pid_text("-5"), None);
        assert_eq!(parse_pid_text("12345\n"), Some(12345));
    }

    #[test]
    fn state_machine_idle_recording_error_and_bar_label() {
        let Some(tmp) = TempDirGuard::new("sm") else {
            return;
        };
        let pid_file = tmp.path().join("rec.pid");
        let mut ctrl = CaptureController::for_test(pid_file, true, true);

        let t0 = Instant::now();
        assert!(!ctrl.is_recording());
        assert!(!ctrl.has_error());
        assert_eq!(ctrl.rec_bar_label(t0), "REC");
        assert_eq!(ctrl.poll_recording(), PollOutcome::Idle);

        ctrl.transition_for_test(RecordingState::Recording {
            pid: 999_999,
            output_path: Some(PathBuf::from("/tmp/out.mkv")),
            started_at: t0,
        });
        assert!(ctrl.is_recording());
        assert!(!ctrl.has_error());
        assert_eq!(
            ctrl.rec_bar_label(t0 + Duration::from_secs(12)),
            "REC 00:12"
        );

        // Error state clears recording flag and reports error.
        ctrl.transition_for_test(RecordingState::Error(
            "wf-recorder exited with 1".to_owned(),
        ));
        assert!(!ctrl.is_recording());
        assert!(ctrl.has_error());
        assert_eq!(ctrl.rec_bar_label(t0), "REC");

        // Stopping from error resets cleanly to Idle.
        assert_eq!(ctrl.stop_recording().ok(), Some(false));
        assert_eq!(ctrl.state(), &RecordingState::Idle);
    }
}
