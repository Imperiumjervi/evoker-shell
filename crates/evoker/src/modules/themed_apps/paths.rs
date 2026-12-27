//! XDG path resolution, app-kind descriptors, and activation snapshots for `themed_apps`.

use std::env;
use std::fs;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use serde_json::{Map, Value};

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
    pub data_home: PathBuf,
    pub cache_home: PathBuf,
    pub state_home: PathBuf,
    pub runtime_dir: Option<PathBuf>,
    pub bin_dir: PathBuf,
}

impl ThemedAppsPaths {
    #[must_use]
    pub fn detect() -> Option<Self> {
        let home = env::var_os("HOME").map(PathBuf::from)?;
        let xdg = |key: &str, fallback: &str| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map_or_else(|| home.join(fallback), PathBuf::from)
        };
        let bin_dir = env::var_os("PREFIX")
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".local/bin"), |p| PathBuf::from(p).join("bin"));
        Some(Self {
            home_dir: home.clone(),
            config_home: xdg("XDG_CONFIG_HOME", ".config"),
            data_home: xdg("XDG_DATA_HOME", ".local/share"),
            cache_home: xdg("XDG_CACHE_HOME", ".cache"),
            state_home: xdg("XDG_STATE_HOME", ".local/state"),
            runtime_dir: env::var_os("XDG_RUNTIME_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            bin_dir,
        })
    }

    #[cfg(test)]
    #[must_use]
    pub fn from_root(root: &Path) -> Self {
        Self {
            home_dir: root.to_path_buf(),
            config_home: root.join(".config"),
            data_home: root.join(".local/share"),
            cache_home: root.join(".cache"),
            state_home: root.join(".local/state"),
            runtime_dir: Some(root.join("runtime")),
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
    pub fn user_fastfetch_conf(&self) -> PathBuf {
        self.config_home.join("fastfetch/config.jsonc")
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
    pub fn nvim_modular_theme(&self) -> PathBuf {
        self.config_home.join("nvim/lua/config/theme.lua")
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
    pub fn rmpc_user_overrides(&self) -> PathBuf {
        self.rmpc_dir().join("user.json")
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
    pub fn kitty_bin(&self) -> PathBuf {
        self.bin_dir.join("evoker-kitty")
    }
    #[must_use]
    pub fn fish_theme(&self) -> PathBuf {
        self.config_home.join("evoker/fish/evoker-theme.fish")
    }
    #[must_use]
    pub fn themes_dir(&self) -> PathBuf {
        self.state_home.join("evoker/themes")
    }
    #[must_use]
    pub fn isolated_kitty_theme(&self) -> PathBuf {
        self.themes_dir().join("terminals/kitty.conf")
    }
    #[must_use]
    pub fn isolated_foot_theme(&self) -> PathBuf {
        self.themes_dir().join("terminals/foot.ini")
    }
    #[must_use]
    pub fn isolated_alacritty_theme(&self) -> PathBuf {
        self.themes_dir().join("terminals/alacritty.toml")
    }
    #[must_use]
    pub fn isolated_terminal_sequences(&self) -> PathBuf {
        self.themes_dir().join("terminals/sequences.txt")
    }
    #[must_use]
    pub fn isolated_fish_palette(&self) -> PathBuf {
        self.themes_dir().join("fish/palette.fish")
    }
    #[must_use]
    pub fn theme_active_flag(&self) -> PathBuf {
        self.state_home.join("evoker/theme-active")
    }
    #[must_use]
    pub fn palette_json(&self) -> PathBuf {
        self.cache_home.join("evoker/palette.json")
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
    pub fn spicetify_conf(&self) -> PathBuf {
        self.config_home.join("spicetify/config-xpui.ini")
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
        let nvim_legacy = !p.nvim_modular_theme().is_file()
            && p.nvim_colors().is_file()
            && p.nvim_plugin().is_file();
        Self {
            fastfetch_enabled: p.marker_file("fastfetch").is_file()
                || (p.fastfetch_bin().is_file() && p.fastfetch_conf().is_file()),
            fastfetch_logo: read_fastfetch_logo_mode(p),
            nvim_enabled: p.marker_file("nvim").is_file() || nvim_legacy,
            rmpc_enabled: p.marker_file("rmpc").is_file()
                || (p.rmpc_bin().is_file() && p.rmpc_conf().is_file()),
            lazygit_enabled: p.marker_file("lazygit").is_file()
                || (p.lazygit_bin().is_file() && p.lazygit_conf().is_file()),
            yazi_enabled: p.marker_file("yazi").is_file()
                || (p.yazi_bin().is_file() && p.yazi_theme().is_file()),
            btop_enabled: p.marker_file("btop").is_file() || p.btop_theme().is_file(),
            terminals_enabled: p.marker_file("terminals").is_file(),
            gtk_enabled: p.marker_file("gtk").is_file(),
            desktop_apps_enabled: p.marker_file("desktop_apps").is_file(),
            obsidian_enabled: p.marker_file("obsidian").is_file(),
            browsers_enabled: p.marker_file("browsers").is_file(),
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

pub(super) fn read_fastfetch_overrides(paths: &ThemedAppsPaths) -> Map<String, Value> {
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
