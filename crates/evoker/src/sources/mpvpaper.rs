//! Optional `mpvpaper` GPU zero-copy backend for live wallpapers.
//!
//! When `mpvpaper` is installed in `PATH` and `wallpaper.live_backend` is `auto` or `mpvpaper`,
//! `evoker` delegates video playback to one `mpvpaper` process per monitor instead of streaming
//! raw BGRA frames through `ffmpeg` and allocating a live SHM ring inside `evoker`.
//! Pause/resume integrates with the same `LivePauseController` via mpv's Unix JSON IPC socket
//! (falling back to `SIGSTOP`/`SIGCONT` if the socket is not ready yet) and reaps all child
//! processes + sockets cleanly on drop.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use evoker_core::config::LiveBackend;

static IPC_SEQ: AtomicU64 = AtomicU64::new(1);

/// Concrete live wallpaper backend chosen at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLiveBackend {
    Mpvpaper,
    Builtin,
}

/// Checks whether an executable `mpvpaper` binary exists in `PATH`.
#[must_use]
pub fn is_mpvpaper_available() -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join("mpvpaper");
        fs::metadata(&candidate)
            .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
    })
}

/// Resolves the configured [`LiveBackend`] preference into a concrete runtime backend.
#[must_use]
pub fn resolve_live_backend(pref: LiveBackend) -> ResolvedLiveBackend {
    resolve_live_backend_with(pref, is_mpvpaper_available())
}

#[must_use]
pub(crate) const fn resolve_live_backend_with(
    pref: LiveBackend,
    mpvpaper_installed: bool,
) -> ResolvedLiveBackend {
    match pref {
        LiveBackend::Auto | LiveBackend::Mpvpaper if mpvpaper_installed => {
            ResolvedLiveBackend::Mpvpaper
        }
        LiveBackend::Auto | LiveBackend::Mpvpaper | LiveBackend::Builtin => {
            ResolvedLiveBackend::Builtin
        }
    }
}

/// Builds `mpvpaper` CLI arguments with GPU zero-copy options, scripts disabled
/// (`load-scripts=no` prevents `mpv-mpris` from hijacking MPRIS), and optional mpv IPC socket.
#[must_use]
pub fn mpvpaper_args(output: &str, video_path: &Path, ipc_socket: Option<&Path>) -> Vec<String> {
    let mut opts = String::from("no-audio loop hwdec=auto-safe panscan=1.0 load-scripts=no");
    if let Some(sock) = ipc_socket {
        opts.push_str(" input-ipc-server=");
        opts.push_str(&sock.to_string_lossy());
    }
    vec![
        "--mpv-options".to_owned(),
        opts,
        output.to_owned(),
        video_path.to_string_lossy().into_owned(),
    ]
}

fn ipc_socket_dir() -> PathBuf {
    if let Ok(runtime) = env::var("XDG_RUNTIME_DIR")
        && !runtime.is_empty()
    {
        return PathBuf::from(runtime).join("evoker");
    }
    env::temp_dir().join(format!("evoker-{}", std::process::id()))
}

fn send_mpv_ipc(socket: &Path, payload: &[u8]) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(50)));
    stream.write_all(payload).is_ok()
}

#[derive(Debug)]
struct MpvpaperProc {
    child: Child,
    ipc_socket: PathBuf,
    paused: bool,
    sigstopped: bool,
}

impl MpvpaperProc {
    fn pause(&mut self) {
        if self.paused {
            return;
        }
        if send_mpv_ipc(
            &self.ipc_socket,
            b"{\"command\":[\"set_property\",\"pause\",true]}\n",
        ) {
            self.paused = true;
            self.sigstopped = false;
            return;
        }
        #[allow(unsafe_code)]
        if let Ok(pid) = libc::pid_t::try_from(self.child.id())
            && pid > 1
        {
            // SAFETY: `pid` is the live direct child `mpvpaper` process owned by `self.child`.
            unsafe {
                let _ = libc::kill(pid, libc::SIGSTOP);
            }
            self.paused = true;
            self.sigstopped = true;
        }
    }

    fn resume(&mut self) {
        if !self.paused {
            return;
        }
        #[allow(unsafe_code)]
        if self.sigstopped
            && let Ok(pid) = libc::pid_t::try_from(self.child.id())
            && pid > 1
        {
            // SAFETY: `pid` is the live direct child `mpvpaper` process owned by `self.child`.
            unsafe {
                let _ = libc::kill(pid, libc::SIGCONT);
            }
            self.sigstopped = false;
        }
        let _ = send_mpv_ipc(
            &self.ipc_socket,
            b"{\"command\":[\"set_property\",\"pause\",false]}\n",
        );
        self.paused = false;
    }

    fn shutdown(&mut self) {
        #[allow(unsafe_code)]
        if self.sigstopped
            && let Ok(pid) = libc::pid_t::try_from(self.child.id())
            && pid > 1
        {
            // SAFETY: `pid` is the live direct child `mpvpaper` process owned by `self.child`.
            unsafe {
                let _ = libc::kill(pid, libc::SIGCONT);
            }
            self.sigstopped = false;
        }
        let _ = send_mpv_ipc(&self.ipc_socket, b"{\"command\":[\"quit\"]}\n");
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.ipc_socket);
    }
}

/// Active per-monitor `mpvpaper` child processes; cleanly reaped with sockets removed on drop.
#[derive(Debug)]
pub struct MpvpaperSession {
    procs: Vec<MpvpaperProc>,
}

impl MpvpaperSession {
    /// Spawns one `mpvpaper` process per output name (or `"*"` when no names are known).
    pub fn spawn(outputs: &[String], video_path: &Path) -> io::Result<Self> {
        let dir = ipc_socket_dir();
        let _ = fs::create_dir_all(&dir);
        let targets: Vec<&str> = if outputs.is_empty() {
            vec!["*"]
        } else {
            outputs.iter().map(String::as_str).collect()
        };
        let mut procs = Vec::with_capacity(targets.len());
        let pid = std::process::id();
        for output in targets {
            let seq = IPC_SEQ.fetch_add(1, Ordering::Relaxed);
            let sock = dir.join(format!("mpvpaper-{pid}-{seq}.sock"));
            let _ = fs::remove_file(&sock);
            let args = mpvpaper_args(output, video_path, Some(&sock));
            match Command::new("mpvpaper")
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => procs.push(MpvpaperProc {
                    child,
                    ipc_socket: sock,
                    paused: false,
                    sigstopped: false,
                }),
                Err(err) => {
                    for p in &mut procs {
                        p.shutdown();
                    }
                    return Err(err);
                }
            }
        }
        Ok(Self { procs })
    }

    /// Pauses playback on all managed monitors.
    pub fn pause(&mut self) {
        for p in &mut self.procs {
            p.pause();
        }
    }

    /// Resumes playback on all managed monitors.
    pub fn resume(&mut self) {
        for p in &mut self.procs {
            p.resume();
        }
    }
}

impl Drop for MpvpaperSession {
    fn drop(&mut self) {
        for p in &mut self.procs {
            p.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_backend_respects_preference_and_availability() {
        assert_eq!(
            resolve_live_backend_with(LiveBackend::Auto, true),
            ResolvedLiveBackend::Mpvpaper
        );
        assert_eq!(
            resolve_live_backend_with(LiveBackend::Auto, false),
            ResolvedLiveBackend::Builtin
        );
        assert_eq!(
            resolve_live_backend_with(LiveBackend::Mpvpaper, true),
            ResolvedLiveBackend::Mpvpaper
        );
        assert_eq!(
            resolve_live_backend_with(LiveBackend::Mpvpaper, false),
            ResolvedLiveBackend::Builtin
        );
        assert_eq!(
            resolve_live_backend_with(LiveBackend::Builtin, true),
            ResolvedLiveBackend::Builtin
        );
    }

    #[test]
    fn mpvpaper_args_include_gpu_zero_copy_and_ipc_socket() {
        let args = mpvpaper_args(
            "DP-1",
            Path::new("/wallpapers/loop.mp4"),
            Some(Path::new("/run/user/1000/evoker/mpvpaper-1.sock")),
        );
        assert_eq!(args[0], "--mpv-options");
        assert!(args[1].contains("no-audio"));
        assert!(args[1].contains("loop"));
        assert!(args[1].contains("hwdec=auto-safe"));
        assert!(args[1].contains("panscan=1.0"));
        assert!(args[1].contains("load-scripts=no"));
        assert!(args[1].contains("input-ipc-server=/run/user/1000/evoker/mpvpaper-1.sock"));
        assert_eq!(args[2], "DP-1");
        assert_eq!(args[3], "/wallpapers/loop.mp4");
    }

    #[test]
    fn mpvpaper_args_disable_scripts_without_ipc_socket() {
        let args = mpvpaper_args("*", Path::new("/wallpapers/rain.mp4"), None);
        assert_eq!(args[0], "--mpv-options");
        assert!(
            args[1]
                .split_whitespace()
                .any(|tok| tok == "load-scripts=no")
        );
        assert!(args[1].split_whitespace().any(|tok| tok == "no-audio"));
        assert!(args[1].split_whitespace().any(|tok| tok == "loop"));
        assert!(!args[1].contains("input-ipc-server="));
    }
}
