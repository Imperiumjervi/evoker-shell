//! Pure-Rust opt-in backend for Evoker themed apps (`fastfetch`, `lazy.nvim`, `rmpc`,
//! `lazygit`, `yazi`, `btop`, terminals + `fish`, `GTK 3/4`, `Vesktop / Spicetify`,
//! `Obsidian`, and browsers).
//!
//! Zero extra dependencies, zero background threads/timers, atomic writes, strict multi-shell
//! containment, and automatic session suspend/resume backups in `~/.local/state/evoker/backups/apps/`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _, symlink};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use evoker_core::config::TuiFrameStyle;
use evoker_core::palette::{Palette, Rgb};
use serde_json::Value;

use super::browsers::{set_browsers_enabled, sync_browsers_palette};
use super::desktop::{
    apply_btop_live, apply_desktop_apps_live, apply_gtk_live, apply_terminals_live,
    set_btop_enabled, set_desktop_apps_enabled, set_gtk_enabled, set_terminals_enabled,
    signal_proc, suspend_btop, suspend_desktop_apps, suspend_gtk, suspend_terminals,
    write_isolated_terminal_themes,
};
use super::fastfetch::{render_fastfetch_for_paths, render_fastfetch_for_paths_with_tui};
use super::generators::{render_lazygit_config, render_yazi_theme};
use super::obsidian::{set_obsidian_enabled, sync_obsidian_palette};
use super::paths::read_fastfetch_overrides;
use super::rmpc::{set_rmpc_enabled, sync_rmpc_files, sync_rmpc_files_with_tui};

pub use super::paths::{
    FastfetchLogoMode, THEMED_APPS_TOTAL, ThemedAppKind, ThemedAppsPaths, ThemedAppsSnapshot,
};

const FASTFETCH_WRAPPER_SH: &str =
    include_str!("../../../../../config/apps/fastfetch/evoker-fastfetch.sh");
const FASTFETCH_USER_EXAMPLE: &str =
    include_str!("../../../../../config/apps/fastfetch/user.example.json");
const NVIM_COLORS_LUA: &str = include_str!("../../../../../config/apps/nvim/colors/evoker.lua");
const NVIM_PLUGIN_LUA: &str =
    include_str!("../../../../../config/apps/nvim/lua/plugins/evoker.lua");
const LAZYGIT_WRAPPER_SH: &str =
    include_str!("../../../../../config/apps/lazygit/evoker-lazygit.sh");
const YAZI_WRAPPER_SH: &str = include_str!("../../../../../config/apps/yazi/evoker-yazi.sh");

const YAZI_USER_LINK_NAMES: &[&str] = &["yazi.toml", "keymap.toml", "init.lua", "plugins"];

pub(super) fn write_atomic(path: &Path, bytes: &[u8], executable: bool) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("evoker-app");
    let tmp = path.with_file_name(format!(".{base}.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mode = if executable { 0o755 } else { 0o644 };
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        if executable {
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub(super) fn backup_once(src: &Path, backup_dir: &Path, name: &str) -> io::Result<()> {
    if !src.is_file() {
        return Ok(());
    }
    fs::create_dir_all(backup_dir)?;
    let dst = backup_dir.join(name);
    if !dst.is_file() {
        fs::copy(src, dst)?;
    }
    Ok(())
}

pub(super) fn restore_or_remove(dst: &Path, backup_dir: &Path, name: &str) -> io::Result<bool> {
    let bak = backup_dir.join(name);
    if bak.is_file() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::rename(&bak, dst) {
            Ok(()) => {}
            Err(err) if err.raw_os_error() == Some(libc::EXDEV) => {
                fs::copy(&bak, dst)?;
                fs::remove_file(&bak)?;
            }
            Err(err) => return Err(err),
        }
        return Ok(true);
    }
    if dst.is_file() {
        fs::remove_file(dst)?;
    }
    Ok(false)
}

fn sync_yazi_user_links(paths: &ThemedAppsPaths) {
    let user_yazi = paths.config_home.join("yazi");
    let evoker_yazi = paths.yazi_dir();
    let _ = fs::create_dir_all(&evoker_yazi);
    for name in YAZI_USER_LINK_NAMES {
        let src = user_yazi.join(name);
        let dst = evoker_yazi.join(name);
        if src.exists() && fs::symlink_metadata(&dst).is_err() {
            let _ = symlink(&src, &dst);
        }
    }
}

fn cleanup_yazi_user_links(paths: &ThemedAppsPaths) {
    let evoker_yazi = paths.yazi_dir();
    for name in YAZI_USER_LINK_NAMES {
        let dst = evoker_yazi.join(name);
        if fs::symlink_metadata(&dst).is_ok_and(|m| m.file_type().is_symlink()) {
            let _ = fs::remove_file(&dst);
        }
    }
}

pub fn set_app_enabled(
    paths: &ThemedAppsPaths,
    app: ThemedAppKind,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    match app {
        ThemedAppKind::Fastfetch => set_fastfetch_enabled(paths, enabled, palette),
        ThemedAppKind::Nvim => set_nvim_enabled(paths, enabled),
        ThemedAppKind::Rmpc => set_rmpc_enabled(paths, enabled, palette),
        ThemedAppKind::Lazygit => set_lazygit_enabled(paths, enabled, palette),
        ThemedAppKind::Yazi => set_yazi_enabled(paths, enabled, palette),
        ThemedAppKind::Btop => set_btop_enabled(paths, enabled, palette),
        ThemedAppKind::Terminals => set_terminals_enabled(paths, enabled, palette),
        ThemedAppKind::Gtk => set_gtk_enabled(paths, enabled, palette),
        ThemedAppKind::DesktopApps => set_desktop_apps_enabled(paths, enabled, palette),
        ThemedAppKind::Obsidian => set_obsidian_enabled(paths, enabled, palette),
        ThemedAppKind::Browsers => set_browsers_enabled(paths, enabled, palette),
    }
}

pub fn set_fastfetch_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        let user_path = paths.fastfetch_user_overrides();
        if !user_path.is_file() {
            write_atomic(&user_path, FASTFETCH_USER_EXAMPLE.as_bytes(), false)
                .map_err(|e| format!("fastfetch user.json: {e}"))?;
        }
        write_atomic(
            &paths.fastfetch_bin(),
            FASTFETCH_WRAPPER_SH.as_bytes(),
            true,
        )
        .map_err(|e| format!("evoker-fastfetch: {e}"))?;
        let overrides = read_fastfetch_overrides(paths);
        let cfg = render_fastfetch_for_paths(paths, palette, &overrides);
        write_atomic(&paths.fastfetch_conf(), cfg.as_bytes(), false)
            .map_err(|e| format!("fastfetch config: {e}"))?;
        write_atomic(&paths.marker_file("fastfetch"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("Fastfetch activado (evoker-fastfetch)")
    } else {
        let _ = fs::remove_file(paths.marker_file("fastfetch"));
        let _ = fs::remove_file(paths.fastfetch_bin());
        let _ = fs::remove_file(paths.fastfetch_conf());
        let _ = fs::remove_dir(paths.fastfetch_dir());
        Ok("Fastfetch desactivado (user.json conservado)")
    }
}

pub fn set_fastfetch_logo_mode(
    paths: &ThemedAppsPaths,
    mode: FastfetchLogoMode,
    palette: &Palette,
) -> Result<&'static str, String> {
    let user_path = paths.fastfetch_user_overrides();
    let mut map = if user_path.is_file() {
        read_fastfetch_overrides(paths)
    } else {
        serde_json::from_str::<Value>(FASTFETCH_USER_EXAMPLE)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    };
    map.insert(
        "logo_type".to_owned(),
        Value::String(mode.as_str().to_owned()),
    );
    let mut text = serde_json::to_string_pretty(&Value::Object(map.clone()))
        .unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    write_atomic(&user_path, text.as_bytes(), false)
        .map_err(|e| format!("fastfetch user.json: {e}"))?;
    if paths.fastfetch_conf().is_file() || paths.fastfetch_bin().is_file() {
        let cfg = render_fastfetch_for_paths(paths, palette, &map);
        write_atomic(&paths.fastfetch_conf(), cfg.as_bytes(), false)
            .map_err(|e| format!("fastfetch config: {e}"))?;
    }
    Ok(match mode {
        FastfetchLogoMode::Auto => "Logo Fastfetch: distro completo (AUTO)",
        FastfetchLogoMode::Small => "Logo Fastfetch: distro compacto (SMALL)",
    })
}

pub fn set_nvim_enabled(paths: &ThemedAppsPaths, enabled: bool) -> Result<&'static str, String> {
    let colors = paths.nvim_colors();
    let plugin = paths.nvim_plugin();
    let modular = paths.nvim_modular_theme().is_file();
    let bak = paths.backup_dir();
    if enabled {
        if modular {
            if !colors.is_file() {
                write_atomic(&colors, NVIM_COLORS_LUA.as_bytes(), false)
                    .map_err(|e| e.to_string())?;
            }
        } else {
            backup_once(&colors, &bak, "nvim-colors-evoker.lua").map_err(|e| e.to_string())?;
            backup_once(&plugin, &bak, "nvim-plugins-evoker.lua").map_err(|e| e.to_string())?;
            write_atomic(&colors, NVIM_COLORS_LUA.as_bytes(), false).map_err(|e| e.to_string())?;
            write_atomic(&plugin, NVIM_PLUGIN_LUA.as_bytes(), false).map_err(|e| e.to_string())?;
        }
        write_atomic(&paths.marker_file("nvim"), b"1\n", false).map_err(|e| e.to_string())?;
        signal_proc("-USR1", "nvim");
        Ok("Neovim tematizado en vivo (SIGUSR1)")
    } else {
        let _ = fs::remove_file(paths.marker_file("nvim"));
        let mut restored = false;
        if !modular {
            let r1 = restore_or_remove(&colors, &bak, "nvim-colors-evoker.lua")
                .map_err(|e| e.to_string())?;
            let r2 = restore_or_remove(&plugin, &bak, "nvim-plugins-evoker.lua")
                .map_err(|e| e.to_string())?;
            restored = r1 || r2;
        }
        signal_proc("-USR1", "nvim");
        if restored {
            Ok("Neovim restaurado desde respaldo")
        } else {
            Ok("Neovim en tema neutral (SIGUSR1)")
        }
    }
}

pub fn set_lazygit_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        write_atomic(&paths.lazygit_bin(), LAZYGIT_WRAPPER_SH.as_bytes(), true)
            .map_err(|e| e.to_string())?;
        let cfg = render_lazygit_config(palette);
        write_atomic(&paths.lazygit_conf(), cfg.as_bytes(), false).map_err(|e| e.to_string())?;
        write_atomic(&paths.marker_file("lazygit"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("Lazygit activado (evoker-lazygit)")
    } else {
        let _ = fs::remove_file(paths.marker_file("lazygit"));
        let _ = fs::remove_file(paths.lazygit_bin());
        let _ = fs::remove_file(paths.lazygit_conf());
        let _ = fs::remove_dir(paths.lazygit_dir());
        Ok("Lazygit desactivado")
    }
}

pub fn set_yazi_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        write_atomic(&paths.yazi_bin(), YAZI_WRAPPER_SH.as_bytes(), true)
            .map_err(|e| e.to_string())?;
        let theme = render_yazi_theme(palette);
        write_atomic(&paths.yazi_theme(), theme.as_bytes(), false).map_err(|e| e.to_string())?;
        sync_yazi_user_links(paths);
        write_atomic(&paths.marker_file("yazi"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("Yazi activado (evoker-yazi aislado)")
    } else {
        let _ = fs::remove_file(paths.marker_file("yazi"));
        let _ = fs::remove_file(paths.yazi_bin());
        let _ = fs::remove_file(paths.yazi_theme());
        cleanup_yazi_user_links(paths);
        let _ = fs::remove_dir(paths.yazi_dir());
        Ok("Yazi desactivado")
    }
}

fn parse_hex_rgb(raw: &str) -> Option<Rgb> {
    let clean = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some(Rgb::new(r, g, b))
}

/// Loads `~/.cache/evoker/palette.json` (falling back cleanly to `Palette::default()`).
#[must_use]
pub fn load_cached_palette(paths: &ThemedAppsPaths) -> Palette {
    let mut pal = Palette::default();
    let Ok(raw) = fs::read_to_string(paths.palette_json()) else {
        return pal;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return pal;
    };
    let Some(obj) = val.as_object() else {
        return pal;
    };
    let get = |k: &str| obj.get(k).and_then(Value::as_str).and_then(parse_hex_rgb);
    if let Some(c) = get("bg") {
        pal.bg = c;
    }
    if let Some(c) = get("surface") {
        pal.surface = c;
    }
    if let Some(c) = get("chip_bg") {
        pal.chip_bg = c;
    }
    if let Some(c) = get("border") {
        pal.border = c;
    }
    if let Some(c) = get("fg") {
        pal.fg = c;
    }
    if let Some(c) = get("muted") {
        pal.muted = c;
    }
    if let Some(c) = get("accent1") {
        pal.accent1 = c;
    }
    if let Some(c) = get("accent2") {
        pal.accent2 = c;
    }
    pal
}

/// Refreshes isolated CLI/TUI theme files and all currently active opt-in apps at `paths`.
pub fn sync_active_optin_apps_at(paths: &ThemedAppsPaths, palette: &Palette) {
    sync_active_optin_apps_at_with_tui(paths, palette, None);
}

/// Refreshes isolated CLI/TUI theme files and all currently active opt-in apps at `paths`,
/// subtly adapting `rmpc` borders and generated `fastfetch` separators to `frame_style`.
pub fn sync_active_optin_apps_at_with_tui(
    paths: &ThemedAppsPaths,
    palette: &Palette,
    frame_style: Option<TuiFrameStyle>,
) {
    let _ = write_isolated_terminal_themes(paths, palette);
    let snap = ThemedAppsSnapshot::detect_at(paths);
    if snap.fastfetch_enabled {
        let overrides = read_fastfetch_overrides(paths);
        let cfg = render_fastfetch_for_paths_with_tui(paths, palette, &overrides, frame_style);
        let _ = write_atomic(&paths.fastfetch_conf(), cfg.as_bytes(), false);
    }
    if snap.rmpc_enabled {
        let _ = sync_rmpc_files_with_tui(paths, palette, frame_style);
    }
    if snap.lazygit_enabled {
        let _ = write_atomic(
            &paths.lazygit_conf(),
            render_lazygit_config(palette).as_bytes(),
            false,
        );
    }
    if snap.yazi_enabled {
        let _ = write_atomic(
            &paths.yazi_theme(),
            render_yazi_theme(palette).as_bytes(),
            false,
        );
        sync_yazi_user_links(paths);
    }
    if snap.btop_enabled {
        let _ = apply_btop_live(paths, palette);
    }
    if snap.terminals_enabled {
        let _ = apply_terminals_live(paths, palette);
    }
    if snap.gtk_enabled {
        let _ = apply_gtk_live(paths, palette);
    }
    if snap.desktop_apps_enabled {
        let _ = apply_desktop_apps_live(paths, palette);
    }
    if snap.obsidian_enabled {
        sync_obsidian_palette(paths, palette);
    }
    if snap.browsers_enabled {
        sync_browsers_palette(paths, palette);
    }
}

/// Refreshes every currently active opt-in app with Evoker's active `[tui].frame_style`.
pub fn sync_active_optin_apps_with_tui(palette: &Palette, frame_style: TuiFrameStyle) {
    let Some(p) = ThemedAppsPaths::detect() else {
        return;
    };
    sync_active_optin_apps_at_with_tui(&p, palette, Some(frame_style));
}

/// Activates the Evoker session flag and re-applies all opt-in apps enabled by the user.
pub fn resume_session_apps(paths: &ThemedAppsPaths, palette: &Palette) {
    let _ = write_atomic(&paths.theme_active_flag(), b"1\n", false);
    let _ = write_isolated_terminal_themes(paths, palette);
    let snap = ThemedAppsSnapshot::detect_at(paths);
    if snap.fastfetch_enabled {
        let overrides = read_fastfetch_overrides(paths);
        let cfg = render_fastfetch_for_paths(paths, palette, &overrides);
        let _ = write_atomic(&paths.fastfetch_conf(), cfg.as_bytes(), false);
    }
    if snap.rmpc_enabled {
        let _ = sync_rmpc_files(paths, palette);
    }
    if snap.lazygit_enabled {
        let _ = write_atomic(
            &paths.lazygit_conf(),
            render_lazygit_config(palette).as_bytes(),
            false,
        );
    }
    if snap.yazi_enabled {
        let _ = write_atomic(
            &paths.yazi_theme(),
            render_yazi_theme(palette).as_bytes(),
            false,
        );
        sync_yazi_user_links(paths);
    }
    if snap.btop_enabled {
        let _ = apply_btop_live(paths, palette);
    }
    if snap.terminals_enabled {
        let _ = apply_terminals_live(paths, palette);
    }
    if snap.gtk_enabled {
        let _ = apply_gtk_live(paths, palette);
    }
    if snap.desktop_apps_enabled {
        let _ = apply_desktop_apps_live(paths, palette);
    }
    if snap.obsidian_enabled {
        sync_obsidian_palette(paths, palette);
    }
    if snap.browsers_enabled {
        sync_browsers_palette(paths, palette);
    }
    if snap.nvim_enabled {
        signal_proc("-USR1", "nvim");
    }
}

/// Suspends Evoker's shared/GUI themes on exit or shell switch, restoring all backups cleanly
/// while preserving the user's opt-in markers so re-entering Evoker re-activates them.
pub fn suspend_session_apps(paths: &ThemedAppsPaths) {
    let _ = fs::remove_file(paths.theme_active_flag());
    suspend_terminals(paths);
    suspend_btop(paths);
    suspend_gtk(paths);
    suspend_desktop_apps(paths);
    signal_proc("-USR1", "nvim");
}

/// Convenience wrapper for daemon shutdown using detected XDG paths.
pub fn suspend_session_apps_default() {
    if let Some(paths) = ThemedAppsPaths::detect() {
        suspend_session_apps(&paths);
    }
}
