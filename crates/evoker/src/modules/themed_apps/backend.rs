//! Pure-Rust opt-in backend for Evoker themed apps (`fastfetch`, `lazy.nvim`, `rmpc`,
//! `lazygit`, `yazi`, `btop`, terminals, `GTK 3/4`, and `Vesktop / Spicetify`).
//!
//! Zero extra dependencies, zero background threads/timers, atomic writes, and automatic
//! one-time backups so every single toggle is 100 % reversible.

use std::env;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use evoker_core::palette::Palette;
use serde_json::{Map, Value};

use super::browsers::{set_browsers_enabled, sync_browsers_palette};
use super::desktop::{
    set_btop_enabled, set_desktop_apps_enabled, set_gtk_enabled, set_terminals_enabled, signal_proc,
};
use super::generators::{
    render_btop_theme, render_fastfetch_config, render_lazygit_config, render_rmpc_theme,
    render_yazi_theme,
};
use super::obsidian::{set_obsidian_enabled, sync_obsidian_palette};

const FASTFETCH_WRAPPER_SH: &str =
    include_str!("../../../../../config/apps/fastfetch/evoker-fastfetch.sh");
const FASTFETCH_USER_EXAMPLE: &str =
    include_str!("../../../../../config/apps/fastfetch/user.example.json");
const NVIM_COLORS_LUA: &str = include_str!("../../../../../config/apps/nvim/colors/evoker.lua");
const NVIM_PLUGIN_LUA: &str =
    include_str!("../../../../../config/apps/nvim/lua/plugins/evoker.lua");
const RMPC_CONFIG_RON: &str = include_str!("../../../../../config/apps/rmpc/config.ron");
const RMPC_WRAPPER_SH: &str = include_str!("../../../../../config/apps/rmpc/evoker-rmpc.sh");
const LAZYGIT_WRAPPER_SH: &str =
    include_str!("../../../../../config/apps/lazygit/evoker-lazygit.sh");
const YAZI_WRAPPER_SH: &str = include_str!("../../../../../config/apps/yazi/evoker-yazi.sh");

/// Total number of toggleable opt-in apps managed by Evoker.
pub const THEMED_APPS_TOTAL: usize = 11;

/// Identifies one of the 11 opt-in themed apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemedAppKind {
    Fastfetch,
    Nvim,
    Rmpc,
    Lazygit,
    Yazi,
    Btop,
    Terminals,
    Gtk,
    DesktopApps,
    Obsidian,
    Browsers,
}

impl ThemedAppKind {
    pub const ALL: [Self; THEMED_APPS_TOTAL] = [
        Self::Fastfetch,
        Self::Nvim,
        Self::Rmpc,
        Self::Lazygit,
        Self::Yazi,
        Self::Btop,
        Self::Terminals,
        Self::Gtk,
        Self::DesktopApps,
        Self::Obsidian,
        Self::Browsers,
    ];
}

/// Distro logo presentation mode stored in `~/.config/evoker/fastfetch/user.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FastfetchLogoMode {
    #[default]
    Auto,
    Small,
}

impl FastfetchLogoMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Small => "small",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Small => "SMALL",
        }
    }

    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Auto => Self::Small,
            Self::Small => Self::Auto,
        }
    }

    #[must_use]
    pub fn from_str_lossy(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("small") {
            Self::Small
        } else {
            Self::Auto
        }
    }
}

/// Resolved filesystem paths for Evoker opt-in themed apps.
#[derive(Debug, Clone)]
pub struct ThemedAppsPaths {
    pub home_dir: PathBuf,
    pub config_home: PathBuf,
    pub state_home: PathBuf,
    pub bin_dir: PathBuf,
}

impl ThemedAppsPaths {
    #[must_use]
    pub fn detect() -> Option<Self> {
        let home = env::var_os("HOME").map(PathBuf::from)?;
        let config_home = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        let state_home = env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".local/state"), PathBuf::from);
        let bin_dir = env::var_os("PREFIX")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".local/bin"), |p| PathBuf::from(p).join("bin"));
        Some(Self {
            home_dir: home,
            config_home,
            state_home,
            bin_dir,
        })
    }

    #[cfg(test)]
    #[must_use]
    pub fn from_root(root: &Path) -> Self {
        Self {
            home_dir: root.to_path_buf(),
            config_home: root.join(".config"),
            state_home: root.join(".local/state"),
            bin_dir: root.join(".local/bin"),
        }
    }

    #[must_use]
    pub fn fastfetch_dir(&self) -> PathBuf {
        self.config_home.join("evoker/fastfetch")
    }
    #[must_use]
    pub fn fastfetch_conf(&self) -> PathBuf {
        self.fastfetch_dir().join("config.jsonc")
    }
    #[must_use]
    pub fn fastfetch_user_overrides(&self) -> PathBuf {
        self.fastfetch_dir().join("user.json")
    }
    #[must_use]
    pub fn fastfetch_bin(&self) -> PathBuf {
        self.bin_dir.join("evoker-fastfetch")
    }
    #[must_use]
    pub fn nvim_colors(&self) -> PathBuf {
        self.config_home.join("nvim/colors/evoker.lua")
    }
    #[must_use]
    pub fn nvim_plugin(&self) -> PathBuf {
        self.config_home.join("nvim/lua/plugins/evoker.lua")
    }
    #[must_use]
    pub fn rmpc_dir(&self) -> PathBuf {
        self.config_home.join("evoker/rmpc")
    }
    #[must_use]
    pub fn rmpc_conf(&self) -> PathBuf {
        self.rmpc_dir().join("config.ron")
    }
    #[must_use]
    pub fn rmpc_theme(&self) -> PathBuf {
        self.rmpc_dir().join("themes/evoker.ron")
    }
    #[must_use]
    pub fn rmpc_bin(&self) -> PathBuf {
        self.bin_dir.join("evoker-rmpc")
    }
    #[must_use]
    pub fn lazygit_dir(&self) -> PathBuf {
        self.config_home.join("evoker/lazygit")
    }
    #[must_use]
    pub fn lazygit_conf(&self) -> PathBuf {
        self.lazygit_dir().join("config.yml")
    }
    #[must_use]
    pub fn lazygit_bin(&self) -> PathBuf {
        self.bin_dir.join("evoker-lazygit")
    }
    #[must_use]
    pub fn yazi_dir(&self) -> PathBuf {
        self.config_home.join("evoker/yazi")
    }
    #[must_use]
    pub fn yazi_theme(&self) -> PathBuf {
        self.yazi_dir().join("theme.toml")
    }
    #[must_use]
    pub fn yazi_bin(&self) -> PathBuf {
        self.bin_dir.join("evoker-yazi")
    }
    #[must_use]
    pub fn btop_conf(&self) -> PathBuf {
        self.config_home.join("btop/btop.conf")
    }
    #[must_use]
    pub fn btop_theme(&self) -> PathBuf {
        self.config_home.join("btop/themes/evoker.theme")
    }
    #[must_use]
    pub fn foot_colors(&self) -> PathBuf {
        self.config_home.join("foot/evoker-colors.ini")
    }
    #[must_use]
    pub fn kitty_theme(&self) -> PathBuf {
        self.config_home.join("kitty/current-theme.conf")
    }
    #[must_use]
    pub fn alacritty_colors(&self) -> PathBuf {
        self.config_home.join("alacritty/colors.toml")
    }
    #[must_use]
    pub fn gtk3_css(&self) -> PathBuf {
        self.config_home.join("gtk-3.0/gtk.css")
    }
    #[must_use]
    pub fn gtk4_css(&self) -> PathBuf {
        self.config_home.join("gtk-4.0/gtk.css")
    }
    #[must_use]
    pub fn vesktop_theme(&self) -> PathBuf {
        self.config_home
            .join("vesktop/themes/evoker-dynamic.theme.css")
    }
    #[must_use]
    pub fn vesktop_settings(&self) -> PathBuf {
        self.config_home.join("vesktop/settings/settings.json")
    }
    #[must_use]
    pub fn spicetify_dir(&self) -> PathBuf {
        self.config_home.join("spicetify/Themes/EvokerTUI")
    }
    #[must_use]
    pub fn obsidian_dir(&self) -> PathBuf {
        self.config_home.join("evoker/obsidian")
    }
    #[must_use]
    pub fn obsidian_master_css(&self) -> PathBuf {
        self.obsidian_dir().join("evoker-theme.css")
    }
    #[must_use]
    pub fn browser_theme_dir(&self) -> PathBuf {
        self.config_home.join("evoker/browser-theme")
    }
    #[must_use]
    pub fn browser_theme_manifest(&self) -> PathBuf {
        self.browser_theme_dir().join("manifest.json")
    }
    #[must_use]
    pub fn backup_dir(&self) -> PathBuf {
        self.state_home.join("evoker/backups/apps")
    }
    #[must_use]
    pub fn marker_file(&self, name: &str) -> PathBuf {
        self.state_home.join("evoker/apps").join(name)
    }
}

/// Live activation snapshot for all 11 opt-in themed apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ThemedAppsSnapshot {
    pub fastfetch_enabled: bool,
    pub fastfetch_logo: FastfetchLogoMode,
    pub nvim_enabled: bool,
    pub rmpc_enabled: bool,
    pub lazygit_enabled: bool,
    pub yazi_enabled: bool,
    pub btop_enabled: bool,
    pub terminals_enabled: bool,
    pub gtk_enabled: bool,
    pub desktop_apps_enabled: bool,
    pub obsidian_enabled: bool,
    pub browsers_enabled: bool,
}

impl ThemedAppsSnapshot {
    #[must_use]
    pub fn detect() -> Self {
        ThemedAppsPaths::detect().map_or_else(Self::default, |p| Self::detect_at(&p))
    }

    #[must_use]
    pub fn detect_at(p: &ThemedAppsPaths) -> Self {
        let fastfetch_enabled = p.fastfetch_bin().is_file() && p.fastfetch_conf().is_file();
        let fastfetch_logo = read_fastfetch_logo_mode(p);
        let nvim_enabled = p.nvim_colors().is_file() && p.nvim_plugin().is_file();
        let rmpc_enabled = p.rmpc_bin().is_file() && p.rmpc_conf().is_file();
        let lazygit_enabled = p.lazygit_bin().is_file() && p.lazygit_conf().is_file();
        let yazi_enabled = p.yazi_bin().is_file() && p.yazi_theme().is_file();
        let btop_enabled = p.marker_file("btop").is_file() || p.btop_theme().is_file();
        let terminals_enabled = p.marker_file("terminals").is_file();
        let gtk_enabled = p.marker_file("gtk").is_file();
        let desktop_apps_enabled = p.marker_file("desktop_apps").is_file();
        let obsidian_enabled = p.marker_file("obsidian").is_file();
        let browsers_enabled = p.marker_file("browsers").is_file();
        Self {
            fastfetch_enabled,
            fastfetch_logo,
            nvim_enabled,
            rmpc_enabled,
            lazygit_enabled,
            yazi_enabled,
            btop_enabled,
            terminals_enabled,
            gtk_enabled,
            desktop_apps_enabled,
            obsidian_enabled,
            browsers_enabled,
        }
    }

    #[must_use]
    pub const fn is_enabled(self, app: ThemedAppKind) -> bool {
        match app {
            ThemedAppKind::Fastfetch => self.fastfetch_enabled,
            ThemedAppKind::Nvim => self.nvim_enabled,
            ThemedAppKind::Rmpc => self.rmpc_enabled,
            ThemedAppKind::Lazygit => self.lazygit_enabled,
            ThemedAppKind::Yazi => self.yazi_enabled,
            ThemedAppKind::Btop => self.btop_enabled,
            ThemedAppKind::Terminals => self.terminals_enabled,
            ThemedAppKind::Gtk => self.gtk_enabled,
            ThemedAppKind::DesktopApps => self.desktop_apps_enabled,
            ThemedAppKind::Obsidian => self.obsidian_enabled,
            ThemedAppKind::Browsers => self.browsers_enabled,
        }
    }

    /// Number of active opt-in apps (`0..=11`).
    #[must_use]
    pub const fn active_count(self) -> usize {
        (self.fastfetch_enabled as usize)
            + (self.nvim_enabled as usize)
            + (self.rmpc_enabled as usize)
            + (self.lazygit_enabled as usize)
            + (self.yazi_enabled as usize)
            + (self.btop_enabled as usize)
            + (self.terminals_enabled as usize)
            + (self.gtk_enabled as usize)
            + (self.desktop_apps_enabled as usize)
            + (self.obsidian_enabled as usize)
            + (self.browsers_enabled as usize)
    }
}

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
        let mut f = File::create(&tmp)?;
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

fn read_fastfetch_overrides(paths: &ThemedAppsPaths) -> Map<String, Value> {
    fs::read_to_string(paths.fastfetch_user_overrides())
        .ok()
        .and_then(|txt| serde_json::from_str::<Value>(&txt).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn read_fastfetch_logo_mode(paths: &ThemedAppsPaths) -> FastfetchLogoMode {
    read_fastfetch_overrides(paths)
        .get("logo_type")
        .and_then(Value::as_str)
        .map_or(FastfetchLogoMode::Auto, FastfetchLogoMode::from_str_lossy)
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
        let cfg = render_fastfetch_config(palette, &overrides);
        write_atomic(&paths.fastfetch_conf(), cfg.as_bytes(), false)
            .map_err(|e| format!("fastfetch config: {e}"))?;
        Ok("Fastfetch activado (evoker-fastfetch)")
    } else {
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
        let cfg = render_fastfetch_config(palette, &map);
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
    let bak = paths.backup_dir();
    if enabled {
        backup_once(&colors, &bak, "nvim-colors-evoker.lua").map_err(|e| e.to_string())?;
        backup_once(&plugin, &bak, "nvim-plugins-evoker.lua").map_err(|e| e.to_string())?;
        write_atomic(&colors, NVIM_COLORS_LUA.as_bytes(), false).map_err(|e| e.to_string())?;
        write_atomic(&plugin, NVIM_PLUGIN_LUA.as_bytes(), false).map_err(|e| e.to_string())?;
        Ok("LazyVim / Neovim activado con respaldo")
    } else {
        let r1 = restore_or_remove(&colors, &bak, "nvim-colors-evoker.lua")
            .map_err(|e| e.to_string())?;
        let r2 = restore_or_remove(&plugin, &bak, "nvim-plugins-evoker.lua")
            .map_err(|e| e.to_string())?;
        if r1 || r2 {
            Ok("LazyVim / Neovim restaurado desde respaldo")
        } else {
            Ok("LazyVim / Neovim desactivado")
        }
    }
}

pub fn set_rmpc_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        let cfg = paths.rmpc_conf();
        if !cfg.is_file() {
            write_atomic(&cfg, RMPC_CONFIG_RON.as_bytes(), false).map_err(|e| e.to_string())?;
        }
        write_atomic(&paths.rmpc_bin(), RMPC_WRAPPER_SH.as_bytes(), true)
            .map_err(|e| e.to_string())?;
        let theme = render_rmpc_theme(palette);
        write_atomic(&paths.rmpc_theme(), theme.as_bytes(), false).map_err(|e| e.to_string())?;
        Ok("rmpc activado (evoker-rmpc)")
    } else {
        let _ = fs::remove_file(paths.rmpc_bin());
        let _ = fs::remove_file(paths.rmpc_theme());
        let _ = fs::remove_file(paths.rmpc_conf());
        let _ = fs::remove_dir(paths.rmpc_dir().join("themes"));
        let _ = fs::remove_dir(paths.rmpc_dir());
        Ok("rmpc desactivado")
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
        Ok("Lazygit activado (evoker-lazygit)")
    } else {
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
        Ok("Yazi activado (evoker-yazi)")
    } else {
        let _ = fs::remove_file(paths.yazi_bin());
        let _ = fs::remove_file(paths.yazi_theme());
        let _ = fs::remove_dir(paths.yazi_dir());
        Ok("Yazi desactivado")
    }
}

/// Refreshes every currently active opt-in app whenever Evoker's palette changes.
pub fn sync_active_optin_apps(palette: &Palette) {
    let Some(p) = ThemedAppsPaths::detect() else {
        return;
    };
    let snap = ThemedAppsSnapshot::detect_at(&p);
    if snap.fastfetch_enabled {
        let overrides = read_fastfetch_overrides(&p);
        let cfg = render_fastfetch_config(palette, &overrides);
        let _ = write_atomic(&p.fastfetch_conf(), cfg.as_bytes(), false);
    }
    if snap.rmpc_enabled {
        let _ = write_atomic(
            &p.rmpc_theme(),
            render_rmpc_theme(palette).as_bytes(),
            false,
        );
    }
    if snap.lazygit_enabled {
        let _ = write_atomic(
            &p.lazygit_conf(),
            render_lazygit_config(palette).as_bytes(),
            false,
        );
    }
    if snap.yazi_enabled {
        let _ = write_atomic(
            &p.yazi_theme(),
            render_yazi_theme(palette).as_bytes(),
            false,
        );
    }
    if snap.btop_enabled && p.btop_theme().is_file() {
        let _ = write_atomic(
            &p.btop_theme(),
            render_btop_theme(palette).as_bytes(),
            false,
        );
        signal_proc("-USR2", "btop");
    }
    if snap.terminals_enabled {
        let _ = set_terminals_enabled(&p, true, palette);
    }
    if snap.gtk_enabled {
        let _ = set_gtk_enabled(&p, true, palette);
    }
    if snap.desktop_apps_enabled {
        let _ = set_desktop_apps_enabled(&p, true, palette);
    }
    if snap.obsidian_enabled {
        sync_obsidian_palette(&p, palette);
    }
    if snap.browsers_enabled {
        sync_browsers_palette(&p, palette);
    }
}
