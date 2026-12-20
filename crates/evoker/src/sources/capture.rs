//! Screen capture (`niri msg action screenshot*`) and screen recording (`wf-recorder`).
//!
//! All external commands are invoked directly without a shell, `rec_dir` is validated to stay
//! strictly inside `$HOME`, and `wf-recorder` is stopped via `SIGINT` to its exact PID (waiting
//! up to 6 s for `.mkv` container finalization before escalating to `SIGTERM`).

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use evoker_core::{
    config::{CaptureConfig, RecAudioMode},
    ipc::CapAction,
};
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
    active_remux_mp4: bool,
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
            active_remux_mp4: false,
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
            active_remux_mp4: false,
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
        let default_sink = if config.rec_audio == RecAudioMode::System
            && !has_explicit_audio_arg(&config.rec_args)
        {
            resolve_default_pulse_sink()
        } else {
            None
        };
        let wf_args = build_wf_recorder_args(
            &config.rec_args,
            config.rec_audio,
            default_sink.as_deref(),
            &output_path,
        );

        let mut cmd = Command::new(&wf_bin);
        cmd.args(&wf_args)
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
        self.active_remux_mp4 = config.rec_remux_mp4;
        self.state = RecordingState::Recording {
            pid,
            output_path: Some(output_path.clone()),
            started_at: Instant::now(),
        };
        Ok(Some(output_path))
    }

    /// Stops an active `wf-recorder` process asynchronously so the IPC loop never blocks.
    ///
    /// Transitions immediately to `Idle` and delegates `SIGINT` grace wait, `SIGTERM` escalation,
    /// `child.wait()`, conditional `rec.pid` cleanup, and optional `.mp4` remux to a short
    /// background thread (`evoker-rec-stop`).
    pub fn stop_recording(&mut self) -> Result<bool, CaptureError> {
        let prev = std::mem::replace(&mut self.state, RecordingState::Idle);
        let RecordingState::Recording {
            pid, output_path, ..
        } = prev
        else {
            self.active_remux_mp4 = false;
            return Ok(false);
        };

        let child = self.child.take();
        let remux_mp4 = std::mem::take(&mut self.active_remux_mp4);
        let pid_path = self.pid_path.clone();

        let spawn_res = thread::Builder::new()
            .name("evoker-rec-stop".to_owned())
            .spawn(move || {
                finalize_recording_stop(pid, child, &pid_path, output_path.as_deref(), remux_mp4);
            });

        if spawn_res.is_err() {
            // Fallback if thread creation fails: at least signal the process.
            let _ = send_posix_signal(pid, libc::SIGINT);
            remove_pid_file_if_matches(&self.pid_path, pid);
        }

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
                    self.active_remux_mp4 = false;
                    remove_pid_file_if_matches(&self.pid_path, pid);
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
                    self.active_remux_mp4 = false;
                    remove_pid_file_if_matches(&self.pid_path, pid);
                    let msg = format!("failed polling wf-recorder: {err}");
                    self.state = RecordingState::Error(msg.clone());
                    PollOutcome::ExitedWithError(msg)
                }
            }
        } else if is_wf_recorder_proc(Path::new("/proc"), pid) {
            PollOutcome::StillRecording
        } else {
            self.active_remux_mp4 = false;
            remove_pid_file_if_matches(&self.pid_path, pid);
            self.state = RecordingState::Idle;
            PollOutcome::ExitedCleanly
        }
    }

    /// Stops any active recording and removes `rec.pid` during daemon shutdown.
    pub fn shutdown(&mut self) {
        let _ = self.stop_recording();
    }

    #[cfg(test)]
    fn transition_for_test(&mut self, next: RecordingState) {
        self.state = next;
    }

    #[cfg(test)]
    fn attach_child_for_test(&mut self, child: Child, output_path: Option<PathBuf>) {
        let pid = child.id();
        self.child = Some(child);
        self.state = RecordingState::Recording {
            pid,
            output_path,
            started_at: Instant::now(),
        };
    }
}

impl Drop for CaptureController {
    fn drop(&mut self) {
        let prev = std::mem::replace(&mut self.state, RecordingState::Idle);
        let mut child = self.child.take();
        if let RecordingState::Recording { pid, .. } = prev {
            let _ = send_posix_signal(pid, libc::SIGTERM);
            let exited = wait_for_child_or_proc(pid, &mut child, SIGTERM_GRACE_TIMEOUT);
            if !exited {
                let _ = send_posix_signal(pid, libc::SIGKILL);
            }
            if let Some(mut c) = child {
                let _ = c.wait();
            }
            remove_pid_file_if_matches(&self.pid_path, pid);
        } else if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn has_explicit_audio_arg(rec_args: &[String]) -> bool {
    rec_args
        .iter()
        .any(|arg| arg == "--audio" || arg == "-a" || arg.starts_with("--audio="))
}

fn resolve_default_pulse_sink() -> Option<String> {
    let output = Command::new("pactl")
        .arg("get-default-sink")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let sink = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if sink.is_empty() { None } else { Some(sink) }
}

fn build_wf_recorder_args(
    rec_args: &[String],
    rec_audio: RecAudioMode,
    default_sink: Option<&str>,
    output_path: &Path,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = rec_args.iter().map(OsString::from).collect();
    if !has_explicit_audio_arg(rec_args) {
        match rec_audio {
            RecAudioMode::None => {}
            RecAudioMode::System => {
                if let Some(sink) = default_sink.map(str::trim).filter(|s| !s.is_empty()) {
                    args.push(OsString::from(format!("--audio={sink}.monitor")));
                }
            }
            RecAudioMode::Mic => {
                args.push(OsString::from("--audio"));
            }
        }
    }
    args.push(OsString::from("-f"));
    args.push(output_path.as_os_str().to_os_string());
    args
}

fn remux_mp4_target_path(mkv_path: &Path) -> Option<PathBuf> {
    let ext = mkv_path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("mkv") {
        return None;
    }
    Some(mkv_path.with_extension("mp4"))
}

fn remux_mkv_to_mp4(mkv_path: &Path) {
    let Some(mp4_path) = remux_mp4_target_path(mkv_path) else {
        return;
    };
    let mkv_size = fs::metadata(mkv_path).map_or(0, |m| m.len());
    if mkv_size == 0 {
        return;
    }
    let status = Command::new("ffmpeg")
        .arg("-y")
        .arg("-i")
        .arg(mkv_path)
        .arg("-c")
        .arg("copy")
        .arg("-movflags")
        .arg("+faststart")
        .arg(&mp4_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if let Ok(exit) = status
        && exit.success()
        && fs::metadata(&mp4_path).map_or(0, |m| m.len()) > 0
    {
        let _ = fs::remove_file(mkv_path);
    }
}

fn remove_pid_file_if_matches(pid_path: &Path, expected_pid: u32) {
    let Ok(raw) = fs::read_to_string(pid_path) else {
        return;
    };
    if parse_pid_text(&raw) == Some(expected_pid) {
        let _ = fs::remove_file(pid_path);
    }
}

fn wait_for_child_or_proc(pid: u32, child: &mut Option<Child>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(c) = child.as_mut() {
            match c.try_wait() {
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

fn finalize_recording_stop(
    pid: u32,
    mut child: Option<Child>,
    pid_path: &Path,
    output_path: Option<&Path>,
    remux_mp4: bool,
) {
    let _ = send_posix_signal(pid, libc::SIGINT);
    let exited_on_int = wait_for_child_or_proc(pid, &mut child, SIGINT_GRACE_TIMEOUT);

    if !exited_on_int {
        let _ = send_posix_signal(pid, libc::SIGTERM);
        let exited_on_term = wait_for_child_or_proc(pid, &mut child, SIGTERM_GRACE_TIMEOUT);
        if !exited_on_term {
            let _ = send_posix_signal(pid, libc::SIGKILL);
        }
    }

    if let Some(mut c) = child {
        let _ = c.wait();
    }

    remove_pid_file_if_matches(pid_path, pid);

    if remux_mp4 && let Some(mkv_path) = output_path {
        remux_mkv_to_mp4(mkv_path);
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

    #[test]
    fn stop_recording_is_non_blocking_and_conditional_pid_cleanup_respects_new_pid() {
        use std::process::{Command, Stdio};

        let Some(tmp) = TempDirGuard::new("stop-nonblock") else {
            return;
        };
        let pid_file = tmp.path().join("rec.pid");

        // Verify conditional PID cleanup only removes when PID matches.
        assert!(fs::write(&pid_file, "54321\n").is_ok());
        super::remove_pid_file_if_matches(&pid_file, 11111);
        assert!(pid_file.exists());
        assert_eq!(
            fs::read_to_string(&pid_file).ok().as_deref(),
            Some("54321\n")
        );
        super::remove_pid_file_if_matches(&pid_file, 54321);
        assert!(!pid_file.exists());

        // Spawn a short-lived sleep child; stop_recording must return immediately without blocking.
        let Ok(child) = Command::new("sleep")
            .arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let child_pid = child.id();
        assert!(fs::write(&pid_file, format!("{child_pid}\n")).is_ok());

        let mut ctrl = CaptureController::for_test(pid_file, true, true);
        ctrl.attach_child_for_test(child, None);

        let started = Instant::now();
        let stopped = ctrl.stop_recording();
        let elapsed = started.elapsed();

        assert_eq!(stopped.ok(), Some(true));
        assert_eq!(ctrl.state(), &RecordingState::Idle);
        assert!(
            elapsed < Duration::from_millis(500),
            "stop_recording blocked for {elapsed:?}"
        );
    }

    #[test]
    fn build_wf_recorder_args_handles_audio_modes_and_explicit_override() {
        use std::ffi::OsString;

        use evoker_core::config::RecAudioMode;

        let out = Path::new("/home/user/Videos/evoker-2026.mkv");

        // None: no audio flag added.
        let args_none = super::build_wf_recorder_args(&[], RecAudioMode::None, Some("sink0"), out);
        assert_eq!(
            args_none,
            vec![OsString::from("-f"), OsString::from(out.as_os_str())]
        );

        // System with sink: adds --audio=<sink>.monitor.
        let args_sys = super::build_wf_recorder_args(
            &["-c".to_owned(), "h264_vaapi".to_owned()],
            RecAudioMode::System,
            Some("alsa_output.pci-0000.analog-stereo"),
            out,
        );
        assert_eq!(
            args_sys,
            vec![
                OsString::from("-c"),
                OsString::from("h264_vaapi"),
                OsString::from("--audio=alsa_output.pci-0000.analog-stereo.monitor"),
                OsString::from("-f"),
                OsString::from(out.as_os_str()),
            ]
        );

        // System without sink (pactl failed): continues video-only without aborting.
        let args_sys_fallback = super::build_wf_recorder_args(&[], RecAudioMode::System, None, out);
        assert_eq!(
            args_sys_fallback,
            vec![OsString::from("-f"), OsString::from(out.as_os_str())]
        );

        // Mic: adds --audio.
        let args_mic = super::build_wf_recorder_args(&[], RecAudioMode::Mic, Some("sink0"), out);
        assert_eq!(
            args_mic,
            vec![
                OsString::from("--audio"),
                OsString::from("-f"),
                OsString::from(out.as_os_str()),
            ]
        );

        // Explicit --audio / -a in rec_args is respected (no duplicate flag).
        let explicit = vec!["--audio=custom.monitor".to_owned()];
        let args_override =
            super::build_wf_recorder_args(&explicit, RecAudioMode::System, Some("sink0"), out);
        assert_eq!(
            args_override,
            vec![
                OsString::from("--audio=custom.monitor"),
                OsString::from("-f"),
                OsString::from(out.as_os_str()),
            ]
        );

        let explicit_short = vec!["-a".to_owned()];
        let args_override_short =
            super::build_wf_recorder_args(&explicit_short, RecAudioMode::Mic, None, out);
        assert_eq!(
            args_override_short,
            vec![
                OsString::from("-a"),
                OsString::from("-f"),
                OsString::from(out.as_os_str()),
            ]
        );
    }

    #[test]
    fn remux_mp4_target_path_converts_mkv_only() {
        assert_eq!(
            super::remux_mp4_target_path(Path::new("/home/user/Videos/clip.mkv")),
            Some(PathBuf::from("/home/user/Videos/clip.mp4"))
        );
        assert_eq!(
            super::remux_mp4_target_path(Path::new("/home/user/Videos/clip.MKV")),
            Some(PathBuf::from("/home/user/Videos/clip.mp4"))
        );
        assert_eq!(
            super::remux_mp4_target_path(Path::new("/home/user/Videos/clip.mp4")),
            None
        );
        assert_eq!(
            super::remux_mp4_target_path(Path::new("/home/user/Videos/clip")),
            None
        );
    }
}
