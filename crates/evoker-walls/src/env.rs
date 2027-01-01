//! Evoker Shell integration: XDG paths, wallpaper folder discovery, active palette,
//! optional `0600` API key config, and `evoker ctl wallpaper set` dispatch.

use std::env;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Maximum accepted size for `evoker-walls` TOML/JSON config & palette files (`256 KiB`).
const MAX_SMALL_FILE_BYTES: u64 = 256 * 1024;

/// Reads a UTF-8 file from disk with a strict byte cap so oversized or special files cannot OOM.
pub fn read_bounded_utf8(path: &Path, max_bytes: u64) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| format!("{e}"))?;
    let mut buf = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("{e}"))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!("file exceeds maximum size ({max_bytes} bytes)"));
    }
    String::from_utf8(buf).map_err(|e| format!("invalid UTF-8: {e}"))
}

/// Replaces a leading `$HOME` prefix with `~` so user home paths are not exposed on screen.
#[must_use]
pub fn collapse_home_tilde(path: &Path, home: Option<&Path>) -> String {
    if let Some(home_dir) = home.filter(|h| !h.as_os_str().is_empty())
        && let Ok(rel) = path.strip_prefix(home_dir)
    {
        if rel.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rel.display());
    }
    path.display().to_string()
}

use evoker_core::config::{Config, EvokerPaths, XdgEnv, expand_tilde};
use evoker_core::palette::{Palette, Rgb};
use evoker_core::state::write_atomic_0600;
use serde::{Deserialize, Serialize};

use crate::model::{ProviderId, parse_hex_color};

/// Resolved filesystem layout for `evoker-walls` (respects XDG vars for isolated tests).
#[derive(Debug, Clone)]
pub struct WallsPaths {
    pub home_dir: Option<PathBuf>,
    pub evoker: EvokerPaths,
    pub wallpaper_dir: PathBuf,
    pub walls_config_file: PathBuf,
    pub collections_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub palette_json: PathBuf,
}

impl WallsPaths {
    /// Resolves paths from current environment + `~/.config/evoker/config.toml`.
    pub fn from_env() -> Result<Self, String> {
        let home = env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let config_home = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let cache_home = env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let data_home = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let state_home = env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);

        let xdg = XdgEnv {
            home: home.as_deref(),
            config_home: config_home.as_deref(),
            cache_home: cache_home.as_deref(),
            data_home: data_home.as_deref(),
            state_home: state_home.as_deref(),
            runtime_dir: runtime_dir.as_deref(),
        };
        Self::resolve(&xdg)
    }

    /// Pure path resolver (testable with custom `XdgEnv` without mutating process env).
    pub fn resolve(xdg: &XdgEnv<'_>) -> Result<Self, String> {
        let evoker = EvokerPaths::resolve(xdg).map_err(|e| format!("evoker paths: {e}"))?;
        let evoker_cfg = Config::from_file(&evoker.config_file()).unwrap_or_default();
        let wallpaper_dir =
            expand_tilde(&evoker_cfg.wallpaper.dir, xdg.home).unwrap_or_else(|_| {
                xdg.home.map_or_else(
                    || PathBuf::from("Pictures/Wallpapers"),
                    |h| h.join("Pictures/Wallpapers"),
                )
            });

        let walls_config_dir = evoker.config_dir.join("walls");
        let walls_config_file = walls_config_dir.join("config.toml");
        let collections_dir = walls_config_dir.join("collections");

        let cache_base = xdg
            .cache_home
            .map(Path::to_path_buf)
            .or_else(|| xdg.home.map(|h| h.join(".cache")))
            .ok_or_else(|| {
                "cannot resolve cache directory (set HOME or XDG_CACHE_HOME)".to_owned()
            })?;
        let cache_dir = cache_base.join("evoker-walls");
        let thumbs_dir = cache_dir.join("thumbs");
        let palette_json = evoker.cache_dir.join("palette.json");

        Ok(Self {
            home_dir: xdg.home.map(Path::to_path_buf),
            evoker,
            wallpaper_dir,
            walls_config_file,
            collections_dir,
            cache_dir,
            thumbs_dir,
            palette_json,
        })
    }
}

/// Persisted `evoker-walls` settings (stored at `0600` because API keys are optional secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WallsConfig {
    pub default_provider: ProviderId,
    pub cache_max_mb: u64,
    /// Opt-in flag enabling Sketchy/NSFW purity filters and the optional `yande.re` provider.
    /// Disabled (`false`) by default; user assumes full responsibility when enabling.
    pub allow_nsfw: bool,
    pub wallhaven_api_key: Option<String>,
    pub danbooru_user: Option<String>,
    pub danbooru_api_key: Option<String>,
}

impl Default for WallsConfig {
    fn default() -> Self {
        Self {
            default_provider: ProviderId::All,
            cache_max_mb: 64,
            allow_nsfw: false,
            wallhaven_api_key: None,
            danbooru_user: None,
            danbooru_api_key: None,
        }
    }
}

impl WallsConfig {
    #[must_use]
    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = read_bounded_utf8(path, MAX_SMALL_FILE_BYTES) else {
            return Self::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    pub fn save_0600(&self, path: &Path) -> Result<(), String> {
        let body = toml::to_string_pretty(self).map_err(|e| format!("serialize config: {e}"))?;
        let header = "# Evoker Walls configuration (0600)\n\
# allow_nsfw is opt-in (false by default) and enabled strictly under user responsibility.\n\
# Note: Wallhaven NSFW purity (001/111) requires wallhaven_api_key.\n\n";
        let full = format!("{header}{body}");
        write_atomic_0600(path, full.as_bytes()).map_err(|e| format!("write config: {e}"))
    }

    #[must_use]
    pub fn cache_max_bytes(&self) -> u64 {
        self.cache_max_mb.clamp(8, 1024) * 1024 * 1024
    }
}

/// Lightweight fingerprint `(mtime_nanos, len)` for `palette.json` without reading file contents.
#[must_use]
pub fn palette_fingerprint(path: &Path) -> Option<(u128, u64)> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((mtime, meta.len()))
}

/// Loads Evoker's live `palette.json`, falling back to `Palette::default_fixed()`.
#[must_use]
pub fn load_evoker_palette(paths: &WallsPaths) -> Palette {
    let mut pal = Palette::default_fixed();
    let Ok(raw) = read_bounded_utf8(&paths.palette_json, MAX_SMALL_FILE_BYTES) else {
        return pal;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return pal;
    };
    let Some(obj) = val.as_object() else {
        return pal;
    };
    let get = |k: &str| {
        obj.get(k)
            .and_then(serde_json::Value::as_str)
            .and_then(parse_hex_color)
            .map(|(_, (r, g, b))| Rgb::new(r, g, b))
    };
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

/// Formats an `Rgb` color as lowercase `rrggbb` (without `#`).
#[must_use]
pub fn rgb_to_hex(c: Rgb) -> String {
    format!("{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// Applies `image_path` as wallpaper through a running Evoker daemon (`evoker ctl wallpaper set`).
pub fn apply_wallpaper_via_evoker(image_path: &Path) -> Result<String, String> {
    let target = fs::canonicalize(image_path).unwrap_or_else(|_| image_path.to_path_buf());
    let bin = find_evoker_bin()
        .ok_or_else(|| "evoker binary not found in PATH or ~/.local/bin".to_owned())?;
    let output = Command::new(&bin)
        .args(["ctl", "wallpaper", "set"])
        .arg(&target)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("failed to run {}: {e}", bin.display()))?;
    if output.status.success() {
        let msg = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok(if msg.is_empty() {
            format!("Applied {}", target.display())
        } else {
            msg
        })
    } else {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(if err.is_empty() {
            "evoker daemon did not accept wallpaper set (is evoker running?)".to_owned()
        } else {
            err
        })
    }
}

fn find_evoker_bin() -> Option<PathBuf> {
    if let Ok(home) = env::var("HOME") {
        let local = PathBuf::from(home).join(".local/bin/evoker");
        if local.is_file() {
            return Some(local);
        }
    }
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let cand = dir.join("evoker");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_custom_wallpaper_dir_and_palette_in_isolated_xdg() {
        let root = std::env::temp_dir().join(format!("evoker-walls-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cfg_dir = root.join("cfg/evoker");
        let cache_dir = root.join("cache/evoker");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::create_dir_all(&cache_dir).unwrap();
        fs::write(
            cfg_dir.join("config.toml"),
            "[wallpaper]\ndir = \"~/CustomWalls\"\n",
        )
        .unwrap();
        fs::write(
            cache_dir.join("palette.json"),
            r##"{"accent1":"#0099cc","bg":"#101418"}"##,
        )
        .unwrap();

        let xdg = XdgEnv {
            home: Some(&root),
            config_home: Some(&root.join("cfg")),
            cache_home: Some(&root.join("cache")),
            data_home: Some(&root.join("data")),
            state_home: Some(&root.join("state")),
            runtime_dir: None,
        };
        let paths = WallsPaths::resolve(&xdg).expect("resolve");
        assert_eq!(paths.wallpaper_dir, root.join("CustomWalls"));
        let pal = load_evoker_palette(&paths);
        assert_eq!(rgb_to_hex(pal.accent1), "0099cc");

        let cfg = WallsConfig::default();
        cfg.save_0600(&paths.walls_config_file).expect("save 0600");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&paths.walls_config_file)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn collapses_home_prefix_to_tilde_and_caps_file_reads() {
        let home = Path::new("/home/alice");
        assert_eq!(
            collapse_home_tilde(Path::new("/home/alice/Pictures/Wallpapers"), Some(home)),
            "~/Pictures/Wallpapers"
        );
        assert_eq!(collapse_home_tilde(home, Some(home)), "~");
        assert_eq!(
            collapse_home_tilde(Path::new("/tmp/other.png"), Some(home)),
            "/tmp/other.png"
        );

        let dir = std::env::temp_dir().join(format!("evoker-walls-cap-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let big = dir.join("big.txt");
        fs::write(&big, vec![b'x'; 256]).unwrap();
        assert!(read_bounded_utf8(&big, 128).is_err());
        assert!(read_bounded_utf8(&big, 256).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
