//! Optional `evoker-walls` TUI wallpaper browser install/probe/uninstall extra.
//!
//! Installs `~/.local/bin/evoker-walls` and a `.desktop` entry tracked in `manifest.json`.
//! Uninstalling removes only manifest-managed files, never touching user wallpapers or collections.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use evoker_core::state::write_atomic_0600;

use super::{
    ExtraId, ExtraManifest, ExtraStatus, ExtrasPaths, backup_target_once, is_safe_user_path,
    load_manifest, restore_backups, save_manifest,
};
use crate::cli::find_executable;

const WALLS_DESKTOP_ENTRY: &str = "\
[Desktop Entry]
Type=Application
Name=Evoker Walls
Comment=TUI Wallpaper Browser & Pack Downloader for Evoker Shell
Exec=evoker-walls
Terminal=true
Categories=Utility;Graphics;
";

const INITIAL_WALLS_CONFIG: &str = "\
# Evoker Walls configuration (permissions 0600)
# allow_nsfw is opt-in (false by default) and enabled strictly under user responsibility.
default_provider = \"all\"
cache_max_mb = 64
allow_nsfw = false
# Optional API keys (Wallhaven NSFW purity requires wallhaven_api_key):
# wallhaven_api_key = \"\"
# danbooru_user = \"\"
# danbooru_api_key = \"\"
";

#[must_use]
pub(super) fn walls_bin_path(paths: &ExtrasPaths) -> PathBuf {
    paths.bin_dir.join("evoker-walls")
}

#[must_use]
pub(super) fn walls_desktop_path(paths: &ExtrasPaths) -> PathBuf {
    paths.data_home.join("applications/evoker-walls.desktop")
}

/// Probes whether `evoker-walls` is installed at `~/.local/bin/evoker-walls`.
#[must_use]
pub(super) fn probe_walls_extra(paths: &ExtrasPaths) -> ExtraStatus {
    let bin = walls_bin_path(paths);
    if bin.is_file() && (load_manifest(paths, ExtraId::Walls).is_some() || bin_responds(&bin)) {
        return ExtraStatus::Installed;
    }
    ExtraStatus::NotInstalled
}

/// Installs or reinstalls `evoker-walls` into `~/.local/bin/evoker-walls` (runs off-thread).
pub(super) fn install_walls_extra(
    paths: &ExtrasPaths,
    manifest: &mut ExtraManifest,
) -> Result<String, String> {
    let src_bin = locate_or_build_binary(paths)?;
    let dst_bin = walls_bin_path(paths);
    let desktop = walls_desktop_path(paths);

    backup_target_once(paths, ExtraId::Walls, manifest, &dst_bin)?;
    backup_target_once(paths, ExtraId::Walls, manifest, &desktop)?;

    install_executable_atomic(&src_bin, &dst_bin)?;
    if let Some(parent) = desktop.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("applications dir: {e}"))?;
    }
    fs::write(&desktop, WALLS_DESKTOP_ENTRY).map_err(|e| format!("desktop entry: {e}"))?;

    // Seed initial `0600` config only if absent; intentionally excluded from `managed_files`
    // so uninstalling never deletes user API keys, preferences, collections, or wallpapers.
    let cfg_file = paths.config_home.join("evoker/walls/config.toml");
    if !cfg_file.exists() {
        let _ = write_atomic_0600(&cfg_file, INITIAL_WALLS_CONFIG.as_bytes());
    }

    manifest.managed_files = vec![dst_bin.clone(), desktop];
    save_manifest(paths, ExtraId::Walls, manifest)?;

    let ver = query_version(&dst_bin).unwrap_or_else(|| "evoker-walls".to_owned());
    Ok(format!("{ver} -> {}", dst_bin.display()))
}

/// Removes ONLY manifest-managed files for `evoker-walls`, preserving wallpapers & collections.
pub(super) fn remove_walls_extra(paths: &ExtrasPaths) -> Result<String, String> {
    if let Some(manifest) = load_manifest(paths, ExtraId::Walls) {
        for file in &manifest.managed_files {
            if is_safe_user_path(paths, file) && file.is_file() {
                let _ = fs::remove_file(file);
            }
        }
        restore_backups(paths, &manifest);
    } else {
        let bin = walls_bin_path(paths);
        if is_safe_user_path(paths, &bin) && bin.is_file() {
            let _ = fs::remove_file(&bin);
        }
    }

    let extra_dir = paths.extra_dir(ExtraId::Walls);
    if is_safe_user_path(paths, &extra_dir) {
        let _ = fs::remove_file(paths.manifest_path(ExtraId::Walls));
        let _ = fs::remove_dir(paths.backups_dir(ExtraId::Walls));
        let _ = fs::remove_dir(&extra_dir);
    }
    Ok("evoker-walls removed".to_owned())
}

fn locate_or_build_binary(paths: &ExtrasPaths) -> Result<PathBuf, String> {
    // 1. Pre-staged binary inside the extra's data directory (supports offline/isolated installs).
    let staged = paths.extra_dir(ExtraId::Walls).join("evoker-walls");
    if staged.is_file() {
        return Ok(staged);
    }

    // 2. Sibling next to the running `evoker` binary (standard release bundle layout).
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("evoker-walls");
        if sibling.is_file() {
            return Ok(sibling);
        }
    }

    // 3. Workspace release/debug target (or controlled off-thread `cargo build --release`).
    if let Some(ws_root) = workspace_root() {
        let release = ws_root.join("target/release/evoker-walls");
        if release.is_file() {
            return Ok(release);
        }
        if let Some(cargo) = find_executable("cargo", None) {
            let status = Command::new(cargo)
                .args([
                    "build",
                    "--release",
                    "--manifest-path",
                    &ws_root.join("Cargo.toml").to_string_lossy(),
                    "-p",
                    "evoker-walls",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .map_err(|e| format!("cargo build evoker-walls: {e}"))?;
            if status.status.success() && release.is_file() {
                return Ok(release);
            }
            let err = String::from_utf8_lossy(&status.stderr).trim().to_owned();
            return Err(format!("failed to build evoker-walls: {err}"));
        }
    }

    Err(
        "evoker-walls binary not found (build with `cargo build --release -p evoker-walls`)"
            .to_owned(),
    )
}

fn workspace_root() -> Option<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir.parent()?.parent()?.to_path_buf();
    root.join("crates/evoker-walls/Cargo.toml")
        .is_file()
        .then_some(root)
}

fn install_executable_atomic(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("bin dir: {e}"))?;
    }
    let tmp = dst.with_extension(format!("tmp-{}", std::process::id()));
    fs::copy(src, &tmp).map_err(|e| format!("copy evoker-walls: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod evoker-walls: {e}"))?;
    }
    fs::rename(&tmp, dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("install evoker-walls: {e}")
    })
}

fn bin_responds(bin: &Path) -> bool {
    query_version(bin).is_some()
}

fn query_version(bin: &Path) -> Option<String> {
    let out = Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!s.is_empty()).then_some(s)
}
