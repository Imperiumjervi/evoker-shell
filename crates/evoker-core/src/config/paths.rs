//! XDG directory resolution and `~` expansion for Evoker Shell.

use super::*;

/// Pure input parameters for XDG directory resolution (avoids touching process env vars).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XdgEnv<'a> {
    pub home: Option<&'a Path>,
    pub config_home: Option<&'a Path>,
    pub cache_home: Option<&'a Path>,
    pub data_home: Option<&'a Path>,
    pub state_home: Option<&'a Path>,
    pub runtime_dir: Option<&'a Path>,
}

/// Resolved Evoker-scoped XDG directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvokerPaths {
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub runtime_dir: Option<PathBuf>,
}

impl EvokerPaths {
    /// Resolves all Evoker XDG directories purely from explicit `XdgEnv` parameters.
    ///
    /// `runtime_dir` is `Some(...)` when `env.runtime_dir` is provided and non-empty,
    /// and `None` otherwise (per XDG spec, runtime has no `$HOME` fallback).
    pub fn resolve(env: &XdgEnv<'_>) -> Result<Self, ConfigError> {
        Ok(Self {
            config_dir: resolve_config_dir(env.config_home, env.home)?,
            cache_dir: resolve_cache_dir(env.cache_home, env.home)?,
            data_dir: resolve_data_dir(env.data_home, env.home)?,
            state_dir: resolve_state_dir(env.state_home, env.home)?,
            runtime_dir: resolve_runtime_dir(env.runtime_dir).ok(),
        })
    }

    /// `$XDG_CONFIG_HOME/evoker/config.toml`
    #[must_use]
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// `$XDG_CONFIG_HOME/evoker/swayidle.conf`
    #[must_use]
    pub fn swayidle_config_file(&self) -> PathBuf {
        self.config_dir.join("swayidle.conf")
    }

    /// `$XDG_CONFIG_HOME/evoker/niri-effects.kdl`
    #[must_use]
    pub fn niri_effects_file(&self) -> PathBuf {
        self.config_dir.join("niri-effects.kdl")
    }

    /// `$XDG_CONFIG_HOME/evoker/profiles`
    #[must_use]
    pub fn profiles_dir(&self) -> PathBuf {
        self.config_dir.join("profiles")
    }

    /// `$XDG_CONFIG_HOME/evoker/backups`
    #[must_use]
    pub fn backups_dir(&self) -> PathBuf {
        self.config_dir.join("backups")
    }

    /// `$XDG_CACHE_HOME/evoker/thumbs`
    #[must_use]
    pub fn thumbs_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs")
    }

    /// `$XDG_CACHE_HOME/evoker/http`
    #[must_use]
    pub fn http_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("http")
    }

    /// `$XDG_STATE_HOME/evoker/crash.log`
    #[must_use]
    pub fn crash_log(&self) -> PathBuf {
        self.state_dir.join(CRASH_LOG_FILENAME)
    }

    /// `$XDG_STATE_HOME/evoker/state.toml`
    #[must_use]
    pub fn state_file(&self) -> PathBuf {
        self.state_dir.join("state.toml")
    }

    /// `$XDG_STATE_HOME/evoker/widgets-notes.json`
    #[must_use]
    pub fn widgets_notes_file(&self) -> PathBuf {
        self.state_dir.join("widgets-notes.json")
    }

    /// `$XDG_STATE_HOME/evoker/widgets-layout.json`
    #[must_use]
    pub fn widgets_layout_file(&self) -> PathBuf {
        self.state_dir.join("widgets-layout.json")
    }

    /// `$XDG_RUNTIME_DIR/evoker/ipc.sock`, when runtime dir is available.
    #[must_use]
    pub fn ipc_socket(&self) -> Option<PathBuf> {
        self.runtime_dir.as_ref().map(|dir| dir.join("ipc.sock"))
    }

    /// `$XDG_RUNTIME_DIR/evoker/pid`, when runtime dir is available.
    #[must_use]
    pub fn pid_file(&self) -> Option<PathBuf> {
        self.runtime_dir.as_ref().map(|dir| dir.join("pid"))
    }

    /// `$XDG_RUNTIME_DIR/evoker/swayidle.pid`, when runtime dir is available.
    #[must_use]
    pub fn swayidle_pid_file(&self) -> Option<PathBuf> {
        self.runtime_dir
            .as_ref()
            .map(|dir| dir.join("swayidle.pid"))
    }
}

/// Pure resolver for `$XDG_CONFIG_HOME/evoker` (fallback `$HOME/.config/evoker`).
pub fn resolve_config_dir(
    xdg_config_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("config", xdg_config_home, home, &[".config"])
}

/// Pure resolver for `$XDG_CACHE_HOME/evoker` (fallback `$HOME/.cache/evoker`).
pub fn resolve_cache_dir(
    xdg_cache_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("cache", xdg_cache_home, home, &[".cache"])
}

/// Pure resolver for `$XDG_DATA_HOME/evoker` (fallback `$HOME/.local/share/evoker`).
pub fn resolve_data_dir(
    xdg_data_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("data", xdg_data_home, home, &[".local", "share"])
}

/// Pure resolver for `$XDG_STATE_HOME/evoker` (fallback `$HOME/.local/state/evoker`).
pub fn resolve_state_dir(
    xdg_state_home: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    resolve_xdg_with_home_fallback("state", xdg_state_home, home, &[".local", "state"])
}

/// Pure resolver for `$XDG_RUNTIME_DIR/evoker` (no `$HOME` fallback per XDG spec).
pub fn resolve_runtime_dir(xdg_runtime_dir: Option<&Path>) -> Result<PathBuf, ConfigError> {
    let base = non_empty_path(xdg_runtime_dir).ok_or(ConfigError::MissingRuntimeDir)?;
    Ok(base.join(APP_ID))
}

/// Safely expands `~` and `~/...` against an explicit `home` directory without mutating env vars.
pub fn expand_tilde(raw: &str, home: Option<&Path>) -> Result<PathBuf, ConfigError> {
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(ConfigError::InvalidField {
            field: "path",
            reason: "path must be non-empty and must not contain NUL bytes",
        });
    }

    if raw == "~" {
        let home_dir = non_empty_path(home).ok_or_else(|| ConfigError::MissingHomeDir {
            input: raw.to_owned(),
        })?;
        return Ok(home_dir.to_path_buf());
    }

    if let Some(rest) = raw.strip_prefix("~/") {
        if rest.starts_with('/') {
            return Err(ConfigError::InvalidField {
                field: "path",
                reason: "tilde path must not start with `~//`",
            });
        }
        let home_dir = non_empty_path(home).ok_or_else(|| ConfigError::MissingHomeDir {
            input: raw.to_owned(),
        })?;
        return Ok(home_dir.join(rest));
    }

    if raw.starts_with('~') {
        return Err(ConfigError::UnsupportedTildeUser {
            input: raw.to_owned(),
        });
    }

    Ok(PathBuf::from(raw))
}

fn non_empty_path(path: Option<&Path>) -> Option<&Path> {
    path.filter(|p| !p.as_os_str().is_empty())
}

fn resolve_xdg_with_home_fallback(
    kind: &'static str,
    xdg_var: Option<&Path>,
    home: Option<&Path>,
    fallback_segments: &[&str],
) -> Result<PathBuf, ConfigError> {
    if let Some(base) = non_empty_path(xdg_var) {
        return Ok(base.join(APP_ID));
    }

    let home_dir = non_empty_path(home).ok_or(ConfigError::MissingBaseDir { kind })?;
    let mut path = home_dir.to_path_buf();
    for segment in fallback_segments {
        path.push(segment);
    }
    path.push(APP_ID);
    Ok(path)
}
