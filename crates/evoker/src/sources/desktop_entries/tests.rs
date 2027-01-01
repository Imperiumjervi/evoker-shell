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
        comment: None,
        categories: vec!["System".to_owned()],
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

    let nodisplay = "[Desktop Entry]\nType=Application\nName=Secret\nExec=secret\nNoDisplay=true\n";
    assert!(parse_desktop_entry("secret.desktop", file, nodisplay).is_none());

    let hidden = "[Desktop Entry]\nType=Application\nName=Old\nExec=old\nHidden=true\n";
    assert!(parse_desktop_entry("old.desktop", file, hidden).is_none());

    let link = "[Desktop Entry]\nType=Link\nName=Docs\nURL=https://example.com\n";
    assert!(parse_desktop_entry("docs.desktop", file, link).is_none());

    let malformed = "not even an ini\n====\n[Broken\nName=Oops\n";
    assert!(parse_desktop_entry("broken.desktop", file, malformed).is_none());

    let valid = "[Desktop Entry]\nType=Application\nName=Firefox\nGenericName=Web Browser\nComment=Browse the World Wide Web\nCategories=Network;WebBrowser;\nKeywords=web;browser;internet;\nExec=/usr/bin/firefox %u\nTerminal=false\nPath=/tmp\n\n[Desktop Action new-window]\nName=New Window\nExec=/usr/bin/firefox --new-window\n";
    let parsed = parse_desktop_entry("firefox.desktop", file, valid);
    assert_eq!(
        parsed,
        Some(DesktopEntry {
            desktop_id: "firefox.desktop".to_owned(),
            name: "Firefox".to_owned(),
            generic_name: Some("Web Browser".to_owned()),
            comment: Some("Browse the World Wide Web".to_owned()),
            categories: vec!["Network".to_owned(), "WebBrowser".to_owned()],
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
fn scanner_deduplicates_user_over_system_and_ignores_broken_files() -> Result<(), std::io::Error> {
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

#[test]
fn resolve_pinned_apps_matches_id_stem_and_name_in_order_without_duplicates() {
    let entries = vec![
        DesktopEntry {
            desktop_id: "firefox.desktop".to_owned(),
            name: "Mozilla Firefox".to_owned(),
            generic_name: None,
            comment: None,
            categories: Vec::new(),
            keywords: Vec::new(),
            exec_argv: vec!["firefox".to_owned()],
            terminal: false,
            path: None,
        },
        DesktopEntry {
            desktop_id: "Alacritty.desktop".to_owned(),
            name: "Alacritty".to_owned(),
            generic_name: None,
            comment: None,
            categories: Vec::new(),
            keywords: Vec::new(),
            exec_argv: vec!["alacritty".to_owned()],
            terminal: false,
            path: None,
        },
    ];
    let selectors = vec![
        "alacritty".to_owned(),
        "firefox.desktop".to_owned(),
        "Alacritty.desktop".to_owned(), // duplicate stem should be skipped
        "missing-app".to_owned(),
    ];
    let resolved = super::resolve_pinned_apps(&selectors, &entries);
    assert_eq!(resolved.len(), 2);
    assert_eq!(resolved[0].entry.desktop_id, "Alacritty.desktop");
    assert_eq!(resolved[0].label, "Alacritty");
    assert_eq!(resolved[1].entry.desktop_id, "firefox.desktop");
    assert_eq!(resolved[1].label, "Mozilla");
}
