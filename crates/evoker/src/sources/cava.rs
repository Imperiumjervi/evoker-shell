//! Lazy, zero-idle-CPU `cava` audio visualizer source (`▁▂▃▄▅▆▇█`).
//!
//! Spawns `cava` with raw ASCII output (`0..=7`) strictly when enabled, MPRIS is `Playing`,
//! `now_playing` or `media_popup` is visible, Gaming Mode is inactive, and the surface is
//! not paused by compositor occlusion/lock. Terminates cleanly (`kill` + `wait`) otherwise.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};

use calloop::channel::{self, Channel};
use evoker_core::config::{
    VISUALIZER_BARS_MAX, VISUALIZER_BARS_MIN, VISUALIZER_FPS_MAX, VISUALIZER_FPS_MIN,
};

use crate::cli::find_executable;

/// Compact bar visualizer block count (fits cleanly in `77%` compact bars on `1366x768`).
pub const BAR_VISUALIZER_BARS: usize = 6;

/// Eight vertical Unicode block characters mapping `cava` ASCII levels `0..=7`.
pub const VISUALIZER_BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];

/// Inputs controlling whether the `cava` child process may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VisualizerInputs {
    pub widget_enabled: bool,
    pub bar_enabled: bool,
    pub bar_has_media_visible: bool,
    pub widget_or_popup_visible: bool,
    pub mpris_playing: bool,
    pub gaming_active: bool,
    pub compositor_paused: bool,
}

/// Pure activation gate guaranteeing `0 %` CPU whenever any precondition is unmet.
#[must_use]
pub const fn should_run_visualizer(inputs: VisualizerInputs) -> bool {
    let widget_wants = inputs.widget_enabled && inputs.widget_or_popup_visible;
    let bar_wants = inputs.bar_enabled && inputs.bar_has_media_visible;
    (widget_wants || bar_wants)
        && inputs.mpris_playing
        && !inputs.gaming_active
        && !inputs.compositor_paused
}

/// Groups/downsamples raw `cava` levels (`0..=7`) into `target_bars` compact buckets (peak per bin).
#[must_use]
pub fn downsample_levels(levels: &[u8], target_bars: usize) -> Vec<u8> {
    if levels.is_empty() || target_bars == 0 {
        return Vec::new();
    }
    let count = target_bars.clamp(1, 16);
    let len = levels.len();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let start = (i * len) / count;
        let end = (((i + 1) * len) / count).max(start + 1).min(len);
        let peak = levels[start..end].iter().copied().max().unwrap_or(0).min(7);
        out.push(peak);
    }
    out
}

/// Maps a raw `cava` level (`0..=7`, clamped) to its Unicode block glyph.
#[must_use]
pub const fn level_to_block(level: u8) -> char {
    let idx = if level > 7 { 7 } else { level as usize };
    VISUALIZER_BLOCKS[idx]
}

/// Converts a slice of `0..=7` levels into a Unicode block string (`▁▂▃▄▅▆▇█`).
#[cfg(test)]
#[must_use]
pub fn levels_to_unicode(levels: &[u8]) -> String {
    levels.iter().map(|&lvl| level_to_block(lvl)).collect()
}

/// Parses one semicolon-delimited `cava` raw ASCII frame (`0;2;5;7;...`) clamped to `0..=7`.
#[must_use]
pub fn parse_cava_ascii_frame(line: &str, expected_bars: usize) -> Option<Vec<u8>> {
    if expected_bars == 0 {
        return None;
    }
    let trimmed = line.trim().trim_end_matches(';');
    if trimmed.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(expected_bars);
    for token in trimmed.split(';') {
        if out.len() == expected_bars {
            break;
        }
        let val = token.trim().parse::<u8>().ok()?;
        out.push(val.min(7));
    }
    if out.is_empty() {
        return None;
    }
    while out.len() < expected_bars {
        out.push(0);
    }
    Some(out)
}

/// Returns `true` when the `cava` binary is available in `PATH`.
#[must_use]
pub fn is_cava_installed() -> bool {
    find_executable("cava", None).is_some()
}

/// Builds a minimal `cava` INI config emitting semicolon-separated ASCII `0..=7` frames to stdout.
#[must_use]
pub fn build_cava_config(bars: u8, fps: u8) -> String {
    let bars = bars.clamp(VISUALIZER_BARS_MIN, VISUALIZER_BARS_MAX);
    let fps = fps.clamp(VISUALIZER_FPS_MIN, VISUALIZER_FPS_MAX);
    format!(
        "[general]\nframerate = {fps}\nbars = {bars}\nautosens = 1\n\n\
         [output]\nmethod = raw\nraw_target = /dev/stdout\ndata_format = ascii\nascii_max_range = 7\n"
    )
}

/// Running `cava` child process and stdout reader thread.
pub struct CavaHandle {
    child: Option<Child>,
    reader: Option<JoinHandle<()>>,
    config_path: PathBuf,
    stop: Arc<AtomicBool>,
}

impl CavaHandle {
    /// Spawns `cava` lazily; returns `None` silently if `cava` is missing or fails to launch.
    #[must_use]
    pub fn spawn(bars: u8, fps: u8) -> Option<(Channel<Vec<u8>>, Self)> {
        if !is_cava_installed() {
            return None;
        }
        let bars = bars.clamp(VISUALIZER_BARS_MIN, VISUALIZER_BARS_MAX);
        let fps = fps.clamp(VISUALIZER_FPS_MIN, VISUALIZER_FPS_MAX);
        let config_path = write_temp_cava_config(bars, fps)?;

        let mut child = match Command::new("cava")
            .arg("-p")
            .arg(&config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => {
                let _ = fs::remove_file(&config_path);
                return None;
            }
        };

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&config_path);
            return None;
        };

        let (tx, rx) = channel::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let expected_bars = usize::from(bars);

        let reader = thread::Builder::new()
            .name("evoker-cava".to_owned())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                while !stop_flag.load(Ordering::Relaxed) {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if let Some(levels) = parse_cava_ascii_frame(&line, expected_bars)
                                && tx.send(levels).is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            })
            .ok();

        if reader.is_none() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&config_path);
            return None;
        }

        Some((
            rx,
            Self {
                child: Some(child),
                reader,
                config_path,
                stop,
            },
        ))
    }

    /// Terminates and reaps the `cava` child process (zero zombies) and deletes its temp config.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        let _ = fs::remove_file(&self.config_path);
    }
}

impl Drop for CavaHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn write_temp_cava_config(bars: u8, fps: u8) -> Option<PathBuf> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let content = build_cava_config(bars, fps);
    let pid = std::process::id();
    for _ in 0..8 {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = PathBuf::from(format!("/tmp/evoker-cava-{pid}-{seq}.conf"));
        if let Ok(mut file) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            if file.write_all(content.as_bytes()).is_ok() {
                return Some(path);
            }
            let _ = fs::remove_file(&path);
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use evoker_core::config::Config;

    #[test]
    fn parses_cava_ascii_frames_and_maps_unicode_blocks() {
        let levels = parse_cava_ascii_frame("0;1;2;3;4;5;6;7;\n", 8).expect("valid frame");
        assert_eq!(levels, vec![0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(levels_to_unicode(&levels), "▁▂▃▄▅▆▇█");

        // Out-of-range values clamp to 7; short frames pad with 0; extra values truncate.
        assert_eq!(parse_cava_ascii_frame("9;0;12;", 4), Some(vec![7, 0, 7, 0]));
        assert_eq!(parse_cava_ascii_frame("1;2;3;4;5;", 3), Some(vec![1, 2, 3]));
        assert_eq!(level_to_block(99), '█');
        assert_eq!(parse_cava_ascii_frame("", 8), None);
        assert_eq!(parse_cava_ascii_frame("bad;data;", 8), None);
        assert_eq!(parse_cava_ascii_frame("1;2;3;", 0), None);
    }

    #[test]
    fn downsamples_levels_to_compact_bar_count() {
        let raw = [0, 2, 1, 7, 3, 5, 4, 6, 1, 0, 2, 7, 6, 3, 2, 1];
        let six = downsample_levels(&raw, 6);
        assert_eq!(six.len(), 6);
        assert!(six.iter().all(|&v| v <= 7));
        assert_eq!(levels_to_unicode(&six).chars().count(), 6);

        let eight = downsample_levels(&raw, 8);
        assert_eq!(eight, vec![2, 7, 5, 6, 1, 7, 6, 2]);
        assert!(downsample_levels(&[], 6).is_empty());
        assert!(downsample_levels(&raw, 0).is_empty());
    }

    #[test]
    fn activation_gate_covers_all_four_bar_widget_combinations_and_idle_guards() {
        let base = VisualizerInputs {
            widget_enabled: false,
            bar_enabled: false,
            bar_has_media_visible: true,
            widget_or_popup_visible: true,
            mpris_playing: true,
            gaming_active: false,
            compositor_paused: false,
        };

        // 1. Both OFF -> 0 % CPU even when audio is playing and both surfaces are visible.
        assert!(!should_run_visualizer(base));

        // 2. Bar ON / Widget OFF -> runs even if [ MUSIC ] widget is closed/disabled.
        let bar_only = VisualizerInputs {
            bar_enabled: true,
            widget_enabled: false,
            widget_or_popup_visible: false,
            ..base
        };
        assert!(should_run_visualizer(bar_only));
        assert!(!should_run_visualizer(VisualizerInputs {
            bar_has_media_visible: false,
            ..bar_only
        }));
        assert!(!should_run_visualizer(VisualizerInputs {
            mpris_playing: false,
            ..bar_only
        }));
        assert!(!should_run_visualizer(VisualizerInputs {
            gaming_active: true,
            ..bar_only
        }));
        assert!(!should_run_visualizer(VisualizerInputs {
            compositor_paused: true,
            ..bar_only
        }));

        // 3. Bar OFF / Widget ON -> runs only when widget/popup is visible and playing.
        let widget_only = VisualizerInputs {
            bar_enabled: false,
            widget_enabled: true,
            bar_has_media_visible: false,
            widget_or_popup_visible: true,
            ..base
        };
        assert!(should_run_visualizer(widget_only));
        assert!(!should_run_visualizer(VisualizerInputs {
            widget_or_popup_visible: false,
            ..widget_only
        }));
        assert!(!should_run_visualizer(VisualizerInputs {
            mpris_playing: false,
            ..widget_only
        }));

        // 4. Both ON -> runs if either bar or widget is visible, stops if neither or paused.
        let both_on = VisualizerInputs {
            bar_enabled: true,
            widget_enabled: true,
            ..base
        };
        assert!(should_run_visualizer(both_on));
        assert!(should_run_visualizer(VisualizerInputs {
            widget_or_popup_visible: false,
            ..both_on
        }));
        assert!(should_run_visualizer(VisualizerInputs {
            bar_has_media_visible: false,
            ..both_on
        }));
        assert!(!should_run_visualizer(VisualizerInputs {
            bar_has_media_visible: false,
            widget_or_popup_visible: false,
            ..both_on
        }));
    }

    #[test]
    fn media_visualizer_config_roundtrips_and_migrates_legacy_v04() {
        // Omitted fields default to opt-in (both false).
        let minimal = Config::from_toml_str("[media]\ncover_max_px = 96\n")
            .expect("minimal [media] remains compatible");
        assert!(!minimal.media.visualizer_in_widget);
        assert!(!minimal.media.visualizer_in_bar);
        assert_eq!(minimal.media.visualizer_bars, 16);
        assert_eq!(minimal.media.visualizer_fps, 15);

        // Legacy v0.4.x: master switch OFF with saved `visualizer_in_bar = true` stays both OFF.
        let legacy_off = Config::from_toml_str(
            "[media]\nvisualizer_enabled = false\nvisualizer_in_bar = true\n",
        )
        .expect("legacy off config");
        assert!(!legacy_off.media.visualizer_in_widget);
        assert!(!legacy_off.media.visualizer_in_bar);

        // Legacy v0.4.x: master switch ON without `visualizer_in_bar` enables both.
        let legacy_both =
            Config::from_toml_str("[media]\nvisualizer_enabled = true\n").expect("legacy both");
        assert!(legacy_both.media.visualizer_in_widget);
        assert!(legacy_both.media.visualizer_in_bar);

        // Legacy v0.4.x: master switch ON + `visualizer_in_bar = false` -> widget ON, bar OFF.
        let legacy_widget = Config::from_toml_str(
            "[media]\nvisualizer_enabled = true\nvisualizer_in_bar = false\nvisualizer_bars = 24\nvisualizer_fps = 20\n",
        )
        .expect("legacy widget-only config");
        assert!(legacy_widget.media.visualizer_in_widget);
        assert!(!legacy_widget.media.visualizer_in_bar);

        // New independent bar-only config: bar ON, widget OFF.
        let bar_only = Config::from_toml_str(
            "[media]\nvisualizer_in_widget = false\nvisualizer_in_bar = true\nvisualizer_bars = 24\nvisualizer_fps = 20\n",
        )
        .expect("bar-only config");
        assert!(!bar_only.media.visualizer_in_widget);
        assert!(bar_only.media.visualizer_in_bar);

        let tmp = PathBuf::from(format!(
            "/tmp/evoker-cava-roundtrip-{}.toml",
            std::process::id()
        ));
        bar_only.save_atomic(&tmp).expect("save roundtrip");
        let reparsed = Config::from_file(&tmp).expect("read roundtrip");
        let _ = fs::remove_file(&tmp);
        assert_eq!(reparsed.media, bar_only.media);

        assert!(Config::from_toml_str("[media]\nvisualizer_bars = 4\n").is_err());
        assert!(Config::from_toml_str("[media]\nvisualizer_bars = 64\n").is_err());
        assert!(Config::from_toml_str("[media]\nvisualizer_fps = 5\n").is_err());
        assert!(Config::from_toml_str("[media]\nvisualizer_fps = 60\n").is_err());
    }
}
