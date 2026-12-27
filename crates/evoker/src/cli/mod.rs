//! Maintenance CLI subcommands: `evoker restart`, `evoker update`, `evoker fixer`, `evoker profile`, and `evoker apps`.

pub mod apps;
pub mod fixer;
mod fixer_checks;
pub mod profile;
pub mod restart;
pub mod update;

pub use self::apps::{APPS_HELP, AppsArgs, parse_apps_args};
pub use self::profile::{PROFILE_HELP, ProfileArgs, parse_profile_args};

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use evoker_core::config::{EvokerPaths, XdgEnv};

pub const RESTART_HELP: &str = "\
Evoker Shell restart helper

USAGE:
    evoker restart [OPTIONS]

OPTIONS:
    --force     Restart Evoker even if niri-shell-switcher marks another shell as active
    -h, --help  Show this help message
";

pub const UPDATE_HELP: &str = "\
Evoker Shell updater (verified GitHub Releases)

USAGE:
    evoker update [OPTIONS]

OPTIONS:
    --check     Check whether a newer release is available without modifying files
    -y, --yes   Apply available update without interactive confirmation
    -h, --help  Show this help message
";

pub const FIXER_HELP: &str = "\
Evoker Shell diagnostics (logs, socket, config, fonts, D-Bus, PAM)

USAGE:
    evoker fixer [OPTIONS]

OPTIONS:
    --json      Emit diagnostics as machine-readable JSON
    -h, --help  Show this help message
";

/// Parsed options for `evoker restart`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RestartArgs {
    pub force: bool,
}

/// Parsed options for `evoker update`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdateArgs {
    pub check_only: bool,
    pub assume_yes: bool,
}

/// Parsed options for `evoker fixer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FixerArgs {
    pub json: bool,
}

/// Snapshot of XDG-relevant environment variables captured once per CLI invocation.
#[derive(Debug, Clone, Default)]
pub struct CliEnv {
    pub home: Option<PathBuf>,
    pub config_home: Option<PathBuf>,
    pub cache_home: Option<PathBuf>,
    pub data_home: Option<PathBuf>,
    pub state_home: Option<PathBuf>,
    pub runtime_dir: Option<PathBuf>,
    pub wayland_display: Option<String>,
    pub niri_socket: Option<String>,
    pub dbus_session: Option<String>,
}

impl CliEnv {
    #[must_use]
    pub fn capture() -> Self {
        let get_path = |key: &str| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let get_str = |key: &str| env::var(key).ok().filter(|v| !v.trim().is_empty());
        Self {
            home: get_path("HOME"),
            config_home: get_path("XDG_CONFIG_HOME"),
            cache_home: get_path("XDG_CACHE_HOME"),
            data_home: get_path("XDG_DATA_HOME"),
            state_home: get_path("XDG_STATE_HOME"),
            runtime_dir: get_path("XDG_RUNTIME_DIR"),
            wayland_display: get_str("WAYLAND_DISPLAY"),
            niri_socket: get_str("NIRI_SOCKET"),
            dbus_session: get_str("DBUS_SESSION_BUS_ADDRESS"),
        }
    }

    #[must_use]
    pub fn resolve_paths(&self) -> Option<EvokerPaths> {
        EvokerPaths::resolve(&XdgEnv {
            home: self.home.as_deref(),
            config_home: self.config_home.as_deref(),
            cache_home: self.cache_home.as_deref(),
            data_home: self.data_home.as_deref(),
            state_home: self.state_home.as_deref(),
            runtime_dir: self.runtime_dir.as_deref(),
        })
        .ok()
    }

    #[must_use]
    pub fn state_base_dir(&self) -> Option<PathBuf> {
        if let Some(ref state) = self.state_home {
            return Some(state.clone());
        }
        self.home.as_ref().map(|h| h.join(".local").join("state"))
    }
}

/// Parses `evoker restart` arguments.
pub fn parse_restart_args(args: &[&str]) -> Result<RestartArgs, String> {
    let mut parsed = RestartArgs::default();
    for &arg in args {
        match arg {
            "--force" => parsed.force = true,
            other => {
                return Err(format!(
                    "unknown option for `evoker restart`: {other} (try `evoker restart --help`)"
                ));
            }
        }
    }
    Ok(parsed)
}

/// Parses `evoker update` arguments.
pub fn parse_update_args(args: &[&str]) -> Result<UpdateArgs, String> {
    let mut parsed = UpdateArgs::default();
    for &arg in args {
        match arg {
            "--check" => parsed.check_only = true,
            "-y" | "--yes" => parsed.assume_yes = true,
            other => {
                return Err(format!(
                    "unknown option for `evoker update`: {other} (try `evoker update --help`)"
                ));
            }
        }
    }
    Ok(parsed)
}

/// Parses `evoker fixer` arguments.
pub fn parse_fixer_args(args: &[&str]) -> Result<FixerArgs, String> {
    let mut parsed = FixerArgs::default();
    for &arg in args {
        match arg {
            "--json" => parsed.json = true,
            other => {
                return Err(format!(
                    "unknown option for `evoker fixer`: {other} (try `evoker fixer --help`)"
                ));
            }
        }
    }
    Ok(parsed)
}

/// Checks whether `path` is a regular file with any execute bit set.
#[must_use]
pub fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

/// Finds an executable binary in `PATH` (or `$HOME/.local/bin` fallback when `home` is provided).
#[must_use]
pub fn find_executable(name: &str, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(path_os) = env::var_os("PATH") {
        for dir in env::split_paths(&path_os) {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    if let Some(home_dir) = home {
        let local_bin = home_dir.join(".local").join("bin").join(name);
        if is_executable_file(&local_bin) {
            return Some(local_bin);
        }
    }
    None
}

/// Parses `ACTIVE_SHELL=<name>` from `niri-shell-switcher`'s `active.state` file contents.
#[must_use]
pub fn parse_switcher_active_state(contents: &str) -> Option<String> {
    for line in contents.lines() {
        if let Some(val) = line.trim().strip_prefix("ACTIVE_SHELL=") {
            let trimmed = val.trim();
            if is_valid_shell_name(trimmed) {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Parses a single-line shell name from `niri-shell-switcher`'s persistent `current` file.
#[must_use]
pub fn parse_switcher_current_file(contents: &str) -> Option<String> {
    let first = contents.lines().next()?.trim();
    if is_valid_shell_name(first) {
        Some(first.to_owned())
    } else {
        None
    }
}

fn is_valid_shell_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Reads the shell currently marked active by `niri-shell-switcher` (runtime first, then state).
#[must_use]
pub fn detect_switcher_active_shell(
    runtime_dir: Option<&Path>,
    state_base_dir: Option<&Path>,
    home: Option<&Path>,
) -> Option<String> {
    if let Some(rt) = runtime_dir {
        let active_state = rt.join("niri-shell-switcher").join("active.state");
        if let Ok(raw) = fs::read_to_string(&active_state)
            && let Some(shell) = parse_switcher_active_state(&raw)
        {
            return Some(shell);
        }
    }

    let state_candidates = [
        state_base_dir.map(|d| d.join("niri-shell-switcher").join("current")),
        home.map(|h| {
            h.join(".local")
                .join("state")
                .join("niri-shell-switcher")
                .join("current")
        }),
    ];
    for candidate in state_candidates.into_iter().flatten() {
        if let Ok(raw) = fs::read_to_string(&candidate)
            && let Some(shell) = parse_switcher_current_file(&raw)
        {
            return Some(shell);
        }
    }

    None
}
