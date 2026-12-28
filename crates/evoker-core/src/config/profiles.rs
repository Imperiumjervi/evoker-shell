//! Safe, shareable visual profiles / saved themes (`RiceProfile`).
//!
//! Sanitization is enforced **by type** and by `#[serde(deny_unknown_fields)]`:
//! `[ai]`, `[weather]`, `[capture]`, `[lyrics]`, `[idle]`, `[system]`, and host paths are
//! structurally absent from [`RiceProfile`], so exporting a profile can never leak secrets
//! (`api_key`), geolocation coordinates, or local directories, and applying a profile always
//! preserves the user's private settings intact.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::palette::{AccentOverride, Palette, PaletteProfile, PaletteScheme};

use super::persistence::create_private_file;
use super::{
    AnimationsMode, BarsConfig, Config, ConfigError, EffectsConfig, FONT_SIZE_DEFAULT,
    GreeterConfig, LIVE_FPS_DEFAULT, LIVE_SCALE_PCT_DEFAULT, LiveBackend, LivePauseMode,
    PaletteMode, TuiConfig, VISUALIZER_BARS_DEFAULT, VISUALIZER_FPS_DEFAULT,
    WIDGET_MARGIN_DEFAULT_PX, WidgetKind,
};

/// Maximum length of a profile slug (`[a-zA-Z0-9_-]`).
pub const MAX_PROFILE_SLUG_LEN: usize = 48;

/// Maximum accepted TOML payload size for a `RiceProfile` (`256 KiB`).
pub const MAX_PROFILE_TOML_BYTES: usize = 256 * 1024;

/// Maximum character length for metadata text fields (`author`, `description`).
const MAX_META_TEXT_LEN: usize = 200;

/// Errors produced while validating, loading, saving, or applying a [`RiceProfile`].
#[derive(Debug, Error)]
pub enum ProfileError {
    /// Profile slug violated `[a-zA-Z0-9_-]`, length bounds, or path-traversal safety.
    #[error("invalid profile slug `{slug}`: {reason}")]
    InvalidSlug { slug: String, reason: &'static str },

    /// Profile payload exceeded [`MAX_PROFILE_TOML_BYTES`].
    #[error("profile exceeds maximum size of {MAX_PROFILE_TOML_BYTES} bytes")]
    TooLarge,

    /// TOML deserialization error (including rejected unknown/private sections).
    #[error("failed to parse profile TOML: {0}")]
    TomlDe(#[from] toml::de::Error),

    /// TOML serialization error.
    #[error("failed to serialize profile TOML: {0}")]
    TomlSer(#[from] toml::ser::Error),

    /// Resulting merged configuration failed `Config::validate()`.
    #[error("invalid profile settings: {0}")]
    Config(#[from] ConfigError),

    /// Profile file was not found.
    #[error("profile `{0}` not found")]
    NotFound(String),

    /// Filesystem I/O failure.
    #[error("profile I/O error at `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Validates a profile slug strictly (`1..=48` ASCII chars `[a-zA-Z0-9_-]`, starting with alphanumeric).
///
/// Eliminates path traversal (`..`, `/`, `\`), hidden dotfiles (`.name`), and CLI flag ambiguity (`-name`).
pub fn validate_profile_slug(slug: &str) -> Result<&str, ProfileError> {
    if slug.is_empty() {
        return Err(ProfileError::InvalidSlug {
            slug: slug.to_owned(),
            reason: "must not be empty",
        });
    }
    if slug.len() > MAX_PROFILE_SLUG_LEN {
        return Err(ProfileError::InvalidSlug {
            slug: slug.to_owned(),
            reason: "exceeds 48 characters",
        });
    }
    let bytes = slug.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return Err(ProfileError::InvalidSlug {
            slug: slug.to_owned(),
            reason: "must start with an ASCII letter or digit",
        });
    }
    if !bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ProfileError::InvalidSlug {
            slug: slug.to_owned(),
            reason: "only ASCII letters, digits, `_` and `-` are allowed",
        });
    }
    Ok(slug)
}

/// `[meta]` header describing a shareable [`RiceProfile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileMeta {
    pub name: String,
    pub author: String,
    pub description: String,
    pub evoker_version: String,
}

impl Default for ProfileMeta {
    fn default() -> Self {
        Self {
            name: "custom".to_owned(),
            author: String::new(),
            description: String::new(),
            evoker_version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

/// Visual-only subset of `[general]` safe to share across machines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileGeneral {
    pub font_primary: String,
    pub font_size: u16,
    pub animations: AnimationsMode,
}

impl Default for ProfileGeneral {
    fn default() -> Self {
        Self {
            font_primary: super::FONT_PRIMARY_PATH.to_owned(),
            font_size: FONT_SIZE_DEFAULT,
            animations: AnimationsMode::Short,
        }
    }
}

/// Visual palette preferences + optional autonomous [`Palette`] snapshot for "Saved Themes".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfilePalette {
    pub mode: PaletteMode,
    pub scheme: PaletteScheme,
    pub profile: PaletteProfile,
    #[serde(alias = "accent")]
    pub custom_accent: AccentOverride,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Palette>,
}

impl Default for ProfilePalette {
    fn default() -> Self {
        Self {
            mode: PaletteMode::Auto,
            scheme: PaletteScheme::Auto,
            profile: PaletteProfile::Vivid,
            custom_accent: AccentOverride::default(),
            snapshot: None,
        }
    }
}

/// Visual-only subset of `[widgets]` (enabled layout & margins; excludes ping host/timings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileWidgets {
    pub enabled: Vec<WidgetKind>,
    pub margin_x: i32,
    pub margin_y: i32,
}

impl Default for ProfileWidgets {
    fn default() -> Self {
        Self {
            enabled: Vec::new(),
            margin_x: WIDGET_MARGIN_DEFAULT_PX,
            margin_y: WIDGET_MARGIN_DEFAULT_PX,
        }
    }
}

/// Visual-only subset of `[wallpaper]` live-engine settings (zero host paths).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileLiveWallpaper {
    pub live_enabled: bool,
    pub live_fps: u16,
    pub live_scale_pct: u8,
    pub live_pause_mode: LivePauseMode,
    pub live_backend: LiveBackend,
}

impl Default for ProfileLiveWallpaper {
    fn default() -> Self {
        Self {
            live_enabled: true,
            live_fps: LIVE_FPS_DEFAULT,
            live_scale_pct: LIVE_SCALE_PCT_DEFAULT,
            live_pause_mode: LivePauseMode::default(),
            live_backend: LiveBackend::default(),
        }
    }
}

/// Visual-only subset of `[media]` (audio visualizer preferences).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileMedia {
    pub visualizer_enabled: bool,
    #[serde(default = "super::default_true")]
    pub visualizer_in_bar: bool,
    pub visualizer_bars: u8,
    pub visualizer_fps: u8,
}

impl Default for ProfileMedia {
    fn default() -> Self {
        Self {
            visualizer_enabled: false,
            visualizer_in_bar: true,
            visualizer_bars: VISUALIZER_BARS_DEFAULT,
            visualizer_fps: VISUALIZER_FPS_DEFAULT,
        }
    }
}

/// Shareable Evoker visual profile ("Saved Theme" / Rice).
///
/// Structurally excludes all secrets and host-local paths (`[ai]`, `[weather]`, `[capture]`,
/// `[lyrics]`, `[idle]`, `[system]`, `[wallpaper]` paths).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RiceProfile {
    pub meta: ProfileMeta,
    pub general: ProfileGeneral,
    pub palette: ProfilePalette,
    #[serde(default)]
    pub tui: TuiConfig,
    #[serde(default)]
    pub greeter: GreeterConfig,
    pub bars: BarsConfig,
    pub effects: EffectsConfig,
    #[serde(default)]
    pub live_wallpaper: ProfileLiveWallpaper,
    #[serde(default)]
    pub media: ProfileMedia,
    pub widgets: ProfileWidgets,
}

impl RiceProfile {
    /// Extracts ONLY the visual/aesthetic configuration from `config`, discarding all private data.
    #[must_use]
    pub fn from_config(
        config: &Config,
        mut meta: ProfileMeta,
        palette_snapshot: Option<Palette>,
    ) -> Self {
        meta.author = sanitize_meta_text(&meta.author);
        meta.description = sanitize_meta_text(&meta.description);
        if meta.evoker_version.trim().is_empty() {
            meta.evoker_version = env!("CARGO_PKG_VERSION").to_owned();
        }
        Self {
            meta,
            general: ProfileGeneral {
                font_primary: config.general.font_primary.clone(),
                font_size: config.general.font_size,
                animations: config.general.animations,
            },
            palette: ProfilePalette {
                mode: config.palette.mode,
                scheme: config.palette.scheme,
                profile: config.palette.profile,
                custom_accent: config.palette.accent,
                snapshot: palette_snapshot,
            },
            tui: config.tui,
            greeter: config.greeter,
            bars: config.bars.clone(),
            effects: config.effects,
            live_wallpaper: ProfileLiveWallpaper {
                live_enabled: config.wallpaper.live_enabled,
                live_fps: config.wallpaper.live_fps,
                live_scale_pct: config.wallpaper.live_scale_pct,
                live_pause_mode: config.wallpaper.live_pause_mode,
                live_backend: config.wallpaper.live_backend,
            },
            media: ProfileMedia {
                visualizer_enabled: config.media.visualizer_enabled,
                visualizer_in_bar: config.media.visualizer_in_bar,
                visualizer_bars: config.media.visualizer_bars,
                visualizer_fps: config.media.visualizer_fps,
            },
            widgets: ProfileWidgets {
                enabled: config.widgets.enabled.clone(),
                margin_x: config.widgets.margin_x,
                margin_y: config.widgets.margin_y,
            },
        }
    }

    /// Parses and validates a [`RiceProfile`] from TOML (rejecting oversized or unknown sections).
    pub fn from_toml_str(raw: &str) -> Result<Self, ProfileError> {
        if raw.len() > MAX_PROFILE_TOML_BYTES {
            return Err(ProfileError::TooLarge);
        }
        let profile: Self = toml::from_str(raw)?;
        validate_profile_slug(&profile.meta.name)?;
        // Validate all aesthetic fields through `Config::validate()` against defaults.
        let _ = apply_profile_to_config(&Config::default(), &profile)?;
        Ok(profile)
    }

    /// Serializes this profile into pretty TOML after validating its slug and ranges.
    pub fn to_toml_string(&self) -> Result<String, ProfileError> {
        validate_profile_slug(&self.meta.name)?;
        let _ = apply_profile_to_config(&Config::default(), self)?;
        Ok(toml::to_string_pretty(self)?)
    }
}

fn sanitize_meta_text(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(MAX_META_TEXT_LEN)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Purely merges `profile` onto `current`, preserving all private user settings
/// (`[ai]`, `[weather]`, `[capture]`, `[lyrics]`, `[idle]`, `[system]`, `[wallpaper]`, etc.)
/// and validating the resulting [`Config`].
pub fn apply_profile_to_config(
    current: &Config,
    profile: &RiceProfile,
) -> Result<Config, ConfigError> {
    let mut merged = current.clone();
    merged.general.font_primary = profile.general.font_primary.clone();
    merged.general.font_size = profile.general.font_size;
    merged.general.animations = profile.general.animations;
    merged.general.active_profile =
        (!profile.meta.name.trim().is_empty()).then(|| profile.meta.name.trim().to_owned());

    merged.palette.mode = profile.palette.mode;
    merged.palette.scheme = profile.palette.scheme;
    merged.palette.profile = profile.palette.profile;
    merged.palette.accent = profile.palette.custom_accent;
    if let Some(snapshot) = profile.palette.snapshot {
        merged.palette.fixed = snapshot;
    }

    merged.tui = profile.tui;
    merged.greeter = profile.greeter;
    merged.bars = profile.bars.clone();
    merged.effects = profile.effects;
    merged.wallpaper.live_enabled = profile.live_wallpaper.live_enabled;
    merged.wallpaper.live_fps = profile.live_wallpaper.live_fps;
    merged.wallpaper.live_scale_pct = profile.live_wallpaper.live_scale_pct;
    merged.wallpaper.live_pause_mode = profile.live_wallpaper.live_pause_mode;
    merged.wallpaper.live_backend = profile.live_wallpaper.live_backend;
    merged.media.visualizer_enabled = profile.media.visualizer_enabled;
    merged.media.visualizer_in_bar = profile.media.visualizer_in_bar;
    merged.media.visualizer_bars = profile.media.visualizer_bars;
    merged.media.visualizer_fps = profile.media.visualizer_fps;

    merged.widgets.enabled = profile.widgets.enabled.clone();
    merged.widgets.margin_x = profile.widgets.margin_x;
    merged.widgets.margin_y = profile.widgets.margin_y;

    merged.validate()?;
    Ok(merged)
}

/// Resolves `<profiles_dir>/<slug>.toml` after strict slug validation.
pub fn profile_file_path(profiles_dir: &Path, slug: &str) -> Result<PathBuf, ProfileError> {
    let clean = validate_profile_slug(slug)?;
    Ok(profiles_dir.join(format!("{clean}.toml")))
}

/// Lists sorted valid profile slugs stored in `profiles_dir`.
#[must_use]
pub fn list_profile_slugs(profiles_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(profiles_dir) else {
        return Vec::new();
    };
    let mut slugs: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.file_type().ok()?;
            if !meta.is_file() {
                return None;
            }
            let name = e.file_name();
            let s = name.to_str()?;
            let stem = s.strip_suffix(".toml")?;
            validate_profile_slug(stem).ok().map(str::to_owned)
        })
        .collect();
    slugs.sort();
    slugs
}

/// Loads and validates a saved profile by slug from `profiles_dir`.
pub fn load_profile(profiles_dir: &Path, slug: &str) -> Result<RiceProfile, ProfileError> {
    let path = profile_file_path(profiles_dir, slug)?;
    let meta = fs::symlink_metadata(&path).map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            ProfileError::NotFound(slug.to_owned())
        } else {
            ProfileError::Io {
                path: path.clone(),
                source,
            }
        }
    })?;
    if !meta.file_type().is_file() {
        return Err(ProfileError::Io {
            path,
            source: io::Error::new(
                io::ErrorKind::InvalidData,
                "profile path is not a regular file",
            ),
        });
    }
    if meta.len() > MAX_PROFILE_TOML_BYTES as u64 {
        return Err(ProfileError::TooLarge);
    }
    let raw = fs::read_to_string(&path).map_err(|source| ProfileError::Io {
        path: path.clone(),
        source,
    })?;
    RiceProfile::from_toml_str(&raw)
}

/// Atomically writes `profile` into `<profiles_dir>/<slug>.toml` with owner-only `0600` permissions.
pub fn save_profile_atomic(
    profiles_dir: &Path,
    slug: &str,
    profile: &RiceProfile,
) -> Result<PathBuf, ProfileError> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let clean = validate_profile_slug(slug)?;
    let mut normalized = profile.clone();
    normalized.meta.name = clean.to_owned();
    let serialized = normalized.to_toml_string()?;

    fs::create_dir_all(profiles_dir).map_err(|source| ProfileError::Io {
        path: profiles_dir.to_path_buf(),
        source,
    })?;
    let target = profiles_dir.join(format!("{clean}.toml"));
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = profiles_dir.join(format!(".{clean}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut f = create_private_file(&tmp)?;
        f.write_all(serialized.as_bytes())?;
        f.sync_all()
    })();
    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(ProfileError::Io { path: tmp, source });
    }
    if let Err(source) = fs::rename(&tmp, &target) {
        let _ = fs::remove_file(&tmp);
        return Err(ProfileError::Io {
            path: target,
            source,
        });
    }
    Ok(target)
}

/// Deletes `<profiles_dir>/<slug>.toml` after strict slug validation.
pub fn delete_profile(profiles_dir: &Path, slug: &str) -> Result<(), ProfileError> {
    let path = profile_file_path(profiles_dir, slug)?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            Err(ProfileError::NotFound(slug.to_owned()))
        }
        Err(source) => Err(ProfileError::Io { path, source }),
    }
}

/// Applies `profile` over `current`, backs up any existing `config_path` into `backup_dir`
/// (`0600`), and atomically saves the merged configuration (`0600`).
pub fn apply_profile_and_save(
    config_path: &Path,
    backup_dir: &Path,
    current: &Config,
    profile: &RiceProfile,
) -> Result<(Config, Option<PathBuf>), ProfileError> {
    let merged = apply_profile_to_config(current, profile)?;
    let backup = if config_path.is_file() {
        Some(backup_config_private(config_path, backup_dir)?)
    } else {
        None
    };
    merged.save_atomic(config_path)?;
    Ok((merged, backup))
}

fn backup_config_private(config_path: &Path, backup_dir: &Path) -> Result<PathBuf, ProfileError> {
    static BAK_SEQ: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(backup_dir).map_err(|source| ProfileError::Io {
        path: backup_dir.to_path_buf(),
        source,
    })?;
    let bytes = fs::read(config_path).map_err(|source| ProfileError::Io {
        path: config_path.to_path_buf(),
        source,
    })?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let seq = BAK_SEQ.fetch_add(1, Ordering::Relaxed);
    let dst = backup_dir.join(format!("config-pre-profile-{ts}-{seq}.toml"));
    let write_res = (|| -> io::Result<()> {
        let mut f = create_private_file(&dst)?;
        f.write_all(&bytes)?;
        f.sync_all()
    })();
    if let Err(source) = write_res {
        let _ = fs::remove_file(&dst);
        return Err(ProfileError::Io { path: dst, source });
    }
    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BarLayout, BarStyle};
    use crate::palette::Rgb;

    fn sample_sensitive_config() -> Config {
        let mut cfg = Config::default();
        cfg.ai.api_key = "sk-live-super-secret-key-999".to_owned();
        cfg.weather.latitude = 40.4168;
        cfg.weather.longitude = -3.7038;
        cfg.capture.rec_dir = "/home/alice/private-recordings".to_owned();
        cfg.lyrics.local_dirs = vec!["/home/alice/private-music".to_owned()];
        cfg.idle.lock_timeout_secs = 900;
        cfg.system.enabled = true;
        cfg.wallpaper.dir = "/home/alice/private-walls".to_owned();
        cfg.wallpaper.current = "/home/alice/private-walls/secret.png".to_owned();
        cfg
    }

    #[test]
    fn slug_validation_blocks_path_traversal_and_special_chars() {
        for ok in ["neon", "my_rice-01", "A1", "tokyo-night_v2"] {
            assert!(validate_profile_slug(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            ".hidden",
            "-flag",
            "../etc/passwd",
            "a/b",
            "a\\b",
            "has space",
            "bad.dot",
            "null\0byte",
            &"a".repeat(MAX_PROFILE_SLUG_LEN + 1),
        ] {
            assert!(validate_profile_slug(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn exported_profile_never_leaks_secrets_or_private_sections() {
        let cfg = sample_sensitive_config();
        let profile = RiceProfile::from_config(
            &cfg,
            ProfileMeta {
                name: "cyber-neon".to_owned(),
                author: "jeffer".to_owned(),
                description: "Neon minimal rice".to_owned(),
                evoker_version: "0.3.0".to_owned(),
            },
            Some(Palette::default_fixed()),
        );
        let toml_out = profile.to_toml_string().expect("serialize");
        for forbidden in [
            "sk-live-super-secret-key-999",
            "api_key",
            "40.4168",
            "-3.7038",
            "latitude",
            "longitude",
            "private-recordings",
            "rec_dir",
            "private-music",
            "local_dirs",
            "private-walls",
            "[ai]",
            "[weather]",
            "[capture]",
            "[lyrics]",
            "[idle]",
            "[system]",
        ] {
            assert!(
                !toml_out.contains(forbidden),
                "leaked forbidden token `{forbidden}` in:\n{toml_out}"
            );
        }
        // Reject any imported TOML attempting to sneak private sections in.
        let injected = format!("{toml_out}\n[ai]\napi_key = \"evil\"\n");
        assert!(RiceProfile::from_toml_str(&injected).is_err());
    }

    #[test]
    fn apply_profile_preserves_user_secrets_and_roundtrips_effects() {
        let user_cfg = sample_sensitive_config();

        let mut donor = Config::default();
        donor.general.font_size = 13;
        donor.palette.profile = PaletteProfile::Neon;
        donor.palette.accent = AccentOverride::Custom(Rgb::new(0x00, 0xFF, 0xCC));
        donor.bars.layout = BarLayout::Floating;
        donor.bars.style = BarStyle::Modern;
        donor.bars.accent_border = true;
        donor.bars.pinned_apps = vec!["kitty.desktop".to_owned()];
        donor.effects.bars_opacity = 80;
        donor.effects.compositor_blur = true;
        donor.effects.blur_noise_pct = 5;
        donor.effects.blur_saturation_pct = 120;
        donor.widgets.enabled = vec![WidgetKind::NowPlaying, WidgetKind::Lyrics];
        donor.widgets.margin_x = 18;

        let profile = RiceProfile::from_config(
            &donor,
            ProfileMeta {
                name: "neon-blur".to_owned(),
                ..ProfileMeta::default()
            },
            Some(Palette::default_fixed()),
        );
        let toml_out = profile.to_toml_string().expect("serialize");
        let parsed = RiceProfile::from_toml_str(&toml_out).expect("parse roundtrip");
        assert_eq!(parsed, profile);

        let merged = apply_profile_to_config(&user_cfg, &parsed).expect("apply");
        assert!(merged.validate().is_ok());

        // Aesthetic & [effects] settings applied.
        assert_eq!(merged.general.font_size, 13);
        assert_eq!(merged.palette.profile, PaletteProfile::Neon);
        assert_eq!(merged.bars.layout, BarLayout::Floating);
        assert_eq!(merged.bars.pinned_apps, vec!["kitty.desktop"]);
        assert_eq!(merged.effects, donor.effects);
        assert_eq!(
            merged.widgets.enabled,
            vec![WidgetKind::NowPlaying, WidgetKind::Lyrics]
        );

        // User secrets and host-local paths 100% preserved.
        assert_eq!(merged.ai.api_key, "sk-live-super-secret-key-999");
        assert!((merged.weather.latitude - 40.4168).abs() < 1e-6);
        assert!((merged.weather.longitude - (-3.7038)).abs() < 1e-6);
        assert_eq!(merged.capture.rec_dir, "/home/alice/private-recordings");
        assert_eq!(merged.lyrics.local_dirs, vec!["/home/alice/private-music"]);
        assert_eq!(merged.idle.lock_timeout_secs, 900);
        assert!(merged.system.enabled);
        assert_eq!(
            merged.wallpaper.current,
            "/home/alice/private-walls/secret.png"
        );
    }

    #[cfg(unix)]
    #[test]
    fn save_and_apply_profile_enforce_0600_perms_and_create_backup() {
        use std::os::unix::fs::MetadataExt as _;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "evoker-profile-test-{}-{nanos}",
            std::process::id()
        ));
        let profiles_dir = root.join("profiles");
        let backups_dir = root.join("backups");
        let config_path = root.join("config.toml");

        let user_cfg = sample_sensitive_config();
        user_cfg.save_atomic(&config_path).expect("seed config");

        let mut styled = Config::default();
        styled.effects.bars_opacity = 85;
        let profile = RiceProfile::from_config(
            &styled,
            ProfileMeta {
                name: "glass".to_owned(),
                ..ProfileMeta::default()
            },
            None,
        );
        let saved = save_profile_atomic(&profiles_dir, "glass", &profile).expect("save profile");
        assert_eq!(fs::metadata(&saved).unwrap().mode() & 0o777, 0o600);
        assert_eq!(list_profile_slugs(&profiles_dir), vec!["glass"]);

        let loaded = load_profile(&profiles_dir, "glass").expect("load");
        let (merged, backup) =
            apply_profile_and_save(&config_path, &backups_dir, &user_cfg, &loaded)
                .expect("apply and save");
        assert_eq!(merged.effects.bars_opacity, 85);
        assert_eq!(merged.ai.api_key, "sk-live-super-secret-key-999");

        let bak_path = backup.expect("backup created");
        assert!(bak_path.is_file());
        assert_eq!(fs::metadata(&bak_path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&config_path).unwrap().mode() & 0o777, 0o600);

        delete_profile(&profiles_dir, "glass").expect("delete");
        assert!(list_profile_slugs(&profiles_dir).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn profile_roundtrips_tui_bars_matrix_clock_and_accepts_legacy_profiles() {
        use crate::config::{
            BarAppearanceMode, BarSeparatorStyle, BarVisibilityMode, BarWorkspaceStyle,
            TuiFrameStyle, TuiTitleAlign, TuiTitleCase, TuiTitleStyle,
        };

        let mut donor = Config {
            tui: TuiConfig {
                frame_style: TuiFrameStyle::Double,
                title_style: TuiTitleStyle::Inverted,
                title_align: TuiTitleAlign::Center,
                title_case: TuiTitleCase::Title,
                panel_gap_ch: 2,
            },
            ..Config::default()
        };
        donor.bars.appearance_mode = BarAppearanceMode::Islands;
        donor.bars.separator_style = BarSeparatorStyle::Segments;
        donor.bars.visibility = BarVisibilityMode::OnHover;
        donor.bars.workspace_style = BarWorkspaceStyle::Dots;
        donor.bars.show_meters = true;
        donor.bars.meter_length_ch = 9;
        donor.bars.show_labels = false;
        donor.bars.launcher_label = "ansi".to_owned();
        donor.bars.vertical_padding_px = 6;
        donor.bars.edge_gap_px = 14;
        donor.widgets.enabled = vec![WidgetKind::MatrixClock, WidgetKind::NowPlaying];

        let profile = RiceProfile::from_config(
            &donor,
            ProfileMeta {
                name: "tui-ansi".to_owned(),
                ..ProfileMeta::default()
            },
            None,
        );
        let toml_out = profile.to_toml_string().expect("serialize tui profile");
        let parsed = RiceProfile::from_toml_str(&toml_out).expect("parse tui profile");
        assert_eq!(parsed.tui, donor.tui);
        assert_eq!(parsed.greeter, donor.greeter);
        assert_eq!(parsed.bars, donor.bars);
        assert_eq!(parsed.widgets.enabled, donor.widgets.enabled);

        let merged = apply_profile_to_config(&sample_sensitive_config(), &parsed).expect("apply");
        assert_eq!(merged.tui, donor.tui);
        assert_eq!(merged.greeter, donor.greeter);
        assert_eq!(merged.bars.appearance_mode, BarAppearanceMode::Islands);
        assert_eq!(merged.bars.separator_style, BarSeparatorStyle::Segments);
        assert_eq!(merged.bars.launcher_label, "ansi");
        assert!(merged.widgets.enabled.contains(&WidgetKind::MatrixClock));

        // Legacy profile TOML without `[tui]` or new `[bars]` fields remains 100% compatible.
        let legacy_toml = "[meta]\nname = \"legacy-rice\"\nauthor = \"old\"\ndescription = \"v0.3\"\nevoker_version = \"0.3.0\"\n[bars]\nlayout = \"floating\"\nstyle = \"modern\"\n";
        let legacy = RiceProfile::from_toml_str(legacy_toml).expect("legacy profile must parse");
        assert_eq!(legacy.tui, TuiConfig::default());
        assert_eq!(legacy.greeter, GreeterConfig::default());
        assert_eq!(legacy.media, ProfileMedia::default());
        assert_eq!(legacy.bars.appearance_mode, BarAppearanceMode::Edge);
        assert_eq!(legacy.bars.separator_style, BarSeparatorStyle::Line);
    }
}
