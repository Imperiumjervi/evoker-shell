//! Bounded in-memory clipboard history ring, UTF-8 MIME selection, single-line preview formatting,
//! and non-blocking bounded pipe reading for Wayland data-control offers.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{FromRawFd as _, OwnedFd};
use std::time::Duration;

/// Maximum wall-clock time allowed for a single Wayland clipboard offer pipe read before aborting.
pub const CLIPBOARD_PIPE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Chunk size used when draining a non-blocking Wayland clipboard pipe.
const PIPE_READ_CHUNK_BYTES: usize = 4096;

/// Bounded in-memory ring of UTF-8 clipboard entries (index `0` is the most recent entry).
#[derive(Debug, Clone)]
pub struct ClipboardHistory {
    entries: VecDeque<String>,
    max_entries: usize,
    max_entry_bytes: usize,
}

impl ClipboardHistory {
    /// Creates an empty clipboard ring bounded by `max_entries` and `max_entry_bytes`.
    #[must_use]
    pub fn new(max_entries: usize, max_entry_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            max_entries: max_entries.max(1),
            max_entry_bytes: max_entry_bytes.max(1),
        }
    }

    /// Updates ring limits (e.g. after `evoker ctl reload`), trimming existing entries if needed.
    /// Returns `true` if the stored entries changed.
    pub fn reconfigure(&mut self, max_entries: usize, max_entry_bytes: usize) -> bool {
        self.max_entries = max_entries.max(1);
        self.max_entry_bytes = max_entry_bytes.max(1);

        let before = self.entries.len();
        self.entries
            .retain(|entry| entry.len() <= self.max_entry_bytes);
        while self.entries.len() > self.max_entries {
            let _ = self.entries.pop_back();
        }
        self.entries.len() != before
    }

    /// Validates and inserts a raw byte payload from a Wayland clipboard pipe.
    ///
    /// Rejects empty, whitespace-only, oversized (`> max_entry_bytes`), NUL-containing,
    /// or non-UTF-8 payloads. Deduplicates by moving an existing match to the front.
    /// Returns `true` if the ring order or contents changed.
    pub fn push_bytes(&mut self, raw: &[u8]) -> bool {
        if raw.is_empty() || raw.len() > self.max_entry_bytes || raw.contains(&0) {
            return false;
        }
        let Ok(text) = std::str::from_utf8(raw) else {
            return false;
        };
        self.push_text(text)
    }

    /// Validates and inserts a UTF-8 text entry into the ring.
    ///
    /// Moves duplicate entries to index `0` without creating duplicates. Returns `false` if
    /// rejected or if the exact entry is already at index `0`.
    pub fn push_text(&mut self, text: &str) -> bool {
        if text.is_empty()
            || text.trim().is_empty()
            || text.len() > self.max_entry_bytes
            || text.as_bytes().contains(&0)
        {
            return false;
        }

        if let Some(pos) = self.entries.iter().position(|existing| existing == text) {
            if pos == 0 {
                return false;
            }
            if let Some(existing) = self.entries.remove(pos) {
                self.entries.push_front(existing);
                return true;
            }
        }

        self.entries.push_front(text.to_owned());
        while self.entries.len() > self.max_entries {
            let _ = self.entries.pop_back();
        }
        true
    }

    /// Clears all entries from memory. Returns `true` if the ring was non-empty.
    pub fn clear(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.entries.clear();
        true
    }

    /// Returns a newest-first snapshot of stored clipboard entries.
    #[must_use]
    pub fn snapshot(&self) -> Vec<String> {
        self.entries.iter().cloned().collect()
    }

    /// Returns the most recent clipboard text entry without cloning the full history.
    #[must_use]
    pub fn latest(&self) -> Option<&str> {
        self.entries.front().map(String::as_str)
    }

    #[must_use]
    pub fn max_entry_bytes(&self) -> usize {
        self.max_entry_bytes
    }

    #[cfg(test)]
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Selects the best UTF-8 text MIME type from a Wayland offer's advertised MIME list.
///
/// Returns `None` for binary-only, non-text, or password-manager-sensitive selections
/// (`x-kde-passwordManagerHint`).
#[must_use]
pub fn select_text_mime(offers: &[String]) -> Option<&str> {
    if offers
        .iter()
        .any(|m| m.eq_ignore_ascii_case("x-kde-passwordManagerHint"))
    {
        return None;
    }
    if let Some(mime) = offers
        .iter()
        .find(|m| m.eq_ignore_ascii_case("text/plain;charset=utf-8"))
    {
        return Some(mime.as_str());
    }
    if let Some(mime) = offers.iter().find(|m| m.as_str() == "UTF8_STRING") {
        return Some(mime.as_str());
    }
    if let Some(mime) = offers.iter().find(|m| m.eq_ignore_ascii_case("text/plain")) {
        return Some(mime.as_str());
    }
    if let Some(mime) = offers.iter().find(|m| m.as_str() == "STRING") {
        return Some(mime.as_str());
    }
    None
}

/// Formats a potentially multi-line clipboard entry into a clean single-line UTF-8 preview
/// truncated to at most `max_chars` scalar values (with `"..."` suffix when truncated).
#[must_use]
pub fn format_clipboard_preview(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }

    let mut collapsed = String::new();
    let mut first_line = true;

    for raw_line in text.split('\n') {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        if !first_line {
            collapsed.push_str(" ↵ ");
        }
        first_line = false;

        let mut prev_space = false;
        for ch in line.chars() {
            if ch == '\t' || ch.is_control() || ch.is_whitespace() {
                if !prev_space {
                    collapsed.push(' ');
                    prev_space = true;
                }
            } else {
                collapsed.push(ch);
                prev_space = false;
            }
        }
    }

    let total_chars = collapsed.chars().count();
    if total_chars <= max_chars {
        return collapsed;
    }

    if max_chars <= 3 {
        return collapsed.chars().take(max_chars).collect();
    }

    let mut truncated: String = collapsed.chars().take(max_chars - 3).collect();
    truncated.push_str("...");
    truncated
}

/// Result of one non-blocking read step on a Wayland clipboard offer pipe.
#[derive(Debug)]
pub enum PipeReadStep {
    /// Pipe returned `WouldBlock`; keep waiting for more data.
    Pending,
    /// Pipe reached EOF within the configured byte budget.
    Complete(Vec<u8>),
    /// Payload exceeded `max_bytes`; caller must close the pipe and discard.
    Oversized,
    /// Unrecoverable I/O error reading the pipe.
    Error,
}

/// Incremental non-blocking pipe accumulator that enforces a strict byte cap (`max_bytes`)
/// so large binary/text selections never stall the event loop or spike RAM.
#[derive(Debug)]
pub struct PipeReadBuffer {
    buf: Vec<u8>,
    max_bytes: usize,
}

impl PipeReadBuffer {
    #[must_use]
    pub fn new(max_bytes: usize) -> Self {
        Self {
            buf: Vec::new(),
            max_bytes: max_bytes.max(1),
        }
    }

    /// Drains all currently available bytes from a non-blocking `reader` without blocking.
    pub fn read_available(&mut self, reader: &mut dyn io::Read) -> PipeReadStep {
        let mut chunk = [0u8; PIPE_READ_CHUNK_BYTES];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => return PipeReadStep::Complete(std::mem::take(&mut self.buf)),
                Ok(n) => {
                    let Some(slice) = chunk.get(..n) else {
                        return PipeReadStep::Error;
                    };
                    if self.buf.len().saturating_add(slice.len()) > self.max_bytes {
                        self.buf.clear();
                        return PipeReadStep::Oversized;
                    }
                    self.buf.extend_from_slice(slice);
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    return PipeReadStep::Pending;
                }
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    self.buf.clear();
                    return PipeReadStep::Error;
                }
            }
        }
    }
}

/// Creates a `(read_fd, write_fd)` OS pipe with `O_CLOEXEC` on both ends and `O_NONBLOCK`
/// on `read_fd` so the event loop can drain Wayland clipboard offers without ever blocking.
pub fn create_nonblocking_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [-1_i32; 2];
    // SAFETY: `fds` is a valid 2-element array of `c_int` for `pipe2`.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `pipe2` succeeded and returned two valid, newly-opened file descriptors.
    let read_fd = unsafe { OwnedFd::from_raw_fd(fds[0]) };
    // SAFETY: `pipe2` succeeded and returned two valid, newly-opened file descriptors.
    let write_fd = unsafe { OwnedFd::from_raw_fd(fds[1]) };

    // SAFETY: `fds[0]` is owned by `read_fd` and valid for `fcntl(F_GETFL/F_SETFL)`.
    let flags = unsafe { libc::fcntl(fds[0], libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fds[0]` is valid and we only add `O_NONBLOCK`.
    if unsafe { libc::fcntl(fds[0], libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }

    Ok((read_fd, write_fd))
}

#[cfg(test)]
mod tests {
    use std::io::{self, Read as _, Write as _};

    use super::{
        ClipboardHistory, PipeReadBuffer, PipeReadStep, create_nonblocking_pipe,
        format_clipboard_preview, select_text_mime,
    };

    #[test]
    fn deduplication_moves_existing_entry_to_front_without_duplicates() {
        let mut ring = ClipboardHistory::new(10, 1024);
        assert!(ring.push_text("uno"));
        assert!(ring.push_text("dos"));
        assert!(ring.push_text("tres"));
        assert_eq!(ring.snapshot(), vec!["tres", "dos", "uno"]);

        // Re-inserting an older entry moves it to index 0 with no duplicate.
        assert!(ring.push_text("uno"));
        assert_eq!(ring.snapshot(), vec!["uno", "tres", "dos"]);
        assert_eq!(ring.len(), 3);

        // Re-inserting the current front entry is a no-op.
        assert!(!ring.push_text("uno"));
        assert_eq!(ring.snapshot(), vec!["uno", "tres", "dos"]);
    }

    #[test]
    fn ring_evicts_oldest_entries_beyond_max_entries() {
        let mut ring = ClipboardHistory::new(3, 1024);
        assert!(ring.push_text("a"));
        assert!(ring.push_text("b"));
        assert!(ring.push_text("c"));
        assert!(ring.push_text("d"));
        assert_eq!(ring.snapshot(), vec!["d", "c", "b"]);
        assert_eq!(ring.len(), 3);

        assert!(ring.reconfigure(2, 1024));
        assert_eq!(ring.snapshot(), vec!["d", "c"]);

        assert!(ring.clear());
        assert!(ring.is_empty());
        assert!(!ring.clear());
    }

    #[test]
    fn rejects_empty_whitespace_binary_invalid_utf8_and_oversized_payloads() {
        let mut ring = ClipboardHistory::new(10, 16);

        assert!(!ring.push_bytes(b""));
        assert!(!ring.push_bytes(b"   \n\t  "));
        assert!(!ring.push_bytes(b"hello\0world"));
        assert!(!ring.push_bytes(&[0xFF, 0xFE, 0xFD]));
        assert!(!ring.push_bytes(&[b'a'; 17]));
        assert!(ring.is_empty());

        // Exact boundary (16 bytes) is accepted.
        assert!(ring.push_bytes(&[b'x'; 16]));
        assert_eq!(ring.len(), 1);

        // Reconfiguring to a smaller byte cap evicts entries that exceed it.
        assert!(ring.reconfigure(10, 8));
        assert!(ring.is_empty());
    }

    #[test]
    fn mime_selection_prefers_utf8_and_ignores_binary_offers() {
        let mixed = vec![
            "image/png".to_owned(),
            "text/plain".to_owned(),
            "text/plain;charset=utf-8".to_owned(),
        ];
        assert_eq!(select_text_mime(&mixed), Some("text/plain;charset=utf-8"));

        let utf8_string = vec!["UTF8_STRING".to_owned(), "text/plain".to_owned()];
        assert_eq!(select_text_mime(&utf8_string), Some("UTF8_STRING"));

        let binary_only = vec![
            "image/png".to_owned(),
            "application/octet-stream".to_owned(),
        ];
        assert_eq!(select_text_mime(&binary_only), None);
    }

    #[test]
    fn preview_collapses_multilines_and_truncates_utf8_safely() {
        assert_eq!(
            format_clipboard_preview("  primera línea\r\n\n\tsegunda\tñandú  ", 60),
            "primera línea ↵ segunda ñandú"
        );
        assert_eq!(format_clipboard_preview("ñandú café", 7), "ñand...");
        assert_eq!(format_clipboard_preview("corto", 20), "corto");
    }

    struct ChunkedReader<'a> {
        chunks: Vec<&'a [u8]>,
        idx: usize,
        would_block_once: bool,
    }

    impl io::Read for ChunkedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.would_block_once && self.idx == 1 {
                self.would_block_once = false;
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            let Some(chunk) = self.chunks.get(self.idx) else {
                return Ok(0);
            };
            self.idx += 1;
            let n = chunk.len().min(buf.len());
            if let (Some(dst), Some(src)) = (buf.get_mut(..n), chunk.get(..n)) {
                dst.copy_from_slice(src);
            }
            Ok(n)
        }
    }

    #[test]
    fn nonblocking_pipe_buffer_handles_wouldblock_eof_and_oversized() {
        let mut reader = ChunkedReader {
            chunks: vec![b"hola ", b"mundo"],
            idx: 0,
            would_block_once: true,
        };
        let mut acc = PipeReadBuffer::new(32);
        assert!(matches!(
            acc.read_available(&mut reader),
            PipeReadStep::Pending
        ));
        match acc.read_available(&mut reader) {
            PipeReadStep::Complete(bytes) => assert_eq!(bytes, b"hola mundo"),
            other => panic!("expected Complete, got {other:?}"),
        }

        let mut huge = ChunkedReader {
            chunks: vec![b"1234567890", b"1234567890"],
            idx: 0,
            would_block_once: false,
        };
        let mut capped = PipeReadBuffer::new(12);
        assert!(matches!(
            capped.read_available(&mut huge),
            PipeReadStep::Oversized
        ));
    }

    #[test]
    fn os_nonblocking_pipe_returns_wouldblock_when_empty_and_reads_payload() -> io::Result<()> {
        let (read_fd, write_fd) = create_nonblocking_pipe()?;
        let mut reader = std::fs::File::from(read_fd);
        let mut writer = std::fs::File::from(write_fd);

        let mut buf = [0u8; 16];
        let err = reader
            .read(&mut buf)
            .expect_err("empty pipe must not block");
        assert_eq!(err.kind(), io::ErrorKind::WouldBlock);

        writer.write_all(b"evoker clip")?;
        drop(writer);

        let mut acc = PipeReadBuffer::new(64);
        match acc.read_available(&mut reader) {
            PipeReadStep::Complete(bytes) => assert_eq!(bytes, b"evoker clip"),
            other => panic!("expected Complete, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn select_text_mime_ignores_password_manager_offers() {
        let offers = vec![
            "text/plain;charset=utf-8".to_owned(),
            "x-kde-passwordManagerHint".to_owned(),
        ];
        assert_eq!(select_text_mime(&offers), None);
    }
}
