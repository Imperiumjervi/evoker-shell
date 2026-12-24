use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use evoker_core::ipc::CapAction;

use crate::sources::clock::LocalDateTime;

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
    let dt = LocalDateTime {
        year: 2026,
        month: 4,
        day: 15,
        weekday: 3,
        hour: 9,
        minute: 5,
        second: 3,
        nanosecond: 0,
    };
    assert_eq!(format_recording_filename(dt), "evoker-20260415-090503.mkv");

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
