//! Self-contained manager for optional Evoker Extras (`~/.local/share/evoker/extras/<id>/`).
//!
//! Manages optional components that the base installer does not install by default (`rmpc` +
//! optional `on_song_change`, `SDDM` theme via `pkexec`, `Spotify / Spicetify`, `fastfetch`,
//! `lazy.nvim`, and custom desktop app themes). The TUI Greeter is built-in (enabled by default)
//! and intentionally excluded from Extras.

pub mod templates;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use evoker_core::i18n::{SettingsKey, tr_settings};
use evoker_core::palette::Palette;
use serde::{Deserialize, Serialize};

use crate::cli::find_executable;
use crate::modules::themed_apps::{ThemedAppKind, ThemedAppsPaths, set_app_enabled};

/// Optional Evoker extra component identifier (Greeter is built-in and excluded).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtraId {
    Rmpc,
    Sddm,
    Spicetify,
    Fastfetch,
    Neovim,
    DesktopApps,
}

impl ExtraId {
    pub const ALL: [Self; 6] = [
        Self::Rmpc,
        Self::Sddm,
        Self::Spicetify,
        Self::Fastfetch,
        Self::Neovim,
        Self::DesktopApps,
    ];

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Rmpc => "rmpc",
            Self::Sddm => "sddm",
            Self::Spicetify => "spicetify",
            Self::Fastfetch => "fastfetch",
            Self::Neovim => "neovim",
            Self::DesktopApps => "desktop-apps",
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Rmpc => "rmpc (MPD)",
            Self::Sddm => "SDDM Theme",
            Self::Spicetify => "Spotify / Spicetify",
            Self::Fastfetch => "fastfetch",
            Self::Neovim => "lazy.nvim",
            Self::DesktopApps => "Apps TUI Bundle",
        }
    }

    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::Rmpc => tr_settings(SettingsKey::ExtrasDescRmpc),
            Self::Sddm => tr_settings(SettingsKey::ExtrasDescSddm),
            Self::Spicetify => tr_settings(SettingsKey::ExtrasDescSpicetify),
            Self::Fastfetch => tr_settings(SettingsKey::ExtrasDescFastfetch),
            Self::Neovim => tr_settings(SettingsKey::ExtrasDescNeovim),
            Self::DesktopApps => tr_settings(SettingsKey::ExtrasDescDesktopApps),
        }
    }

    #[must_use]
    pub const fn required_binary(self) -> Option<&'static str> {
        match self {
            Self::Rmpc => Some("rmpc"),
            Self::Sddm => Some("sddm"),
            Self::Spicetify => Some("spicetify"),
            Self::Fastfetch => Some("fastfetch"),
            Self::Neovim => Some("nvim"),
            Self::DesktopApps => None,
        }
    }
}

/// Live installation state of one optional extra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtraStatus {
    Installed,
    NotInstalled,
    MissingDep(&'static str),
}

/// Snapshot item displayed in `9: EXTRAS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraSnapshotItem {
    pub id: ExtraId,
    pub status: ExtraStatus,
    pub rmpc_on_song_change: bool,
}

/// User-triggered lifecycle operation for one extra (executed off-thread).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraOp {
    Install(ExtraId),
    Reinstall(ExtraId),
    Remove(ExtraId),
    ToggleRmpcHook(bool),
}

/// Completion result returned from the background worker to the Wayland event loop.
#[derive(Debug, Clone)]
pub struct ExtraOpResult {
    pub snapshot: Vec<ExtraSnapshotItem>,
    pub outcome: Result<String, String>,
}

/// Filesystem roots for [`ExtrasPaths`], injectable for isolated unit tests without touching `$HOME`.
#[derive(Debug, Clone)]
pub struct ExtrasPaths {
    pub home: PathBuf,
    pub config_home: PathBuf,
    pub data_home: PathBuf,
    pub cache_home: PathBuf,
    pub state_home: PathBuf,
    pub bin_dir: PathBuf,
    pub sddm_theme_dir: PathBuf,
    pub sddm_dropin_file: PathBuf,
}

impl ExtrasPaths {
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let themed = ThemedAppsPaths::detect()?;
        Some(Self {
            home: themed.home_dir,
            config_home: themed.config_home,
            data_home: themed.data_home,
            cache_home: themed.cache_home,
            state_home: themed.state_home,
            bin_dir: themed.bin_dir,
            sddm_theme_dir: PathBuf::from("/usr/share/sddm/themes/evoker"),
            sddm_dropin_file: PathBuf::from("/etc/sddm.conf.d/10-evoker.conf"),
        })
    }

    #[cfg(test)]
    #[must_use]
    pub fn from_temp_root(root: &Path) -> Self {
        Self {
            home: root.to_path_buf(),
            config_home: root.join(".config"),
            data_home: root.join(".local/share"),
            cache_home: root.join(".cache"),
            state_home: root.join(".local/state"),
            bin_dir: root.join(".local/bin"),
            sddm_theme_dir: root.join("usr/share/sddm/themes/evoker"),
            sddm_dropin_file: root.join("etc/sddm.conf.d/10-evoker.conf"),
        }
    }

    #[must_use]
    pub fn themed_paths(&self) -> ThemedAppsPaths {
        ThemedAppsPaths {
            home_dir: self.home.clone(),
            config_home: self.config_home.clone(),
            data_home: self.data_home.clone(),
            cache_home: self.cache_home.clone(),
            state_home: self.state_home.clone(),
            bin_dir: self.bin_dir.clone(),
            runtime_dir: std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
        }
    }

    #[must_use]
    pub fn extra_dir(&self, id: ExtraId) -> PathBuf {
        self.data_home.join("evoker/extras").join(id.slug())
    }

    #[must_use]
    pub fn manifest_path(&self, id: ExtraId) -> PathBuf {
        self.extra_dir(id).join("manifest.json")
    }

    #[must_use]
    pub fn backups_dir(&self, id: ExtraId) -> PathBuf {
        self.extra_dir(id).join("backups")
    }

    #[must_use]
    pub fn rmpc_hook_path(&self) -> PathBuf {
        self.extra_dir(ExtraId::Rmpc).join("on-song-change.sh")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupRecord {
    original: PathBuf,
    backup: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ExtraManifest {
    id: String,
    installed_at: u64,
    #[serde(default)]
    managed_files: Vec<PathBuf>,
    #[serde(default)]
    backups: Vec<BackupRecord>,
    #[serde(default)]
    rmpc_on_song_change: bool,
}

fn load_manifest(paths: &ExtrasPaths, id: ExtraId) -> Option<ExtraManifest> {
    let raw = fs::read_to_string(paths.manifest_path(id)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_manifest(paths: &ExtrasPaths, id: ExtraId, manifest: &ExtraManifest) -> Result<(), String> {
    let path = paths.manifest_path(id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("extras dir: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(manifest).map_err(|e| e.to_string())?;
    evoker_core::state::write_atomic_0600(&path, &bytes).map_err(|e| e.to_string())
}

fn is_safe_user_path(paths: &ExtrasPaths, target: &Path) -> bool {
    if target.as_os_str().is_empty() {
        return false;
    }
    target.starts_with(&paths.home)
        || target.starts_with(&paths.config_home)
        || target.starts_with(&paths.data_home)
        || target.starts_with(&paths.state_home)
        || target.starts_with(&paths.cache_home)
        || target.starts_with(&paths.bin_dir)
}

fn backup_target_once(
    paths: &ExtrasPaths,
    id: ExtraId,
    manifest: &mut ExtraManifest,
    target: &Path,
) -> Result<(), String> {
    if !target.is_file()
        || manifest.managed_files.iter().any(|m| m == target)
        || manifest.backups.iter().any(|b| b.original == target)
    {
        return Ok(());
    }
    let bak_dir = paths.backups_dir(id);
    fs::create_dir_all(&bak_dir).map_err(|e| format!("backup dir: {e}"))?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let bak_path = bak_dir.join(format!("{}-{name}", manifest.backups.len()));
    fs::copy(target, &bak_path).map_err(|e| format!("backup copy: {e}"))?;
    manifest.backups.push(BackupRecord {
        original: target.to_path_buf(),
        backup: bak_path,
    });
    Ok(())
}

fn restore_backups(paths: &ExtrasPaths, manifest: &ExtraManifest) {
    for rec in &manifest.backups {
        if !rec.backup.is_file() || !is_safe_user_path(paths, &rec.original) {
            continue;
        }
        if let Some(parent) = rec.original.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(&rec.backup, &rec.original).is_err() {
            let _ = fs::copy(&rec.backup, &rec.original);
            let _ = fs::remove_file(&rec.backup);
        }
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn write_executable(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Probes installation and dependency status for all optional extras.
#[must_use]
pub fn probe_all_extras(paths: &ExtrasPaths) -> Vec<ExtraSnapshotItem> {
    ExtraId::ALL
        .into_iter()
        .map(|id| probe_extra(paths, id))
        .collect()
}

#[must_use]
pub fn probe_extra(paths: &ExtrasPaths, id: ExtraId) -> ExtraSnapshotItem {
    let manifest = load_manifest(paths, id);
    let installed = match id {
        ExtraId::Sddm => manifest.is_some() || paths.sddm_theme_dir.join("Main.qml").is_file(),
        _ => manifest.is_some(),
    };
    let status = if installed {
        ExtraStatus::Installed
    } else if let Some(bin) = id.required_binary()
        && find_executable(bin, None).is_none()
    {
        ExtraStatus::MissingDep(bin)
    } else {
        ExtraStatus::NotInstalled
    };
    let rmpc_on_song_change = if id == ExtraId::Rmpc {
        manifest.as_ref().is_some_and(|m| m.rmpc_on_song_change) || paths.rmpc_hook_path().is_file()
    } else {
        false
    };
    ExtraSnapshotItem {
        id,
        status,
        rmpc_on_song_change,
    }
}

/// Installs or reinstalls `id` cleanly, preserving pre-existing user backups in `manifest.json`.
pub fn install_extra(
    paths: &ExtrasPaths,
    id: ExtraId,
    palette: &Palette,
    _reinstall: bool,
) -> Result<String, String> {
    let mut manifest = load_manifest(paths, id).unwrap_or_default();
    manifest.id = id.slug().to_owned();
    manifest.installed_at = now_unix_secs();

    let themed = paths.themed_paths();
    match id {
        ExtraId::Rmpc => {
            backup_target_once(paths, id, &mut manifest, &themed.rmpc_conf())?;
            backup_target_once(paths, id, &mut manifest, &themed.rmpc_theme())?;
            backup_target_once(paths, id, &mut manifest, &themed.rmpc_bin())?;
            if manifest.rmpc_on_song_change {
                write_executable(
                    &paths.rmpc_hook_path(),
                    templates::RMPC_ON_SONG_CHANGE_SH.as_bytes(),
                )
                .map_err(|e| format!("on_song_change: {e}"))?;
            }
            set_app_enabled(&themed, ThemedAppKind::Rmpc, true, palette)?;
            manifest.managed_files = vec![
                themed.rmpc_conf(),
                themed.rmpc_theme(),
                themed.rmpc_bin(),
                themed.marker_file("rmpc"),
            ];
            if manifest.rmpc_on_song_change {
                manifest.managed_files.push(paths.rmpc_hook_path());
            }
            save_manifest(paths, id, &manifest)?;
            Ok(format!("{} OK", id.display_name()))
        }
        ExtraId::Spicetify => {
            let sp_dir = themed.spicetify_dir();
            let sp_root = paths.config_home.join("spicetify");
            fs::create_dir_all(&sp_root).map_err(|e| format!("spicetify dir: {e}"))?;
            backup_target_once(paths, id, &mut manifest, &sp_dir.join("color.ini"))?;
            backup_target_once(paths, id, &mut manifest, &sp_dir.join("user.css"))?;
            set_app_enabled(&themed, ThemedAppKind::DesktopApps, true, palette)?;
            manifest.managed_files = vec![
                sp_dir.join("color.ini"),
                sp_dir.join("user.css"),
                themed.marker_file("desktop_apps"),
            ];
            save_manifest(paths, id, &manifest)?;
            Ok(format!("{} OK", id.display_name()))
        }
        ExtraId::Fastfetch => {
            backup_target_once(paths, id, &mut manifest, &themed.fastfetch_bin())?;
            backup_target_once(paths, id, &mut manifest, &themed.fastfetch_conf())?;
            set_app_enabled(&themed, ThemedAppKind::Fastfetch, true, palette)?;
            manifest.managed_files = vec![
                themed.fastfetch_bin(),
                themed.fastfetch_conf(),
                themed.marker_file("fastfetch"),
            ];
            save_manifest(paths, id, &manifest)?;
            Ok(format!("{} OK", id.display_name()))
        }
        ExtraId::Neovim => {
            backup_target_once(paths, id, &mut manifest, &themed.nvim_colors())?;
            backup_target_once(paths, id, &mut manifest, &themed.nvim_plugin())?;
            set_app_enabled(&themed, ThemedAppKind::Nvim, true, palette)?;
            manifest.managed_files = vec![
                themed.nvim_colors(),
                themed.nvim_plugin(),
                themed.marker_file("nvim"),
            ];
            save_manifest(paths, id, &manifest)?;
            Ok(format!("{} OK", id.display_name()))
        }
        ExtraId::DesktopApps => {
            for kind in [
                ThemedAppKind::Btop,
                ThemedAppKind::Lazygit,
                ThemedAppKind::Yazi,
                ThemedAppKind::Gtk,
            ] {
                let _ = set_app_enabled(&themed, kind, true, palette);
            }
            manifest.managed_files = vec![
                themed.marker_file("btop"),
                themed.marker_file("lazygit"),
                themed.marker_file("yazi"),
                themed.marker_file("gtk"),
            ];
            save_manifest(paths, id, &manifest)?;
            Ok(format!("{} OK", id.display_name()))
        }
        ExtraId::Sddm => install_sddm_extra(paths, palette, &mut manifest),
    }
}

/// Enables or disables the optional `on_song_change` hook inside the `rmpc` extra.
pub fn set_rmpc_on_song_change(
    paths: &ExtrasPaths,
    palette: &Palette,
    enabled: bool,
) -> Result<String, String> {
    let mut manifest = load_manifest(paths, ExtraId::Rmpc).unwrap_or_else(|| ExtraManifest {
        id: ExtraId::Rmpc.slug().to_owned(),
        installed_at: now_unix_secs(),
        ..ExtraManifest::default()
    });
    let hook = paths.rmpc_hook_path();
    if enabled {
        write_executable(&hook, templates::RMPC_ON_SONG_CHANGE_SH.as_bytes())
            .map_err(|e| format!("on_song_change: {e}"))?;
        if !manifest.managed_files.contains(&hook) {
            manifest.managed_files.push(hook);
        }
    } else {
        if is_safe_user_path(paths, &hook) {
            let _ = fs::remove_file(&hook);
        }
        manifest.managed_files.retain(|p| p != &hook);
    }
    manifest.rmpc_on_song_change = enabled;
    let themed = paths.themed_paths();
    if load_manifest(paths, ExtraId::Rmpc).is_some() {
        backup_target_once(paths, ExtraId::Rmpc, &mut manifest, &themed.rmpc_conf())?;
        crate::modules::themed_apps::rmpc::sync_rmpc_files(&themed, palette)?;
    }
    save_manifest(paths, ExtraId::Rmpc, &manifest)?;
    Ok(if enabled {
        "rmpc on_song_change: ON".to_owned()
    } else {
        "rmpc on_song_change: OFF".to_owned()
    })
}

/// Removes ONLY files managed by Evoker for `id` and restores any backed-up user files.
pub fn remove_extra(paths: &ExtrasPaths, id: ExtraId) -> Result<String, String> {
    if id == ExtraId::Sddm {
        return remove_sddm_extra(paths);
    }
    let manifest = load_manifest(paths, id);
    let themed = paths.themed_paths();
    let palette = Palette::default_fixed();
    match id {
        ExtraId::Rmpc => {
            let _ = set_app_enabled(&themed, ThemedAppKind::Rmpc, false, &palette);
            let hook = paths.rmpc_hook_path();
            if is_safe_user_path(paths, &hook) {
                let _ = fs::remove_file(&hook);
            }
        }
        ExtraId::Spicetify => {
            let _ = set_app_enabled(&themed, ThemedAppKind::DesktopApps, false, &palette);
        }
        ExtraId::Fastfetch => {
            let _ = set_app_enabled(&themed, ThemedAppKind::Fastfetch, false, &palette);
        }
        ExtraId::Neovim => {
            let _ = set_app_enabled(&themed, ThemedAppKind::Nvim, false, &palette);
        }
        ExtraId::DesktopApps => {
            for kind in [
                ThemedAppKind::Btop,
                ThemedAppKind::Lazygit,
                ThemedAppKind::Yazi,
                ThemedAppKind::Gtk,
            ] {
                let _ = set_app_enabled(&themed, kind, false, &palette);
            }
        }
        ExtraId::Sddm => unreachable!(),
    }

    if let Some(ref m) = manifest {
        for file in &m.managed_files {
            if is_safe_user_path(paths, file) && file.is_file() {
                let _ = fs::remove_file(file);
            }
        }
        restore_backups(paths, m);
    }

    let extra_dir = paths.extra_dir(id);
    if is_safe_user_path(paths, &extra_dir) {
        let _ = fs::remove_file(paths.manifest_path(id));
        let _ = fs::remove_dir(paths.backups_dir(id));
        let _ = fs::remove_dir(&extra_dir);
    }
    Ok(format!("{} removed", id.display_name()))
}

fn install_sddm_extra(
    paths: &ExtrasPaths,
    palette: &Palette,
    manifest: &mut ExtraManifest,
) -> Result<String, String> {
    let stage = paths.extra_dir(ExtraId::Sddm).join("stage");
    fs::create_dir_all(&stage).map_err(|e| format!("sddm stage: {e}"))?;
    let meta = stage.join("metadata.desktop");
    let conf = stage.join("theme.conf");
    let qml = stage.join("Main.qml");
    let user_conf = stage.join("theme.conf.user");
    let dropin = stage.join("10-evoker.conf");
    fs::write(&meta, templates::SDDM_METADATA_DESKTOP).map_err(|e| e.to_string())?;
    fs::write(&conf, templates::SDDM_THEME_CONF).map_err(|e| e.to_string())?;
    fs::write(&qml, templates::SDDM_MAIN_QML).map_err(|e| e.to_string())?;
    fs::write(&user_conf, templates::render_sddm_user_conf(palette)).map_err(|e| e.to_string())?;
    fs::write(&dropin, templates::SDDM_DROPIN_CONF).map_err(|e| e.to_string())?;

    // Under isolated unit tests (target inside temp root), write directly without `pkexec`.
    if paths.sddm_theme_dir.starts_with(&paths.home) {
        fs::create_dir_all(&paths.sddm_theme_dir).map_err(|e| e.to_string())?;
        if let Some(parent) = paths.sddm_dropin_file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(&meta, paths.sddm_theme_dir.join("metadata.desktop"))
            .map_err(|e| e.to_string())?;
        fs::copy(&conf, paths.sddm_theme_dir.join("theme.conf")).map_err(|e| e.to_string())?;
        fs::copy(&qml, paths.sddm_theme_dir.join("Main.qml")).map_err(|e| e.to_string())?;
        fs::copy(&user_conf, paths.sddm_theme_dir.join("theme.conf.user"))
            .map_err(|e| e.to_string())?;
        fs::copy(&dropin, &paths.sddm_dropin_file).map_err(|e| e.to_string())?;
        manifest.managed_files = vec![
            paths.sddm_theme_dir.join("metadata.desktop"),
            paths.sddm_theme_dir.join("theme.conf"),
            paths.sddm_theme_dir.join("Main.qml"),
            paths.sddm_theme_dir.join("theme.conf.user"),
            paths.sddm_dropin_file.clone(),
        ];
        save_manifest(paths, ExtraId::Sddm, manifest)?;
        return Ok("SDDM Theme OK".to_owned());
    }

    let user = std::env::var("USER").unwrap_or_else(|_| "root".to_owned());
    let script = format!(
        "set -eu; mkdir -p '{}' '{}'; \
         install -m 644 '{}' '{}/metadata.desktop'; \
         install -m 644 '{}' '{}/theme.conf'; \
         install -m 644 '{}' '{}/Main.qml'; \
         install -m 644 '{}' '{}/theme.conf.user'; \
         chown '{}' '{}/theme.conf.user'; \
         install -m 644 '{}' '{}'",
        paths.sddm_theme_dir.display(),
        paths
            .sddm_dropin_file
            .parent()
            .unwrap_or(Path::new("/etc/sddm.conf.d"))
            .display(),
        meta.display(),
        paths.sddm_theme_dir.display(),
        conf.display(),
        paths.sddm_theme_dir.display(),
        qml.display(),
        paths.sddm_theme_dir.display(),
        user_conf.display(),
        paths.sddm_theme_dir.display(),
        user,
        paths.sddm_theme_dir.display(),
        dropin.display(),
        paths.sddm_dropin_file.display(),
    );
    run_pkexec_sh(&script)?;
    save_manifest(paths, ExtraId::Sddm, manifest)?;
    Ok("SDDM Theme OK".to_owned())
}

fn remove_sddm_extra(paths: &ExtrasPaths) -> Result<String, String> {
    if paths.sddm_theme_dir.starts_with(&paths.home) {
        let _ = fs::remove_file(&paths.sddm_dropin_file);
        for f in [
            "metadata.desktop",
            "theme.conf",
            "Main.qml",
            "theme.conf.user",
        ] {
            let _ = fs::remove_file(paths.sddm_theme_dir.join(f));
        }
        let _ = fs::remove_dir(&paths.sddm_theme_dir);
    } else {
        let script = format!(
            "set -eu; rm -f '{}' '{}/Main.qml' '{}/metadata.desktop' '{}/theme.conf' '{}/theme.conf.user'; rmdir '{}' 2>/dev/null || true",
            paths.sddm_dropin_file.display(),
            paths.sddm_theme_dir.display(),
            paths.sddm_theme_dir.display(),
            paths.sddm_theme_dir.display(),
            paths.sddm_theme_dir.display(),
            paths.sddm_theme_dir.display(),
        );
        run_pkexec_sh(&script)?;
    }
    let extra_dir = paths.extra_dir(ExtraId::Sddm);
    if is_safe_user_path(paths, &extra_dir) {
        let _ = fs::remove_file(paths.manifest_path(ExtraId::Sddm));
        let stage = extra_dir.join("stage");
        if is_safe_user_path(paths, &stage) {
            for f in [
                "metadata.desktop",
                "theme.conf",
                "Main.qml",
                "theme.conf.user",
                "10-evoker.conf",
            ] {
                let _ = fs::remove_file(stage.join(f));
            }
            let _ = fs::remove_dir(&stage);
        }
        let _ = fs::remove_dir(&extra_dir);
    }
    Ok("SDDM Theme removed".to_owned())
}

fn run_pkexec_sh(script: &str) -> Result<(), String> {
    if find_executable("pkexec", None).is_none() {
        return Err("pkexec not found".to_owned());
    }
    let output = Command::new("pkexec")
        .args(["/bin/sh", "-c", script])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("pkexec: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    match output.status.code() {
        Some(126 | 127) => Err("Authentication cancelled".to_owned()),
        Some(code) => {
            let msg = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if msg.is_empty() {
                Err(format!("pkexec failed (exit {code})"))
            } else {
                Err(msg)
            }
        }
        None => Err("pkexec terminated by signal".to_owned()),
    }
}

/// Executes one [`ExtraOp`] synchronously (intended to be called on a background worker thread).
#[must_use]
pub fn execute_extra_op(paths: &ExtrasPaths, palette: &Palette, op: ExtraOp) -> ExtraOpResult {
    let outcome = match op {
        ExtraOp::Install(id) => install_extra(paths, id, palette, false),
        ExtraOp::Reinstall(id) => install_extra(paths, id, palette, true),
        ExtraOp::Remove(id) => remove_extra(paths, id),
        ExtraOp::ToggleRmpcHook(enabled) => set_rmpc_on_song_change(paths, palette, enabled),
    };
    let snapshot = probe_all_extras(paths);
    ExtraOpResult { snapshot, outcome }
}

#[cfg(test)]
mod tests;
