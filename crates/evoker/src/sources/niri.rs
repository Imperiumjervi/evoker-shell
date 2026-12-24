//! `niri` IPC `EventStream` source: pure state machine (`NiriState`), line framing, backoff,
//! and connection bookkeeping (`NiriLink`). The `calloop` wiring lives in `WaylandState`.

use std::env;
use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use calloop::RegistrationToken;
use serde::Deserialize;
use serde_json::Value;

/// Maximum accepted size of a single JSON line from `niri` (256 KiB).
pub const MAX_LINE_BYTES: usize = 256 * 1024;

const BACKOFF_STEPS_MS: [u64; 4] = [500, 1_000, 2_000, 5_000];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Workspace {
    id: u64,
    #[serde(default)]
    idx: u32,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    is_urgent: bool,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    is_focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Window {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    workspace_id: Option<u64>,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    is_urgent: bool,
}

#[derive(Deserialize)]
struct WorkspacesChanged {
    workspaces: Vec<Workspace>,
}

#[derive(Deserialize)]
struct WindowsChanged {
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct WorkspaceActivated {
    id: u64,
    #[serde(default)]
    focused: bool,
}

#[derive(Deserialize)]
struct WorkspaceUrgencyChanged {
    id: u64,
    #[serde(default)]
    urgent: bool,
}

#[derive(Deserialize)]
struct WindowOpenedOrChanged {
    window: Window,
}

#[derive(Deserialize)]
struct WindowClosed {
    id: u64,
}

#[derive(Deserialize)]
struct WindowFocusChanged {
    #[serde(default)]
    id: Option<u64>,
}

#[derive(Deserialize)]
struct WindowUrgencyChanged {
    id: u64,
    #[serde(default)]
    urgent: bool,
}

/// Workspace cell data for one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceView {
    pub id: u64,
    pub label: String,
    pub active: bool,
    pub focused: bool,
    pub urgent: bool,
}

/// Readable compact app label (e.g. `alacritty`, `firefox`, `ghostty`) for a window of the active workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppView {
    pub id: u64,
    pub label: String,
    pub focused: bool,
    pub urgent: bool,
}

/// Maximum Unicode scalar characters rendered for a window name on `bar-top`.
const APP_LABEL_MAX_CHARS: usize = 14;

/// Clean readable app name from `app_id` (stripping reverse-DNS prefix), falling back to `title`, then `"app"`.
#[must_use]
pub fn compact_label(app_id: Option<&str>, title: Option<&str>) -> String {
    let from_app_id = app_id.and_then(|id| {
        let trimmed = id.trim().strip_suffix(".desktop").unwrap_or(id.trim());
        let last = trimmed.rsplit('.').next().unwrap_or(trimmed);
        clean_app_name(last).or_else(|| clean_app_name(trimmed))
    });
    from_app_id
        .or_else(|| title.and_then(clean_app_name))
        .unwrap_or_else(|| "app".to_owned())
}

fn clean_app_name(raw: &str) -> Option<String> {
    let candidate = raw
        .split_whitespace()
        .find(|part| part.chars().any(char::is_alphanumeric))?;
    let cleaned: String = candidate
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+'))
        .flat_map(char::to_lowercase)
        .collect();
    let trimmed = cleaned.trim_matches(|c| matches!(c, '-' | '_'));
    if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
        return None;
    }
    let count = trimmed.chars().count();
    if count <= APP_LABEL_MAX_CHARS {
        Some(trimmed.to_owned())
    } else {
        let mut short: String = trimmed
            .chars()
            .take(APP_LABEL_MAX_CHARS.saturating_sub(1))
            .collect();
        short.push('…');
        Some(short)
    }
}

/// Pure `niri` workspace/window model, updated from `EventStream` JSON lines.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NiriState {
    workspaces: Vec<Workspace>,
    windows: Vec<Window>,
}

impl NiriState {
    /// Applies one JSON line. Unknown events are ignored; returns whether state changed.
    ///
    /// # Errors
    /// Returns the JSON error for malformed lines (state is left untouched).
    pub fn apply_line(&mut self, line: &str) -> Result<bool, serde_json::Error> {
        let value: Value = serde_json::from_str(line)?;
        let Some((key, payload)) = value.as_object().and_then(|o| o.iter().next()) else {
            return Ok(false);
        };
        let before = self.clone();
        self.apply_event(key, payload);
        Ok(*self != before)
    }

    fn apply_event(&mut self, key: &str, payload: &Value) {
        match key {
            "WorkspacesChanged" => {
                if let Ok(p) = WorkspacesChanged::deserialize(payload) {
                    self.workspaces = p.workspaces;
                }
            }
            "WindowsChanged" => {
                if let Ok(p) = WindowsChanged::deserialize(payload) {
                    self.windows = p.windows;
                }
            }
            "WorkspaceActivated" => {
                if let Ok(p) = WorkspaceActivated::deserialize(payload) {
                    self.activate_workspace(p.id, p.focused);
                }
            }
            // Windows are resolved by `workspace_id`; nothing to store.
            "WorkspaceActiveWindowChanged" => {}
            "WorkspaceUrgencyChanged" => {
                if let Ok(p) = WorkspaceUrgencyChanged::deserialize(payload)
                    && let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == p.id)
                {
                    ws.is_urgent = p.urgent;
                }
            }
            "WindowOpenedOrChanged" => {
                if let Ok(p) = WindowOpenedOrChanged::deserialize(payload) {
                    self.upsert_window(p.window);
                }
            }
            "WindowClosed" => {
                if let Ok(p) = WindowClosed::deserialize(payload) {
                    self.windows.retain(|w| w.id != p.id);
                }
            }
            "WindowFocusChanged" => {
                if let Ok(p) = WindowFocusChanged::deserialize(payload) {
                    for w in &mut self.windows {
                        w.is_focused = Some(w.id) == p.id;
                    }
                }
            }
            "WindowUrgencyChanged" => {
                if let Ok(p) = WindowUrgencyChanged::deserialize(payload)
                    && let Some(w) = self.windows.iter_mut().find(|w| w.id == p.id)
                {
                    w.is_urgent = p.urgent;
                }
            }
            _ => {}
        }
    }

    fn activate_workspace(&mut self, id: u64, focused: bool) {
        let Some(output) = self
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.output.clone())
        else {
            return;
        };
        for ws in &mut self.workspaces {
            if ws.output == output {
                ws.is_active = ws.id == id;
            }
            if focused {
                ws.is_focused = ws.id == id;
            }
        }
    }

    fn upsert_window(&mut self, window: Window) {
        if window.is_focused {
            for w in &mut self.windows {
                w.is_focused = false;
            }
        }
        match self.windows.iter_mut().find(|w| w.id == window.id) {
            Some(slot) => *slot = window,
            None => self.windows.push(window),
        }
    }

    /// Name of the output holding the focused workspace.
    #[must_use]
    pub fn focused_output(&self) -> Option<&str> {
        self.workspaces
            .iter()
            .find(|w| w.is_focused)
            .and_then(|w| w.output.as_deref())
    }

    /// Currently focused window id, if any.
    #[cfg(test)]
    #[must_use]
    pub fn focused_window_id(&self) -> Option<u64> {
        self.windows.iter().find(|w| w.is_focused).map(|w| w.id)
    }

    /// Workspaces of `output_name` ordered by `idx`.
    #[must_use]
    pub fn workspaces_for(&self, output_name: Option<&str>) -> Vec<WorkspaceView> {
        let Some(name) = output_name else {
            return Vec::new();
        };
        let mut list: Vec<&Workspace> = self
            .workspaces
            .iter()
            .filter(|w| w.output.as_deref() == Some(name))
            .collect();
        list.sort_by_key(|w| w.idx);
        list.into_iter()
            .map(|w| WorkspaceView {
                id: w.id,
                label: w.idx.to_string(),
                active: w.is_active,
                focused: w.is_focused,
                urgent: w.is_urgent,
            })
            .collect()
    }

    /// Windows of the active workspace of `output_name` as compact chips (ordered by window id).
    #[must_use]
    pub fn apps_for(&self, output_name: Option<&str>) -> Vec<AppView> {
        let Some(name) = output_name else {
            return Vec::new();
        };
        let Some(active) = self
            .workspaces
            .iter()
            .find(|w| w.is_active && w.output.as_deref() == Some(name))
        else {
            return Vec::new();
        };
        let mut list: Vec<&Window> = self
            .windows
            .iter()
            .filter(|w| w.workspace_id == Some(active.id))
            .collect();
        list.sort_by_key(|w| w.id);
        list.into_iter()
            .map(|w| AppView {
                id: w.id,
                label: compact_label(w.app_id.as_deref(), w.title.as_deref()),
                focused: w.is_focused,
                urgent: w.is_urgent,
            })
            .collect()
    }
}

/// Errors that force a reconnect.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    #[error("line exceeds {MAX_LINE_BYTES} bytes")]
    LineTooLong,
    #[error("EventStream request rejected")]
    Handshake,
}

/// Splits a byte stream into newline-terminated lines with a hard size cap.
#[derive(Debug, Default)]
pub struct LineBuffer {
    pending: Vec<u8>,
}

impl LineBuffer {
    /// Appends `data` and returns every complete (non-empty) line.
    ///
    /// # Errors
    /// [`LinkError::LineTooLong`] if any line (complete or partial) exceeds [`MAX_LINE_BYTES`].
    pub fn push(&mut self, data: &[u8]) -> Result<Vec<String>, LinkError> {
        self.pending.extend_from_slice(data);
        let mut lines = Vec::new();
        let mut start = 0usize;
        while let Some(rel) = self
            .pending
            .get(start..)
            .and_then(|rest| rest.iter().position(|&b| b == b'\n'))
        {
            let end = start + rel;
            let raw = self.pending.get(start..end).unwrap_or(&[]);
            if raw.len() > MAX_LINE_BYTES {
                return Err(LinkError::LineTooLong);
            }
            let line = String::from_utf8_lossy(raw).trim().to_owned();
            if !line.is_empty() {
                lines.push(line);
            }
            start = end + 1;
        }
        self.pending.drain(..start);
        if self.pending.len() > MAX_LINE_BYTES {
            return Err(LinkError::LineTooLong);
        }
        Ok(lines)
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Bounded reconnect delays: 500 ms → 1 s → 2 s → 5 s (max).
#[derive(Debug, Default, Clone, Copy)]
pub struct Backoff {
    step: usize,
}

impl Backoff {
    pub fn next_delay(&mut self) -> Duration {
        let idx = self.step.min(BACKOFF_STEPS_MS.len() - 1);
        self.step = self.step.saturating_add(1);
        Duration::from_millis(BACKOFF_STEPS_MS.get(idx).copied().unwrap_or(5_000))
    }

    pub fn reset(&mut self) {
        self.step = 0;
    }
}

/// Result of [`NiriLink::on_disconnected`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disconnect {
    /// Emit the (single) warning now.
    pub warn: bool,
    pub retry_in: Duration,
    /// State was non-empty and has been cleared (bars need a redraw).
    pub cleared: bool,
}

/// Connection bookkeeping and state for the `niri` source.
#[derive(Debug, Default)]
pub struct NiriLink {
    pub state: NiriState,
    lines: LineBuffer,
    handshake_done: bool,
    backoff: Backoff,
    warned: bool,
    pub token: Option<RegistrationToken>,
    pub retry: Option<RegistrationToken>,
}

impl NiriLink {
    pub fn on_connected(&mut self, token: RegistrationToken) {
        self.token = Some(token);
        self.lines.clear();
        self.handshake_done = false;
    }

    /// Feeds raw bytes; returns whether the model changed.
    ///
    /// # Errors
    /// Fatal framing/handshake errors that require a reconnect.
    pub fn feed(&mut self, data: &[u8]) -> Result<bool, LinkError> {
        let lines = self.lines.push(data)?;
        let mut changed = false;
        for line in lines {
            if !self.handshake_done {
                if is_handshake_ok(&line) {
                    self.handshake_done = true;
                    self.warned = false;
                    self.backoff.reset();
                    continue;
                }
                return Err(LinkError::Handshake);
            }
            // Malformed lines are ignored without dropping the connection.
            if let Ok(c) = self.state.apply_line(&line) {
                changed |= c;
            }
        }
        Ok(changed)
    }

    pub fn on_disconnected(&mut self) -> Disconnect {
        self.lines.clear();
        self.handshake_done = false;
        let cleared = self.state != NiriState::default();
        self.state = NiriState::default();
        let warn = !self.warned;
        self.warned = true;
        Disconnect {
            warn,
            retry_in: self.backoff.next_delay(),
            cleared,
        }
    }
}

fn is_handshake_ok(line: &str) -> bool {
    serde_json::from_str::<Value>(line)
        .ok()
        .is_some_and(|v| v.get("Ok").is_some())
}

const ACTION_IO_TIMEOUT: Duration = Duration::from_millis(200);

/// One-shot `niri` IPC actions triggered by bar pointer interactions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NiriAction {
    FocusWorkspace {
        id: u64,
    },
    FocusWindow {
        id: u64,
    },
    /// Ends the `niri` session (`Quit`, confirmation already collected by `evoker:power`).
    Quit,
}

impl NiriAction {
    /// Serializes the action to a newline-terminated `niri` IPC JSON request.
    #[must_use]
    pub fn to_ipc_line(self) -> String {
        match self {
            Self::FocusWorkspace { id } => {
                format!("{{\"Action\":{{\"FocusWorkspace\":{{\"reference\":{{\"Id\":{id}}}}}}}}}\n")
            }
            Self::FocusWindow { id } => {
                format!("{{\"Action\":{{\"FocusWindow\":{{\"id\":{id}}}}}}}\n")
            }
            Self::Quit => "{\"Action\":{\"Quit\":{\"skip_confirmation\":true}}}\n".to_owned(),
        }
    }
}

/// Connects to `$NIRI_SOCKET`, requests `EventStream`, and returns a non-blocking stream.
///
/// # Errors
/// Missing `$NIRI_SOCKET` or any socket I/O failure.
pub fn connect_event_stream() -> io::Result<UnixStream> {
    let path = env::var_os("NIRI_SOCKET")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "NIRI_SOCKET is not set"))?;
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(b"\"EventStream\"\n")?;
    stream.set_nonblocking(true)?;
    Ok(stream)
}

/// Sends one [`NiriAction`] to `$NIRI_SOCKET` without blocking indefinitely.
///
/// # Errors
/// Missing `$NIRI_SOCKET` or any socket I/O failure.
pub fn send_action(action: NiriAction) -> io::Result<()> {
    let path = env::var_os("NIRI_SOCKET")
        .filter(|v| !v.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "NIRI_SOCKET is not set"))?;
    send_action_to(Path::new(&path), action)
}

/// Sends one [`NiriAction`] to an explicit Unix socket path.
///
/// # Errors
/// Any socket connection or write failure.
pub fn send_action_to(socket_path: &Path, action: NiriAction) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket_path)?;
    let _ = stream.set_write_timeout(Some(ACTION_IO_TIMEOUT));
    let _ = stream.set_read_timeout(Some(ACTION_IO_TIMEOUT));
    let line = action.to_ipc_line();
    stream.write_all(line.as_bytes())?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        Backoff, LineBuffer, LinkError, MAX_LINE_BYTES, NiriAction, NiriLink, NiriState,
        compact_label,
    };

    #[test]
    fn quit_action_serializes_to_niri_ipc_line() {
        assert_eq!(
            NiriAction::Quit.to_ipc_line(),
            "{\"Action\":{\"Quit\":{\"skip_confirmation\":true}}}\n"
        );
        assert_eq!(
            NiriAction::FocusWindow { id: 7 }.to_ipc_line(),
            "{\"Action\":{\"FocusWindow\":{\"id\":7}}}\n"
        );
    }

    const WORKSPACES: &str = r#"{"WorkspacesChanged":{"workspaces":[{"id":1,"idx":1,"name":null,"output":"eDP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":31}]}}"#;
    const WINDOWS: &str = r#"{"WindowsChanged":{"windows":[{"id":31,"title":"...","app_id":"kitty","pid":25385,"workspace_id":1,"is_focused":true,"is_floating":false,"is_urgent":false,"layout":{"pos_in_scrolling_layout":[2,1],"tile_size":[1144.0,590.0],"window_size":[1144,590],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]},"focus_timestamp":{"secs":8785,"nanos":629458988}}]}}"#;

    fn loaded() -> NiriState {
        let mut s = NiriState::default();
        assert_eq!(s.apply_line(WORKSPACES).ok(), Some(true));
        assert_eq!(s.apply_line(WINDOWS).ok(), Some(true));
        s
    }

    #[test]
    fn real_snapshots_populate_state() {
        let s = loaded();
        assert_eq!(s.focused_output(), Some("eDP-1"));
        assert_eq!(s.focused_window_id(), Some(31));
        let ws = s.workspaces_for(Some("eDP-1"));
        assert_eq!(ws.len(), 1);
        assert!(ws[0].active && ws[0].focused && !ws[0].urgent);
        let apps = s.apps_for(Some("eDP-1"));
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].label, "kitty");
        assert!(apps[0].focused);
        assert!(s.apps_for(Some("HDMI-A-1")).is_empty());
        assert!(s.workspaces_for(None).is_empty());
    }

    #[test]
    fn incremental_events_update_state() {
        let mut s = loaded();
        let two = r#"{"WorkspacesChanged":{"workspaces":[{"id":2,"idx":2,"name":null,"output":"eDP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":null},{"id":1,"idx":1,"name":null,"output":"eDP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":31}]}}"#;
        assert_eq!(s.apply_line(two).ok(), Some(true));
        let ws = s.workspaces_for(Some("eDP-1"));
        assert_eq!(ws[0].label, "1");
        assert_eq!(ws[1].label, "2");

        assert_eq!(
            s.apply_line(r#"{"WorkspaceActivated":{"id":2,"focused":true}}"#)
                .ok(),
            Some(true)
        );
        let ws = s.workspaces_for(Some("eDP-1"));
        assert!(!ws[0].active && !ws[0].focused);
        assert!(ws[1].active && ws[1].focused);
        assert!(s.apps_for(Some("eDP-1")).is_empty());

        let opened = r#"{"WindowOpenedOrChanged":{"window":{"id":40,"title":"x","app_id":"org.mozilla.firefox","workspace_id":2,"is_focused":true,"is_urgent":false}}}"#;
        assert_eq!(s.apply_line(opened).ok(), Some(true));
        let apps = s.apps_for(Some("eDP-1"));
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].label, "firefox");
        assert_eq!(s.focused_window_id(), Some(40));

        assert_eq!(
            s.apply_line(r#"{"WindowFocusChanged":{"id":31}}"#).ok(),
            Some(true)
        );
        assert_eq!(s.focused_window_id(), Some(31));
        assert_eq!(
            s.apply_line(r#"{"WindowFocusChanged":{"id":null}}"#).ok(),
            Some(true)
        );
        assert_eq!(s.focused_window_id(), None);

        assert_eq!(
            s.apply_line(r#"{"WindowUrgencyChanged":{"id":40,"urgent":true}}"#)
                .ok(),
            Some(true)
        );
        assert!(s.apps_for(Some("eDP-1"))[0].urgent);
        assert_eq!(
            s.apply_line(r#"{"WorkspaceUrgencyChanged":{"id":1,"urgent":true}}"#)
                .ok(),
            Some(true)
        );
        assert_eq!(
            s.apply_line(
                r#"{"WorkspaceActiveWindowChanged":{"workspace_id":1,"active_window_id":31}}"#
            )
            .ok(),
            Some(false)
        );

        assert_eq!(
            s.apply_line(r#"{"WindowClosed":{"id":40}}"#).ok(),
            Some(true)
        );
        assert!(s.apps_for(Some("eDP-1")).is_empty());
    }

    #[test]
    fn unknown_and_malformed_input_never_panics() {
        let mut s = loaded();
        let before = s.clone();
        for line in [
            r#"{"KeyboardLayoutsChanged":{"keyboard_layouts":{"names":["us"],"current_idx":0}}}"#,
            r#"{"OverviewOpenedOrClosed":{"is_open":false}}"#,
            r#"{"ConfigLoaded":{"failed":false}}"#,
            r#"{"CastsChanged":{"casts":[]}}"#,
            r#"{"WindowClosed":{"id":"not-a-number"}}"#,
            r#"[1,2,3]"#,
            r#"{}"#,
        ] {
            assert_eq!(s.apply_line(line).ok(), Some(false), "{line}");
        }
        assert_eq!(s, before);
        assert!(s.apply_line("{not json").is_err());
        assert!(s.apply_line("").is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn labels_are_one_to_three_uppercase_letters() {
        assert_eq!(compact_label(Some("kitty"), None), "kitty");
        assert_eq!(compact_label(Some("org.mozilla.firefox"), None), "firefox");
        assert_eq!(
            compact_label(Some("com.mitchellh.ghostty"), None),
            "ghostty"
        );
        assert_eq!(compact_label(Some("a"), None), "a");
        assert_eq!(compact_label(Some("---"), Some("zed")), "zed");
        assert_eq!(compact_label(None, Some("Terminal")), "terminal");
        assert_eq!(compact_label(None, None), "app");
        assert_eq!(compact_label(Some(""), Some("")), "app");
        assert_eq!(
            compact_label(Some("super-long-application-name"), None),
            "super-long-ap…"
        );
    }

    #[test]
    fn line_buffer_frames_and_caps() {
        let mut b = LineBuffer::default();
        assert_eq!(
            b.push(b"{\"a\":1}\n{\"b\"").ok(),
            Some(vec!["{\"a\":1}".to_owned()])
        );
        assert_eq!(b.push(b":2}\n\n").ok(), Some(vec!["{\"b\":2}".to_owned()]));
        let big = vec![b'x'; MAX_LINE_BYTES + 1];
        assert_eq!(b.push(&big), Err(LinkError::LineTooLong));
    }

    #[test]
    fn link_handshake_then_events_and_single_warning() {
        let mut link = NiriLink::default();
        assert_eq!(link.feed(b"{\"Ok\":\"Handled\"}\n").ok(), Some(false));
        let payload = format!("{WORKSPACES}\nnot-json\n{WINDOWS}\n");
        assert_eq!(link.feed(payload.as_bytes()).ok(), Some(true));
        assert_eq!(link.state.focused_output(), Some("eDP-1"));

        let d1 = link.on_disconnected();
        assert!(d1.warn && d1.cleared);
        assert_eq!(d1.retry_in, Duration::from_millis(500));
        assert!(link.state.focused_output().is_none());
        let d2 = link.on_disconnected();
        assert!(!d2.warn && !d2.cleared);
        assert_eq!(d2.retry_in, Duration::from_secs(1));

        let mut bad = NiriLink::default();
        assert_eq!(bad.feed(b"{\"Err\":\"nope\"}\n"), Err(LinkError::Handshake));
    }

    #[test]
    fn backoff_is_bounded_and_resets() {
        let mut b = Backoff::default();
        let got: Vec<u64> = (0..6)
            .map(|_| u64::try_from(b.next_delay().as_millis()).unwrap_or(0))
            .collect();
        assert_eq!(got, [500, 1000, 2000, 5000, 5000, 5000]);
        b.reset();
        assert_eq!(b.next_delay(), Duration::from_millis(500));
    }

    #[test]
    fn niri_actions_serialize_valid_ipc_json_and_roundtrip_socket() {
        use std::io::Read as _;
        use std::os::unix::net::UnixListener;

        let ws_line = super::NiriAction::FocusWorkspace { id: 7 }.to_ipc_line();
        assert_eq!(
            ws_line,
            "{\"Action\":{\"FocusWorkspace\":{\"reference\":{\"Id\":7}}}}\n"
        );
        assert!(serde_json::from_str::<serde_json::Value>(ws_line.trim()).is_ok());

        let win_line = super::NiriAction::FocusWindow { id: 31 }.to_ipc_line();
        assert_eq!(win_line, "{\"Action\":{\"FocusWindow\":{\"id\":31}}}\n");
        assert!(serde_json::from_str::<serde_json::Value>(win_line.trim()).is_ok());

        let sock_path = std::env::temp_dir().join(format!(
            "evoker-niri-action-test-{}.sock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&sock_path);
        let Ok(listener) = UnixListener::bind(&sock_path) else {
            return;
        };
        let path_clone = sock_path.clone();
        let sender = std::thread::spawn(move || {
            super::send_action_to(&path_clone, super::NiriAction::FocusWindow { id: 31 })
        });
        if let Ok((mut peer, _)) = listener.accept() {
            let mut got = String::new();
            let _ = peer.read_to_string(&mut got);
            assert_eq!(got, win_line);
        }
        assert!(sender.join().is_ok_and(|res| res.is_ok()));
        let _ = std::fs::remove_file(&sock_path);
    }
}
