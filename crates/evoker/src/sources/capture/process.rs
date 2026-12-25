//! `wf-recorder` argument construction, audio sink lookup, ffmpeg remux, and stop teardown.

use super::*;

pub(super) fn has_explicit_audio_arg(rec_args: &[String]) -> bool {
    rec_args
        .iter()
        .any(|arg| arg == "--audio" || arg == "-a" || arg.starts_with("--audio="))
}

pub(super) fn resolve_default_pulse_sink() -> Option<String> {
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

pub(super) fn build_wf_recorder_args(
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

pub(super) fn remux_mp4_target_path(mkv_path: &Path) -> Option<PathBuf> {
    let ext = mkv_path.extension()?.to_str()?;
    if !ext.eq_ignore_ascii_case("mkv") {
        return None;
    }
    Some(mkv_path.with_extension("mp4"))
}

pub(super) fn remux_mkv_to_mp4(mkv_path: &Path) {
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

pub(super) fn remove_pid_file_if_matches(pid_path: &Path, expected_pid: u32) {
    let Ok(raw) = fs::read_to_string(pid_path) else {
        return;
    };
    if parse_pid_text(&raw) == Some(expected_pid) {
        let _ = fs::remove_file(pid_path);
    }
}

pub(super) fn wait_for_child_or_proc(
    pid: u32,
    child: &mut Option<Child>,
    timeout: Duration,
) -> bool {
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

pub(super) fn finalize_recording_stop(
    pid: u32,
    mut child: Option<Child>,
    pid_path: &Path,
    output_path: Option<&Path>,
    remux_mp4: bool,
) {
    let signal_if_valid = |child_opt: &Option<Child>, sig: libc::c_int| {
        if child_opt.is_some() || is_wf_recorder_proc(Path::new("/proc"), pid) {
            let _ = send_posix_signal(pid, sig);
        }
    };

    signal_if_valid(&child, libc::SIGINT);
    let exited_on_int = wait_for_child_or_proc(pid, &mut child, SIGINT_GRACE_TIMEOUT);

    if !exited_on_int {
        signal_if_valid(&child, libc::SIGTERM);
        let exited_on_term = wait_for_child_or_proc(pid, &mut child, SIGTERM_GRACE_TIMEOUT);
        if !exited_on_term {
            signal_if_valid(&child, libc::SIGKILL);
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
