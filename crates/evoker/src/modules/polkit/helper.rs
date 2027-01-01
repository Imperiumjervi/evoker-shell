//! Standard `polkit-agent-helper-1` driver (socket-activated with SUID binary fallback).
//! Never logs or persists passwords.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use evoker_core::i18n::{TextKey, tr};

const HELPER_SOCKET_PATH: &str = "/run/polkit/agent-helper.socket";
const HELPER_IO_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_HELPER_LINE_BYTES: usize = 8192;

const HELPER_CANDIDATES: [&str; 3] = [
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
    "/usr/lib/policykit-1/polkit-agent-helper-1",
];

/// Outcome of invoking `polkit-agent-helper-1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperOutcome {
    Success,
    Failure(String),
}

/// Locates the setuid `polkit-agent-helper-1` binary across standard Linux distro paths.
#[must_use]
pub fn find_polkit_helper() -> Option<PathBuf> {
    HELPER_CANDIDATES
        .iter()
        .map(Path::new)
        .find(|p| p.is_file())
        .map(Path::to_path_buf)
}

/// Authenticates `(user, cookie, password)` via `polkit-agent-helper.socket` (modern polkit)
/// or falls back to spawning the setuid `polkit-agent-helper-1` binary on older distros.
///
/// The helper communicates with `polkitd` directly upon `SUCCESS`; no password is ever logged.
#[must_use]
pub fn authenticate_via_helper(user: &str, cookie: &str, password: &[u8]) -> HelperOutcome {
    let fallback = find_polkit_helper();
    authenticate_with_paths(
        Path::new(HELPER_SOCKET_PATH),
        fallback.as_deref(),
        user,
        cookie,
        password,
    )
}

fn has_protocol_break(value: &str) -> bool {
    has_protocol_break_bytes(value.as_bytes())
}

fn has_protocol_break_bytes(bytes: &[u8]) -> bool {
    bytes.iter().any(|&b| matches!(b, b'\n' | b'\r' | b'\0'))
}

fn authenticate_with_paths(
    socket_path: &Path,
    helper_binary: Option<&Path>,
    user: &str,
    cookie: &str,
    password: &[u8],
) -> HelperOutcome {
    if user.is_empty()
        || cookie.is_empty()
        || has_protocol_break(user)
        || has_protocol_break(cookie)
        || has_protocol_break_bytes(password)
    {
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    }

    if let Ok(stream) = UnixStream::connect(socket_path) {
        return authenticate_via_socket(stream, user, cookie, password);
    }

    let Some(helper_path) = helper_binary else {
        return HelperOutcome::Failure("polkit-agent-helper-1 not found".to_owned());
    };
    authenticate_via_binary(helper_path, user, cookie, password)
}

/// Drives `polkit-agent-helper-1 --socket-activated` over `UnixStream`:
/// sends `<user>\n` then `<cookie>\n`, then exchanges PAM prompts and result.
fn authenticate_via_socket(
    mut stream: UnixStream,
    user: &str,
    cookie: &str,
    password: &[u8],
) -> HelperOutcome {
    let _ = stream.set_read_timeout(Some(HELPER_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HELPER_IO_TIMEOUT));
    let Ok(read_half) = stream.try_clone() else {
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    };
    let _ = read_half.set_read_timeout(Some(HELPER_IO_TIMEOUT));
    if stream.write_all(user.as_bytes()).is_err()
        || stream.write_all(b"\n").is_err()
        || stream.write_all(cookie.as_bytes()).is_err()
        || stream.write_all(b"\n").is_err()
        || stream.flush().is_err()
    {
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    }

    let mut reader = BufReader::new(read_half);
    drive_helper_protocol(&mut reader, &mut stream, password)
}

/// Fallback driver for setuid `polkit-agent-helper-1 <user>`: sends `<cookie>\n` on stdin.
fn authenticate_via_binary(
    helper_path: &Path,
    user: &str,
    cookie: &str,
    password: &[u8],
) -> HelperOutcome {
    let mut child = match Command::new(helper_path)
        .arg(user)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => return HelperOutcome::Failure(format!("helper spawn failed: {err}")),
    };

    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    };

    if stdin.write_all(cookie.as_bytes()).is_err()
        || stdin.write_all(b"\n").is_err()
        || stdin.flush().is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());
    }

    let mut reader = BufReader::new(stdout);
    let outcome = drive_helper_protocol(&mut reader, &mut stdin, password);
    drop(stdin);
    let _ = child.wait();
    outcome
}

fn read_bounded_line<R: BufRead>(reader: &mut R, out: &mut String) -> std::io::Result<usize> {
    out.clear();
    let mut raw = Vec::new();
    let limit = (MAX_HELPER_LINE_BYTES + 1) as u64;
    let n = reader.take(limit).read_until(b'\n', &mut raw)?;
    if raw.len() > MAX_HELPER_LINE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "helper line exceeds limit",
        ));
    }
    out.push_str(&String::from_utf8_lossy(&raw));
    Ok(n)
}

fn drive_helper_protocol<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    password: &[u8],
) -> HelperOutcome {
    let mut line = String::new();
    let mut last_error: Option<String> = None;
    let mut password_sent = false;

    loop {
        match read_bounded_line(reader, &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.starts_with("PAM_PROMPT_ECHO_OFF")
                    || trimmed.starts_with("PAM_PROMPT_ECHO_ON")
                {
                    if !password_sent {
                        let _ = writer.write_all(password);
                        let _ = writer.write_all(b"\n");
                        let _ = writer.flush();
                        password_sent = true;
                    } else {
                        // A second interactive PAM prompt (e.g. retry or unsupported challenge)
                        // cannot be answered again here; fail cleanly instead of deadlocking.
                        let msg = last_error
                            .take()
                            .unwrap_or_else(|| tr(TextKey::PolkitAuthFailed).to_owned());
                        return HelperOutcome::Failure(msg);
                    }
                } else if let Some(msg) = trimmed.strip_prefix("PAM_ERROR_MSG ") {
                    if !msg.trim().is_empty() {
                        last_error = Some(msg.trim().to_owned());
                    }
                } else if trimmed == "SUCCESS" {
                    return HelperOutcome::Success;
                } else if trimmed == "FAILURE" {
                    let msg = last_error
                        .take()
                        .unwrap_or_else(|| tr(TextKey::PolkitAuthFailed).to_owned());
                    return HelperOutcome::Failure(msg);
                }
            }
        }
    }

    let msg = last_error.unwrap_or_else(|| tr(TextKey::PolkitAuthFailed).to_owned());
    HelperOutcome::Failure(msg)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use super::*;

    struct TempPath(PathBuf);

    impl TempPath {
        fn unique(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("evoker-polkit-{label}-{}-{id}", std::process::id()));
            let _ = fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn socket_protocol_sends_user_cookie_password_and_succeeds() {
        let sock = TempPath::unique("sock-ok");
        let listener = UnixListener::bind(&sock.0).expect("bind mock polkit socket");

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().expect("accept client");
            let mut reader = BufReader::new(conn.try_clone().expect("clone stream"));
            let mut line = String::new();

            reader.read_line(&mut line).expect("read user");
            assert_eq!(line.trim_end_matches('\n'), "alice");

            line.clear();
            reader.read_line(&mut line).expect("read cookie");
            assert_eq!(line.trim_end_matches('\n'), "cookie-123");

            conn.write_all(b"PAM_PROMPT_ECHO_OFF Password: \n")
                .expect("write prompt");
            conn.flush().expect("flush prompt");

            line.clear();
            reader.read_line(&mut line).expect("read password");
            assert_eq!(line.trim_end_matches('\n'), "s3cr3t");

            conn.write_all(b"SUCCESS\n").expect("write success");
            conn.flush().expect("flush success");
        });

        let outcome = authenticate_with_paths(&sock.0, None, "alice", "cookie-123", b"s3cr3t");
        server.join().expect("server thread");
        assert_eq!(outcome, HelperOutcome::Success);
    }

    #[test]
    fn socket_protocol_returns_pam_error_on_failure() {
        let sock = TempPath::unique("sock-fail");
        let listener = UnixListener::bind(&sock.0).expect("bind mock polkit socket");

        let server = thread::spawn(move || {
            let (mut conn, _) = listener.accept().expect("accept client");
            let mut reader = BufReader::new(conn.try_clone().expect("clone stream"));
            let mut line = String::new();
            let _ = reader.read_line(&mut line);
            line.clear();
            let _ = reader.read_line(&mut line);
            let _ = conn.write_all(b"PAM_PROMPT_ECHO_OFF Password: \n");
            let _ = conn.flush();
            line.clear();
            let _ = reader.read_line(&mut line);
            let _ = conn.write_all(b"PAM_ERROR_MSG Authentication failure\nFAILURE\n");
            let _ = conn.flush();
        });

        let outcome = authenticate_with_paths(&sock.0, None, "alice", "cookie-999", b"wrong");
        server.join().expect("server thread");
        assert_eq!(
            outcome,
            HelperOutcome::Failure("Authentication failure".to_owned())
        );
    }

    #[test]
    fn binary_fallback_passes_user_arg_and_cookie_stdin() {
        let missing_sock = TempPath::unique("missing-sock");
        let script = TempPath::unique("mock-helper");
        let body = "\
#!/bin/sh
IFS= read -r cookie
if [ \"$1\" != \"bob\" ] || [ \"$cookie\" != \"ck-42\" ]; then
    printf 'PAM_ERROR_MSG bad args\\nFAILURE\\n'
    exit 1
fi
printf 'PAM_PROMPT_ECHO_OFF Password: \\n'
IFS= read -r pw
if [ \"$pw\" = \"hunter2\" ]; then
    printf 'SUCCESS\\n'
else
    printf 'PAM_ERROR_MSG wrong password\\nFAILURE\\n'
fi
";
        fs::write(&script.0, body).expect("write mock helper script");
        fs::set_permissions(&script.0, fs::Permissions::from_mode(0o700))
            .expect("chmod mock helper");

        let ok =
            authenticate_with_paths(&missing_sock.0, Some(&script.0), "bob", "ck-42", b"hunter2");
        assert_eq!(ok, HelperOutcome::Success);

        let err =
            authenticate_with_paths(&missing_sock.0, Some(&script.0), "bob", "ck-42", b"nope");
        assert_eq!(err, HelperOutcome::Failure("wrong password".to_owned()));
    }

    #[test]
    fn rejects_newlines_in_user_or_cookie() {
        let missing_sock = TempPath::unique("unused-sock");
        assert!(matches!(
            authenticate_with_paths(&missing_sock.0, None, "alice\nroot", "ck", b"pw"),
            HelperOutcome::Failure(_)
        ));
        assert!(matches!(
            authenticate_with_paths(&missing_sock.0, None, "alice", "ck\nEXTRA", b"pw"),
            HelperOutcome::Failure(_)
        ));
        assert!(matches!(
            authenticate_with_paths(&missing_sock.0, None, "alice", "ck", b"pw\ninject"),
            HelperOutcome::Failure(_)
        ));
        assert!(matches!(
            authenticate_with_paths(&missing_sock.0, None, "alice", "ck", b"pw\0nul"),
            HelperOutcome::Failure(_)
        ));
    }

    #[test]
    fn oversized_helper_line_fails_cleanly_without_oom() {
        let huge = vec![b'A'; MAX_HELPER_LINE_BYTES + 128];
        let mut reader = BufReader::new(&huge[..]);
        let mut sink = Vec::new();
        let outcome = drive_helper_protocol(&mut reader, &mut sink, b"secret");
        assert!(matches!(outcome, HelperOutcome::Failure(_)));
        assert!(sink.is_empty());
    }

    #[test]
    fn second_pam_prompt_fails_cleanly_instead_of_deadlocking() {
        let script = b"PAM_PROMPT_ECHO_OFF Password: \nPAM_PROMPT_ECHO_OFF Retry: \n";
        let mut reader = BufReader::new(&script[..]);
        let mut sink = Vec::new();
        let outcome = drive_helper_protocol(&mut reader, &mut sink, b"secret");
        assert!(matches!(outcome, HelperOutcome::Failure(_)));
        assert_eq!(sink, b"secret\n");
    }
}
