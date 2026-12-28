//! Standard `polkit-agent-helper-1` process driver (never logs or persists passwords).

use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use evoker_core::i18n::{TextKey, tr};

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

/// Authenticates `(user, cookie, password)` via `polkit-agent-helper-1`.
///
/// The helper communicates with `polkitd` directly upon `SUCCESS`; no password is ever logged.
#[must_use]
pub fn authenticate_via_helper(user: &str, cookie: &str, password: &[u8]) -> HelperOutcome {
    let Some(helper_path) = find_polkit_helper() else {
        return HelperOutcome::Failure("polkit-agent-helper-1 not found".to_owned());
    };
    let mut child = match Command::new(&helper_path)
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
    let mut line = String::new();
    let mut last_error: Option<String> = None;
    let mut password_sent = false;
    let mut outcome = HelperOutcome::Failure(tr(TextKey::PolkitAuthFailed).to_owned());

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.starts_with("PAM_PROMPT_ECHO_OFF")
                    || trimmed.starts_with("PAM_PROMPT_ECHO_ON")
                {
                    if !password_sent {
                        let _ = stdin.write_all(password);
                        let _ = stdin.write_all(b"\n");
                        let _ = stdin.flush();
                        password_sent = true;
                    }
                } else if let Some(msg) = trimmed.strip_prefix("PAM_ERROR_MSG ") {
                    if !msg.trim().is_empty() {
                        last_error = Some(msg.trim().to_owned());
                    }
                } else if trimmed == "SUCCESS" {
                    outcome = HelperOutcome::Success;
                    break;
                } else if trimmed == "FAILURE" {
                    let msg = last_error
                        .take()
                        .unwrap_or_else(|| tr(TextKey::PolkitAuthFailed).to_owned());
                    outcome = HelperOutcome::Failure(msg);
                    break;
                }
            }
        }
    }

    drop(stdin);
    let _ = child.wait();
    outcome
}
