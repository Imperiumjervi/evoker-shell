//! Lightweight off-thread privacy indicator detection (`MIC` / `CAM`).
//!
//! - Microphone state (`muted`, `available`, `capturing`) is driven directly by the event-driven
//!   audio backend (`0` polling).
//! - Camera activity is detected on a low-frequency background thread by scanning `/proc/<pid>/fd`
//!   symlinks targeting `/dev/video*`, emitting only on state changes.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use calloop::channel::{self, Channel, Sender};

const CAM_SCAN_INTERVAL: Duration = Duration::from_secs(3);

/// Event emitted by the background camera watcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyEvent {
    CameraActive(bool),
}

/// Consolidated privacy indicator state rendered on bars.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyState {
    pub mic_available: bool,
    pub mic_muted: bool,
    pub mic_capturing: bool,
    pub cam_active: bool,
}

impl PrivacyState {
    /// Compact `MIC` bar chip label (`None` when microphone is unavailable).
    #[must_use]
    pub const fn mic_chip_label(self) -> Option<&'static str> {
        if !self.mic_available {
            return None;
        }
        if self.mic_muted {
            Some("MIC×")
        } else if self.mic_capturing {
            Some("● MIC")
        } else {
            Some("MIC")
        }
    }

    /// Compact `CAM` bar chip label (`Some("● CAM")` only while a camera device is open).
    #[must_use]
    pub const fn cam_chip_label(self) -> Option<&'static str> {
        if self.cam_active {
            Some("● CAM")
        } else {
            None
        }
    }
}

/// Pure check over a `/proc`-shaped root for any open file descriptor pointing to `/dev/video*`.
#[must_use]
pub fn scan_proc_for_camera(proc_root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(proc_root) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let fd_dir = entry.path().join("fd");
        let Ok(fds) = fs::read_dir(fd_dir) else {
            continue;
        };
        for fd_entry in fds.flatten() {
            if let Ok(target) = fs::read_link(fd_entry.path())
                && is_video_device_path(&target)
            {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when `path` targets a V4L2 camera device (`/dev/video<N>`).
#[must_use]
pub fn is_video_device_path(path: &Path) -> bool {
    let Some(s) = path.to_str() else {
        return false;
    };
    s.strip_prefix("/dev/video")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Lifecycle handle for the background camera monitor thread.
pub struct PrivacyHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl PrivacyHandle {
    #[must_use]
    pub fn noop() -> Self {
        Self { stop: None }
    }

    pub fn shutdown(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl Drop for PrivacyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Spawns a single low-frequency background thread that monitors `/dev/video*` holders.
#[must_use]
pub fn spawn_camera_watcher() -> (Channel<PrivacyEvent>, PrivacyHandle) {
    let (tx, rx) = channel::channel();
    let stopped = Arc::new(AtomicBool::new(false));
    let (wake_tx, wake_rx) = mpsc::channel::<()>();
    let worker_stopped = Arc::clone(&stopped);
    let thread = thread::Builder::new()
        .name("evoker-privacy".to_owned())
        .spawn(move || run_camera_loop(tx, wake_rx, worker_stopped))
        .ok();
    let handle = match thread {
        Some(join_handle) => PrivacyHandle {
            stop: Some(Box::new(move || {
                stopped.store(true, Ordering::Release);
                let _ = wake_tx.send(());
                let _ = join_handle.join();
            })),
        },
        None => PrivacyHandle::noop(),
    };
    (rx, handle)
}

fn run_camera_loop(
    tx: Sender<PrivacyEvent>,
    wake_rx: mpsc::Receiver<()>,
    stopped: Arc<AtomicBool>,
) {
    let proc_root = Path::new("/proc");
    let mut last: Option<bool> = None;
    while !stopped.load(Ordering::Acquire) {
        let active = scan_proc_for_camera(proc_root);
        if last != Some(active) {
            last = Some(active);
            if tx.send(PrivacyEvent::CameraActive(active)).is_err() {
                break;
            }
        }
        match wake_rx.recv_timeout(CAM_SCAN_INTERVAL) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_device_path_matches_v4l2_nodes_only() {
        assert!(is_video_device_path(Path::new("/dev/video0")));
        assert!(is_video_device_path(Path::new("/dev/video12")));
        assert!(!is_video_device_path(Path::new("/dev/video")));
        assert!(!is_video_device_path(Path::new("/dev/video0a")));
        assert!(!is_video_device_path(Path::new("/dev/null")));
    }

    #[test]
    fn privacy_state_chip_labels_reflect_mic_and_cam_states() {
        let mut st = PrivacyState::default();
        assert_eq!(st.mic_chip_label(), None);
        assert_eq!(st.cam_chip_label(), None);

        st.mic_available = true;
        assert_eq!(st.mic_chip_label(), Some("MIC"));
        st.mic_capturing = true;
        assert_eq!(st.mic_chip_label(), Some("● MIC"));
        st.mic_muted = true;
        assert_eq!(st.mic_chip_label(), Some("MIC×"));

        st.cam_active = true;
        assert_eq!(st.cam_chip_label(), Some("● CAM"));
    }

    #[test]
    fn scan_proc_for_camera_detects_dev_video_symlink() {
        let dir = std::env::temp_dir().join(format!("evoker-privacy-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let fd_dir = dir.join("12345").join("fd");
        fs::create_dir_all(&fd_dir).expect("create fake proc fd dir");
        assert!(!scan_proc_for_camera(&dir));

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/dev/video0", fd_dir.join("7")).expect("symlink");
            assert!(scan_proc_for_camera(&dir));
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
