//! Freedesktop `Exec=` tokenization, field-code expansion, and detached process spawning.

use std::io;
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};

use super::{DesktopEntry, SpawnError};

/// Tokenizes and cleans a freedesktop `Exec=` line, handling quotes/escapes and stripping/expanding
/// standard field codes (`%f`, `%F`, `%u`, `%U`, `%d`, `%D`, `%n`, `%N`, `%i`, `%c`, `%k`, `%v`, `%m`, `%%`).
#[must_use]
pub fn parse_exec_line(exec: &str, app_name: &str, desktop_file: Option<&Path>) -> Vec<String> {
    let raw_tokens = split_exec_tokens(exec);
    let mut argv = Vec::with_capacity(raw_tokens.len());
    let mut i = 0;

    while i < raw_tokens.len() {
        let token = &raw_tokens[i];
        // Flatpak `--file-forwarding` wraps file/URI placeholders in `@@ ... @@` or `@@u ... @@`.
        // Drop the marker pair when every enclosed token expanded to nothing (e.g. `@@u %U @@`).
        if (token == "@@" || token == "@@u")
            && let Some(rel_end) = raw_tokens[i + 1..].iter().position(|t| t == "@@")
        {
            let close_idx = i + 1 + rel_end;
            let inner: Vec<String> = raw_tokens[i + 1..close_idx]
                .iter()
                .filter_map(|t| expand_field_codes(t, app_name, desktop_file))
                .collect();
            if !inner.is_empty() {
                argv.push(token.clone());
                argv.extend(inner);
                argv.push(raw_tokens[close_idx].clone());
            }
            i = close_idx + 1;
            continue;
        }

        if let Some(expanded) = expand_field_codes(token, app_name, desktop_file) {
            argv.push(expanded);
        }
        i += 1;
    }

    argv
}

/// Splits an `Exec=` or `terminal` command string into argv tokens without invoking a shell.
#[must_use]
pub fn split_exec_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_double_quotes = false;
    let mut in_single_quotes = false;
    let mut chars = input.chars();

    while let Some(ch) = chars.next() {
        if in_double_quotes {
            match ch {
                '"' => in_double_quotes = false,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        match escaped {
                            '"' | '`' | '$' | '\\' => current.push(escaped),
                            other => {
                                current.push('\\');
                                current.push(other);
                            }
                        }
                    }
                }
                other => current.push(other),
            }
        } else if in_single_quotes {
            if ch == '\'' {
                in_single_quotes = false;
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '"' => {
                    in_double_quotes = true;
                    in_token = true;
                }
                '\'' => {
                    in_single_quotes = true;
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                c if c.is_ascii_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                other => {
                    in_token = true;
                    current.push(other);
                }
            }
        }
    }

    if in_token {
        tokens.push(current);
    }
    tokens
}

fn expand_field_codes(token: &str, app_name: &str, desktop_file: Option<&Path>) -> Option<String> {
    // Fast path: standalone field code that expands to nothing.
    if matches!(
        token,
        "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%i" | "%v" | "%m"
    ) {
        return None;
    }

    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    let mut saw_stripped_code = false;

    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('c') => out.push_str(app_name),
            Some('k') => {
                if let Some(path) = desktop_file {
                    out.push_str(&path.to_string_lossy());
                } else {
                    saw_stripped_code = true;
                }
            }
            Some('f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'v' | 'm') => {
                saw_stripped_code = true;
            }
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }

    if out.is_empty() && saw_stripped_code {
        None
    } else {
        Some(out)
    }
}

/// Builds the final argv for `entry`, prepending `terminal` (without `sh -c`) when `entry.terminal` is `true`.
#[must_use]
pub fn build_launch_argv(entry: &DesktopEntry, terminal: &str) -> Vec<String> {
    if !entry.terminal {
        return entry.exec_argv.clone();
    }

    let mut argv = split_exec_tokens(terminal);
    if argv.is_empty() {
        return entry.exec_argv.clone();
    }

    let has_exec_flag = argv.iter().any(|arg| arg == "-e" || arg == "--");
    if !has_exec_flag {
        argv.push("-e".to_owned());
    }
    argv.extend(entry.exec_argv.iter().cloned());
    argv
}

/// Spawns `argv` detached in its own POSIX session (`setsid`) with stdio redirected to `/dev/null`
/// so the launched application survives daemon exit.
pub fn spawn_detached(argv: &[String], working_dir: Option<&Path>) -> Result<(), SpawnError> {
    let Some((program, args)) = argv.split_first() else {
        return Err(SpawnError::EmptyArgv);
    };
    if program.is_empty() {
        return Err(SpawnError::EmptyArgv);
    }

    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Some(dir) = working_dir.filter(|p| p.is_dir()) {
        cmd.current_dir(dir);
    }

    // SAFETY: `libc::fork()`, `libc::_exit()`, and `libc::setsid()` are all async-signal-safe
    // per POSIX.1-2008 and allocate no memory. Double-forking reparents the grandchild to PID 1 /
    // the session subreaper so detached processes never linger as `<defunct>` zombies after exit,
    // while keeping Rust's internal `CLOEXEC` exec-error pipe open until `exec` succeeds or fails.
    unsafe {
        cmd.pre_exec(|| {
            match libc::fork() {
                -1 => return Err(io::Error::last_os_error()),
                0 => {}
                _ => libc::_exit(0),
            }
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let mut intermediate = cmd.spawn().map_err(|source| SpawnError::Io {
        program: program.clone(),
        source,
    })?;
    // Immediately reap the short-lived intermediate child that exited right after the second fork.
    let _ = intermediate.wait();
    Ok(())
}
