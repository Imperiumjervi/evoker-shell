//! Niri Unix socket connection, line framing, backoff, and action dispatch.

use std::env;
use std::io::{self, Write as _};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use calloop::RegistrationToken;
use serde_json::Value;

use super::{BACKOFF_STEPS_MS, MAX_LINE_BYTES, NiriState};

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
