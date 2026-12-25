//! Freedesktop `.desktop` entry scanner/parser and decoupled (`setsid`) process launcher.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Parsed freedesktop `Type=Application` entry ready for filtering and execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub desktop_id: String,
    pub name: String,
    pub generic_name: Option<String>,
    pub keywords: Vec<String>,
    pub exec_argv: Vec<String>,
    pub terminal: bool,
    pub path: Option<PathBuf>,
}

/// Errors returned when launching a desktop entry fails.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("empty command argv")]
    EmptyArgv,
    #[error("failed to spawn `{program}`: {source}")]
    Io {
        program: String,
        #[source]
        source: io::Error,
    },
}

/// Returns XDG application directories in priority order (user overrides system),
/// deduplicated while preserving precedence:
/// 1. `$XDG_DATA_HOME/applications` (fallback `$HOME/.local/share/applications`)
/// 2. Each absolute directory in `$XDG_DATA_DIRS` (e.g. Flatpak exports) + `/applications`
/// 3. Fallback `/usr/local/share/applications` and `/usr/share/applications`
#[must_use]
pub fn application_dirs_with_xdg(
    xdg_data_home: Option<&Path>,
    home_dir: Option<&Path>,
    xdg_data_dirs: Option<&OsStr>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        if seen.insert(path.clone()) {
            dirs.push(path);
        }
    };

    if let Some(data_home) = xdg_data_home.filter(|p| !p.as_os_str().is_empty()) {
        push_unique(data_home.join("applications"));
    } else if let Some(home) = home_dir.filter(|p| !p.as_os_str().is_empty()) {
        push_unique(home.join(".local/share/applications"));
    }

    if let Some(raw_dirs) = xdg_data_dirs.filter(|s| !s.is_empty()) {
        for base in std::env::split_paths(raw_dirs) {
            if !base.as_os_str().is_empty() && base.is_absolute() {
                push_unique(base.join("applications"));
            }
        }
    }

    push_unique(PathBuf::from("/usr/local/share/applications"));
    push_unique(PathBuf::from("/usr/share/applications"));
    dirs
}

/// Scans standard XDG `.desktop` directories using current environment variables.
#[must_use]
pub fn scan_desktop_entries(home_dir: Option<&Path>) -> Vec<DesktopEntry> {
    let xdg_data_home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let xdg_data_dirs = std::env::var_os("XDG_DATA_DIRS");
    let dirs =
        application_dirs_with_xdg(xdg_data_home.as_deref(), home_dir, xdg_data_dirs.as_deref());
    scan_desktop_entries_in(&dirs)
}

/// Scans `.desktop` entries across `dirs` in priority order (earlier directories win on desktop ID
/// collisions), skipping hidden/non-display/malformed files and sorting deterministically.
#[must_use]
pub fn scan_desktop_entries_in(dirs: &[PathBuf]) -> Vec<DesktopEntry> {
    let mut seen_ids = HashSet::new();
    let mut entries = Vec::new();

    for root in dirs {
        if !root.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        collect_desktop_files(root, root, 0, &mut files);
        files.sort_by(|a, b| a.0.cmp(&b.0));

        for (desktop_id, file_path) in files {
            // Higher-priority directory owns this desktop ID even if it marks Hidden/NoDisplay.
            if !seen_ids.insert(desktop_id.clone()) {
                continue;
            }
            let Ok(content) = fs::read_to_string(&file_path) else {
                continue;
            };
            if let Some(entry) = parse_desktop_entry(&desktop_id, &file_path, &content) {
                entries.push(entry);
            }
        }
    }

    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.desktop_id.cmp(&b.desktop_id))
    });
    entries
}

const MAX_DESKTOP_SCAN_DEPTH: usize = 8;

fn collect_desktop_files(
    root: &Path,
    current: &Path,
    depth: usize,
    out: &mut Vec<(String, PathBuf)>,
) {
    if depth > MAX_DESKTOP_SCAN_DEPTH {
        return;
    }
    let Ok(read_dir) = fs::read_dir(current) else {
        return;
    };
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            collect_desktop_files(root, &path, depth + 1, out);
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let is_desktop = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"));
        if !is_desktop {
            continue;
        }
        if let Ok(rel) = path.strip_prefix(root) {
            let desktop_id = desktop_id_from_relative(rel);
            if !desktop_id.is_empty() {
                out.push((desktop_id, path));
            }
        }
    }
}

fn desktop_id_from_relative(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("-")
}

/// Parses a single `.desktop` file's `[Desktop Entry]` section.
/// Returns `None` for non-`Application` entries, `NoDisplay=true`, `Hidden=true`,
/// missing `Name`/`Exec`, or malformed content.
#[must_use]
pub fn parse_desktop_entry(
    desktop_id: &str,
    file_path: &Path,
    content: &str,
) -> Option<DesktopEntry> {
    let mut in_desktop_entry = false;
    let mut entry_type: Option<&str> = None;
    let mut name: Option<String> = None;
    let mut generic_name: Option<String> = None;
    let mut keywords: Vec<String> = Vec::new();
    let mut exec_raw: Option<&str> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut terminal = false;
    let mut working_dir: Option<PathBuf> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if line == "[Desktop Entry]" {
                in_desktop_entry = true;
            } else if in_desktop_entry {
                // Only inspect the primary `[Desktop Entry]` group.
                break;
            }
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let val = raw_val.trim();

        match key {
            "Type" => entry_type = Some(val),
            "Name" if name.is_none() => {
                if !val.is_empty() {
                    name = Some(unescape_desktop_string(val));
                }
            }
            "GenericName" if generic_name.is_none() => {
                if !val.is_empty() {
                    generic_name = Some(unescape_desktop_string(val));
                }
            }
            "Keywords" if keywords.is_empty() => {
                keywords = val
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(unescape_desktop_string)
                    .collect();
            }
            "Exec" if exec_raw.is_none() => exec_raw = Some(val),
            "NoDisplay" => no_display = parse_desktop_bool(val),
            "Hidden" => hidden = parse_desktop_bool(val),
            "Terminal" => terminal = parse_desktop_bool(val),
            "Path" if working_dir.is_none() && !val.is_empty() => {
                working_dir = Some(PathBuf::from(unescape_desktop_string(val)));
            }
            _ => {}
        }
    }

    if entry_type != Some("Application") || no_display || hidden {
        return None;
    }

    let name = name?;
    let exec_raw = exec_raw?;
    let exec_argv = parse_exec_line(exec_raw, &name, Some(file_path));
    if exec_argv.is_empty() {
        return None;
    }

    Some(DesktopEntry {
        desktop_id: desktop_id.to_owned(),
        name,
        generic_name,
        keywords,
        exec_argv,
        terminal,
        path: working_dir,
    })
}

fn parse_desktop_bool(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value == "1"
}

fn unescape_desktop_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        DesktopEntry, SpawnError, build_launch_argv, parse_desktop_entry, parse_exec_line,
        scan_desktop_entries_in, spawn_detached,
    };

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Result<Self, std::io::Error> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "evoker-desktop-test-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path)?;
            Ok(Self { path })
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn parse_exec_cleans_field_codes_quotes_and_escaped_percent() {
        let argv = parse_exec_line(
            r#""/usr/bin/my app" --name=%c --pct=100%% %f %F %u %U %i %d %D %n %N %v %m --flag="a \"b\"""#,
            "My App",
            Some(Path::new("/usr/share/applications/myapp.desktop")),
        );
        assert_eq!(
            argv,
            vec![
                "/usr/bin/my app",
                "--name=My App",
                "--pct=100%",
                "--flag=a \"b\"",
            ]
        );

        let with_k = parse_exec_line(
            "editor --desktop=%k %U",
            "Editor",
            Some(Path::new("/tmp/editor.desktop")),
        );
        assert_eq!(with_k, vec!["editor", "--desktop=/tmp/editor.desktop"]);
    }

    #[test]
    fn terminal_entry_prepends_configured_terminal_without_shell() {
        let entry = DesktopEntry {
            desktop_id: "htop.desktop".to_owned(),
            name: "Htop".to_owned(),
            generic_name: Some("Process Viewer".to_owned()),
            keywords: vec!["monitor".to_owned()],
            exec_argv: vec!["htop".to_owned(), "--tree".to_owned()],
            terminal: true,
            path: None,
        };

        assert_eq!(
            build_launch_argv(&entry, "alacritty"),
            vec!["alacritty", "-e", "htop", "--tree"]
        );
        assert_eq!(
            build_launch_argv(&entry, "kitty -e"),
            vec!["kitty", "-e", "htop", "--tree"]
        );
        assert_eq!(
            build_launch_argv(&entry, "foot --title=\"Term App\""),
            vec!["foot", "--title=Term App", "-e", "htop", "--tree"]
        );
    }

    #[test]
    fn parser_skips_nodisplay_hidden_non_app_and_malformed_entries() {
        let file = Path::new("/tmp/test.desktop");

        let nodisplay =
            "[Desktop Entry]\nType=Application\nName=Secret\nExec=secret\nNoDisplay=true\n";
        assert!(parse_desktop_entry("secret.desktop", file, nodisplay).is_none());

        let hidden = "[Desktop Entry]\nType=Application\nName=Old\nExec=old\nHidden=true\n";
        assert!(parse_desktop_entry("old.desktop", file, hidden).is_none());

        let link = "[Desktop Entry]\nType=Link\nName=Docs\nURL=https://example.com\n";
        assert!(parse_desktop_entry("docs.desktop", file, link).is_none());

        let malformed = "not even an ini\n====\n[Broken\nName=Oops\n";
        assert!(parse_desktop_entry("broken.desktop", file, malformed).is_none());

        let valid = "[Desktop Entry]\nType=Application\nName=Firefox\nGenericName=Web Browser\nKeywords=web;browser;internet;\nExec=/usr/bin/firefox %u\nTerminal=false\nPath=/tmp\n\n[Desktop Action new-window]\nName=New Window\nExec=/usr/bin/firefox --new-window\n";
        let parsed = parse_desktop_entry("firefox.desktop", file, valid);
        assert_eq!(
            parsed,
            Some(DesktopEntry {
                desktop_id: "firefox.desktop".to_owned(),
                name: "Firefox".to_owned(),
                generic_name: Some("Web Browser".to_owned()),
                keywords: vec![
                    "web".to_owned(),
                    "browser".to_owned(),
                    "internet".to_owned(),
                ],
                exec_argv: vec!["/usr/bin/firefox".to_owned()],
                terminal: false,
                path: Some(PathBuf::from("/tmp")),
            })
        );
    }

    #[test]
    fn scanner_deduplicates_user_over_system_and_ignores_broken_files() -> Result<(), std::io::Error>
    {
        let tmp = TempDirGuard::new("dedup")?;
        let user_dir = tmp.path().join("user");
        let sys_dir = tmp.path().join("system");
        fs::create_dir_all(&user_dir)?;
        fs::create_dir_all(&sys_dir)?;

        // System has firefox, htop, and hidden-by-user app.
        fs::write(
            sys_dir.join("firefox.desktop"),
            "[Desktop Entry]\nType=Application\nName=Firefox System\nExec=firefox-sys %U\n",
        )?;
        fs::write(
            sys_dir.join("htop.desktop"),
            "[Desktop Entry]\nType=Application\nName=Htop\nExec=htop\nTerminal=true\n",
        )?;
        fs::write(
            sys_dir.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Masked\nExec=masked\n",
        )?;
        // Invalid UTF-8 file should be ignored without panic.
        fs::write(sys_dir.join("corrupt.desktop"), [0xFF, 0xFE, 0x00, 0x80])?;

        // User overrides firefox and hides masked.
        fs::write(
            user_dir.join("firefox.desktop"),
            "[Desktop Entry]\nType=Application\nName=Firefox User\nExec=firefox-user %u\n",
        )?;
        fs::write(
            user_dir.join("masked.desktop"),
            "[Desktop Entry]\nType=Application\nName=Masked\nExec=masked\nHidden=true\n",
        )?;

        let entries = scan_desktop_entries_in(&[user_dir, sys_dir]);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "Firefox User");
        assert_eq!(entries[0].exec_argv, vec!["firefox-user"]);
        assert_eq!(entries[1].name, "Htop");
        assert!(entries[1].terminal);

        Ok(())
    }

    #[test]
    fn spawn_detached_reparents_grandchild_and_avoids_zombies() -> Result<(), std::io::Error> {
        let tmp = TempDirGuard::new("detached")?;
        let marker = tmp.path().join("ppid.txt");
        let argv = vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            r#"printf "%s" "$PPID" > "$1""#.to_owned(),
            "sh".to_owned(),
            marker.to_string_lossy().into_owned(),
        ];

        let spawn_res = spawn_detached(&argv, Some(tmp.path()));
        assert!(
            spawn_res.is_ok(),
            "spawn_detached failed: {:?}",
            spawn_res.err()
        );

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut recorded_ppid = None;
        while std::time::Instant::now() < deadline {
            if let Ok(text) = fs::read_to_string(&marker)
                && let Ok(ppid) = text.trim().parse::<u32>()
            {
                recorded_ppid = Some(ppid);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let ppid = recorded_ppid.expect("detached grandchild did not write its PPID");
        assert_ne!(
            ppid,
            std::process::id(),
            "detached process must not remain a direct child of the daemon"
        );
        Ok(())
    }

    #[test]
    fn spawn_detached_propagates_exec_error_for_missing_binary() {
        let argv = vec!["/nonexistent-evoker-binary-for-test".to_owned()];
        let err = spawn_detached(&argv, None);
        assert!(matches!(err, Err(SpawnError::Io { .. })));
    }

    #[test]
    fn application_dirs_includes_xdg_flatpak_deduplicates_and_keeps_fallback() {
        let home = Path::new("/home/tester");
        let raw = std::ffi::OsStr::new(
            "/home/tester/.local/share/flatpak/exports/share:/var/lib/flatpak/exports/share:/usr/share:/var/lib/flatpak/exports/share:relative/skip",
        );
        let dirs = super::application_dirs_with_xdg(None, Some(home), Some(raw));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/home/tester/.local/share/applications"),
                PathBuf::from("/home/tester/.local/share/flatpak/exports/share/applications"),
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
                PathBuf::from("/usr/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
            ]
        );
        let fallback =
            super::application_dirs_with_xdg(None, Some(home), Some(std::ffi::OsStr::new("")));
        assert_eq!(
            fallback,
            vec![
                PathBuf::from("/home/tester/.local/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
                PathBuf::from("/usr/share/applications"),
            ]
        );
    }

    #[test]
    fn parse_exec_drops_empty_flatpak_forwarding_markers_and_keeps_non_empty() {
        let empty_pair = parse_exec_line(
            "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=mcpelauncher-ui-qt --file-forwarding io.mrarm.mcpelauncher @@u %U @@",
            "Minecraft Bedrock Launcher",
            None,
        );
        assert_eq!(
            empty_pair,
            vec![
                "/usr/bin/flatpak",
                "run",
                "--branch=stable",
                "--arch=x86_64",
                "--command=mcpelauncher-ui-qt",
                "--file-forwarding",
                "io.mrarm.mcpelauncher",
            ]
        );

        let non_empty_pair = parse_exec_line(
            "/usr/bin/flatpak run --file-forwarding org.example.App @@ sample.txt @@",
            "Example",
            None,
        );
        assert_eq!(
            non_empty_pair,
            vec![
                "/usr/bin/flatpak",
                "run",
                "--file-forwarding",
                "org.example.App",
                "@@",
                "sample.txt",
                "@@",
            ]
        );
    }
}
