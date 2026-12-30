//! Safe off-thread runner for user-defined `[[bars.custom_modules]]` script modules.
//!
//! - When no custom modules are enabled (the default), spawns **zero** threads and **zero** timers.
//! - Each `exec` command runs via `/bin/sh -c` with a strict `<= 3 s` timeout and bounded stdout
//!   read; only the first clean line truncated to `max_chars` is emitted to the Wayland loop.
//! - Click actions (`on_click` / `on_right_click`) run off-thread and immediately refresh that
//!   module's output.

use std::collections::HashMap;
use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use calloop::channel::{self, Channel, Sender};
use evoker_core::config::{CustomBarModuleConfig, CustomModuleBar, CustomModuleSlot};

/// Strict maximum execution time per custom module command.
pub const CUSTOM_CMD_TIMEOUT: Duration = Duration::from_secs(3);

/// Hard byte cap read from a command's stdout so noisy scripts never allocate unbounded memory.
const MAX_STDOUT_READ_BYTES: u64 = 4096;

/// Poll interval while waiting for a child process with timeout.
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(15);

/// Event delivered to the Wayland loop when a custom module's rendered text changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomModuleEvent {
    pub id: String,
    pub text: String,
}

/// View item passed to `bar_top` / `bar_bottom` for rendering and hit-testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomBarChip<'a> {
    pub index: usize,
    pub text: &'a str,
    pub clickable: bool,
}

/// In-memory cache of latest outputs for active custom bar modules.
#[derive(Debug, Default, Clone)]
pub struct CustomModulesState {
    outputs: HashMap<String, String>,
}

impl CustomModulesState {
    /// Updates cached output for `id`; returns `true` if the displayed text changed.
    pub fn apply_event(&mut self, ev: CustomModuleEvent) -> bool {
        if self.outputs.get(&ev.id).map(String::as_str) == Some(ev.text.as_str()) {
            return false;
        }
        if ev.text.is_empty() {
            self.outputs.remove(&ev.id).is_some()
        } else {
            self.outputs.insert(ev.id, ev.text);
            true
        }
    }

    /// Drops outputs for IDs no longer present in `configs`.
    pub fn retain_configs(&mut self, configs: &[CustomBarModuleConfig]) {
        self.outputs
            .retain(|id, _| configs.iter().any(|c| c.enabled && c.id == *id));
    }

    /// Clears all cached outputs.
    pub fn clear(&mut self) {
        self.outputs.clear();
    }

    /// Collects non-empty custom module chips targeting `(bar, slot)` in config order.
    #[must_use]
    pub fn chips_for<'a>(
        &'a self,
        configs: &[CustomBarModuleConfig],
        bar: CustomModuleBar,
        slot: CustomModuleSlot,
    ) -> Vec<CustomBarChip<'a>> {
        let mut chips = Vec::new();
        for (index, cfg) in configs.iter().enumerate() {
            if !cfg.enabled || cfg.bar != bar || cfg.slot != slot {
                continue;
            }
            let Some(text) = self.outputs.get(&cfg.id) else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            let clickable = cfg
                .on_click
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || cfg
                    .on_right_click
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            chips.push(CustomBarChip {
                index,
                text: text.as_str(),
                clickable,
            });
        }
        chips
    }
}

enum CustomModuleCmd {
    RefreshAll,
    RefreshOne(String),
    TriggerClick { id: String, right_click: bool },
    Shutdown,
}

/// Lifecycle and command handle for the background custom-module runner thread.
pub struct CustomModulesHandle {
    cmd_tx: Option<mpsc::Sender<CustomModuleCmd>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CustomModulesHandle {
    /// Forces an immediate refresh of one module (`Some(id)`) or all modules (`None`).
    pub fn refresh(&self, id: Option<&str>) {
        let Some(tx) = &self.cmd_tx else {
            return;
        };
        let cmd = match id {
            Some(id) => CustomModuleCmd::RefreshOne(id.to_owned()),
            None => CustomModuleCmd::RefreshAll,
        };
        let _ = tx.send(cmd);
    }

    /// Executes `on_click` / `on_right_click` off-thread and refreshes that module immediately.
    pub fn trigger_click(&self, id: &str, right_click: bool) {
        let Some(tx) = &self.cmd_tx else {
            return;
        };
        let _ = tx.send(CustomModuleCmd::TriggerClick {
            id: id.to_owned(),
            right_click,
        });
    }

    /// Cleanly stops the background worker thread.
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(CustomModuleCmd::Shutdown);
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for CustomModulesHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Spawns the custom-module runner ONLY if at least one enabled module exists.
///
/// Returns `None` when `configs` has no enabled entries (zero threads, zero timers).
#[must_use]
pub fn spawn_custom_modules(
    configs: &[CustomBarModuleConfig],
) -> Option<(Channel<CustomModuleEvent>, CustomModulesHandle)> {
    let active: Vec<CustomBarModuleConfig> =
        configs.iter().filter(|c| c.enabled).cloned().collect();
    if active.is_empty() {
        return None;
    }

    let (ev_tx, ev_rx) = channel::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = Arc::clone(&stop);
    let join = thread::Builder::new()
        .name("evoker-custom-mods".to_owned())
        .spawn(move || runner_loop(active, ev_tx, cmd_rx, stop_worker))
        .ok()?;

    Some((
        ev_rx,
        CustomModulesHandle {
            cmd_tx: Some(cmd_tx),
            stop,
            join: Some(join),
        },
    ))
}

/// Extracts the first non-control line from `raw`, trims outer whitespace, and truncates to `max_chars`.
#[must_use]
pub fn sanitize_and_truncate_first_line(raw: &str, max_chars: u16) -> String {
    let first = raw.lines().next().unwrap_or("");
    let cleaned: String = first
        .chars()
        .filter(|&c| !c.is_control() || c == '\t')
        .map(|c| if c == '\t' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    let limit = usize::from(max_chars.max(1));
    if trimmed.chars().count() <= limit {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Terminates the entire process group of `child` (spawned with `.process_group(0)`) so
/// grandchildren in pipelines cannot linger as orphans or hold stdout pipes open.
fn kill_process_group_and_wait(child: &mut Child) {
    if let Ok(pgid) = i32::try_from(child.id())
        && pgid > 0
    {
        // SAFETY: `child` was spawned with `.process_group(0)`, so its PID is a valid process
        // group ID owned by us; negative `pgid` signals every member of that group only.
        let _ = unsafe { libc::kill(-pgid, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Executes `cmd` via `/bin/sh -c` with a strict timeout, returning the cleaned first stdout line.
///
/// Returns `None` on spawn failure, non-zero exit status, or timeout (killing the timed-out child).
#[cfg(test)]
#[must_use]
pub fn run_shell_command_bounded(cmd: &str, timeout: Duration, max_chars: u16) -> Option<String> {
    let never_stop = AtomicBool::new(false);
    run_shell_command_cancellable(cmd, timeout, max_chars, &never_stop)
}

fn run_shell_command_cancellable(
    cmd: &str,
    timeout: Duration,
    max_chars: u16,
    stop: &AtomicBool,
) -> Option<String> {
    if cmd.trim().is_empty() || cmd.contains('\0') || stop.load(Ordering::Acquire) {
        return None;
    }
    let mut child = Command::new("/bin/sh")
        .args(["-c", cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;

    // Drain stdout concurrently (hard byte cap) so a chatty script can neither fill the pipe and
    // stall nor make us allocate unbounded memory. Dropping the pipe afterwards ends the writer.
    let stdout = child.stdout.take()?;
    let (out_tx, out_rx) = mpsc::channel::<(Vec<u8>, bool)>();
    let reader = thread::Builder::new()
        .name("evoker-custom-out".to_owned())
        .spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.take(MAX_STDOUT_READ_BYTES).read_to_end(&mut buf);
            let capped = buf.len() as u64 >= MAX_STDOUT_READ_BYTES;
            let _ = out_tx.send((buf, capped));
        });
    let Ok(reader_handle) = reader else {
        kill_process_group_and_wait(&mut child);
        return None;
    };

    let deadline = Instant::now() + timeout;
    let mut early: Option<Vec<u8>> = None;
    loop {
        if stop.load(Ordering::Acquire) {
            kill_process_group_and_wait(&mut child);
            let _ = reader_handle.join();
            return None;
        }
        if early.is_none()
            && let Ok((buf, capped)) = out_rx.try_recv()
        {
            if capped {
                // Output flood: stop the entire process group now; keep what fit under the cap.
                kill_process_group_and_wait(&mut child);
                let _ = reader_handle.join();
                return Some(sanitize_and_truncate_first_line(
                    &String::from_utf8_lossy(&buf),
                    max_chars,
                ));
            }
            early = Some(buf);
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    kill_process_group_and_wait(&mut child);
                    let _ = reader_handle.join();
                    return None;
                }
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_process_group_and_wait(&mut child);
                    let _ = reader_handle.join();
                    return None;
                }
                thread::sleep(WAIT_POLL_INTERVAL);
            }
            Err(_) => {
                kill_process_group_and_wait(&mut child);
                let _ = reader_handle.join();
                return None;
            }
        }
    }

    let buf = match early {
        Some(b) => {
            let _ = reader_handle.join();
            b
        }
        None => match out_rx.recv_timeout(Duration::from_millis(250)) {
            Ok((b, _)) => {
                let _ = reader_handle.join();
                b
            }
            Err(_) => {
                // A backgrounded grandchild still holds stdout open; kill the process group.
                kill_process_group_and_wait(&mut child);
                let _ = reader_handle.join();
                return None;
            }
        },
    };
    let raw = String::from_utf8_lossy(&buf);
    Some(sanitize_and_truncate_first_line(&raw, max_chars))
}

fn run_fire_and_forget_with_timeout(cmd: &str, timeout: Duration, stop: &AtomicBool) {
    if cmd.trim().is_empty() || cmd.contains('\0') || stop.load(Ordering::Acquire) {
        return;
    }
    let Ok(mut child) = Command::new("/bin/sh")
        .args(["-c", cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
    else {
        return;
    };
    let deadline = Instant::now() + timeout;
    loop {
        if stop.load(Ordering::Acquire) {
            kill_process_group_and_wait(&mut child);
            break;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Err(_) => {
                kill_process_group_and_wait(&mut child);
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_process_group_and_wait(&mut child);
                    break;
                }
                thread::sleep(WAIT_POLL_INTERVAL);
            }
        }
    }
}

fn runner_loop(
    configs: Vec<CustomBarModuleConfig>,
    ev_tx: Sender<CustomModuleEvent>,
    cmd_rx: mpsc::Receiver<CustomModuleCmd>,
    stop: Arc<AtomicBool>,
) {
    let now = Instant::now();
    let mut next_due: Vec<Instant> = vec![now; configs.len()];
    let mut last_text: Vec<Option<String>> = vec![None; configs.len()];

    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        for (i, cfg) in configs.iter().enumerate() {
            if stop.load(Ordering::Acquire) {
                return;
            }
            if now >= next_due[i] {
                execute_and_emit(cfg, &mut last_text[i], &ev_tx, &stop);
                next_due[i] = Instant::now() + Duration::from_secs(cfg.interval_secs.max(1));
            }
        }

        let sleep_for = next_due
            .iter()
            .copied()
            .min()
            .map_or(Duration::from_secs(60), |t| {
                t.saturating_duration_since(Instant::now())
            });

        match cmd_rx.recv_timeout(sleep_for) {
            Ok(CustomModuleCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(CustomModuleCmd::RefreshAll) => {
                next_due.fill(Instant::now());
            }
            Ok(CustomModuleCmd::RefreshOne(id)) => {
                if let Some(idx) = configs.iter().position(|c| c.id == id) {
                    next_due[idx] = Instant::now();
                }
            }
            Ok(CustomModuleCmd::TriggerClick { id, right_click }) => {
                if let Some(idx) = configs.iter().position(|c| c.id == id) {
                    let cmd = if right_click {
                        configs[idx].on_right_click.as_deref()
                    } else {
                        configs[idx].on_click.as_deref()
                    };
                    if let Some(cmd) = cmd {
                        run_fire_and_forget_with_timeout(cmd, CUSTOM_CMD_TIMEOUT, &stop);
                    }
                    next_due[idx] = Instant::now();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

fn execute_and_emit(
    cfg: &CustomBarModuleConfig,
    last: &mut Option<String>,
    ev_tx: &Sender<CustomModuleEvent>,
    stop: &AtomicBool,
) {
    let Some(text) =
        run_shell_command_cancellable(&cfg.exec, CUSTOM_CMD_TIMEOUT, cfg.max_chars, stop)
    else {
        return;
    };
    if last.as_deref() == Some(text.as_str()) {
        return;
    }
    *last = Some(text.clone());
    let _ = ev_tx.send(CustomModuleEvent {
        id: cfg.id.clone(),
        text,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_disabled_list_spawns_zero_threads() {
        assert!(spawn_custom_modules(&[]).is_none());
        let disabled = vec![CustomBarModuleConfig {
            id: "off".to_owned(),
            enabled: false,
            bar: CustomModuleBar::Top,
            slot: CustomModuleSlot::Right,
            exec: "echo hi".to_owned(),
            interval_secs: 10,
            on_click: None,
            on_right_click: None,
            max_chars: 16,
        }];
        assert!(spawn_custom_modules(&disabled).is_none());
    }

    #[test]
    fn truncates_first_line_to_max_chars_and_strips_controls() {
        assert_eq!(
            sanitize_and_truncate_first_line("  hello\tworld\nsecond line", 32),
            "hello world"
        );
        assert_eq!(sanitize_and_truncate_first_line("abcdefghij", 6), "abcde…");
    }

    #[test]
    fn bounded_runner_handles_ok_failure_and_timeout() {
        let ok = run_shell_command_bounded(
            "printf 'alpha beta gamma\\nignored'",
            Duration::from_secs(2),
            10,
        );
        assert_eq!(ok.as_deref(), Some("alpha bet…"));

        let failed = run_shell_command_bounded("exit 1", Duration::from_secs(2), 16);
        assert!(failed.is_none());

        let timed_out = run_shell_command_bounded("sleep 2", Duration::from_millis(80), 16);
        assert!(timed_out.is_none());
    }

    #[test]
    fn giant_newline_free_output_is_capped_and_terminates_promptly() {
        let start = Instant::now();
        let out = run_shell_command_bounded(
            "head -c 200000000 /dev/zero | tr '\\0' a",
            Duration::from_secs(3),
            32,
        );
        assert!(start.elapsed() < Duration::from_secs(2));
        let text = out.expect("capped output");
        assert_eq!(text.chars().count(), 32);
        assert!(text.starts_with("aaaa"));
    }

    #[test]
    fn timeout_kills_child_without_blocking() {
        let start = Instant::now();
        assert!(run_shell_command_bounded("sleep 30", Duration::from_millis(100), 8).is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn shutdown_aborts_slow_command_promptly_without_blocking() {
        let slow = vec![CustomBarModuleConfig {
            id: "slow".to_owned(),
            enabled: true,
            bar: CustomModuleBar::Top,
            slot: CustomModuleSlot::Right,
            exec: "sleep 30 && echo done".to_owned(),
            interval_secs: 60,
            on_click: None,
            on_right_click: None,
            max_chars: 16,
        }];
        let (_rx, mut handle) = spawn_custom_modules(&slow).expect("spawn worker");
        thread::sleep(Duration::from_millis(40));
        let start = Instant::now();
        handle.shutdown();
        assert!(
            start.elapsed() < Duration::from_millis(500),
            "shutdown must abort running child process group promptly, took {:?}",
            start.elapsed()
        );
    }
}
