//! Daemon event loop: `calloop` + Wayland source + Unix IPC + `SIGINT`/`SIGTERM` via signalfd.

use std::env;
use std::io;
use std::path::PathBuf;

use calloop::{
    EventLoop,
    signals::{Signal, Signals},
};
use evoker_core::{
    ShellState,
    config::{
        Config, ConfigError, EvokerPaths, PaletteMode, XdgEnv, expand_tilde, resolve_config_dir,
    },
    palette::Palette,
};
use smithay_client_toolkit::reexports::{
    calloop_wayland_source::WaylandSource,
    client::{Connection, globals::registry_queue_init},
};

use crate::ipc_server::{IpcServer, IpcServerError};
use crate::modules::wallpaper::{
    extract_palette_from_decoded_with_options, resolve_initial_wallpaper,
};
use crate::render::{FontError, TextEngine};
use crate::wayland::{StartupContext, WaylandError, WaylandState};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Font(#[from] FontError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Ipc(#[from] IpcServerError),
    #[error(transparent)]
    Wayland(#[from] WaylandError),
    #[error("event loop error: {0}")]
    Loop(String),
}

fn loop_err(e: impl std::fmt::Display) -> AppError {
    AppError::Loop(e.to_string())
}

struct EnvSnapshot {
    home: Option<PathBuf>,
    config_home: Option<PathBuf>,
    cache_home: Option<PathBuf>,
    data_home: Option<PathBuf>,
    state_home: Option<PathBuf>,
    runtime_dir: Option<PathBuf>,
}

impl EnvSnapshot {
    fn capture() -> Self {
        let get = |key: &str| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Self {
            home: get("HOME"),
            config_home: get("XDG_CONFIG_HOME"),
            cache_home: get("XDG_CACHE_HOME"),
            data_home: get("XDG_DATA_HOME"),
            state_home: get("XDG_STATE_HOME"),
            runtime_dir: get("XDG_RUNTIME_DIR"),
        }
    }

    fn resolve_paths(&self) -> Option<EvokerPaths> {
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
}

fn load_startup_config(env_snap: &EnvSnapshot) -> Result<Config, AppError> {
    let cfg = match resolve_config_dir(env_snap.config_home.as_deref(), env_snap.home.as_deref()) {
        Ok(dir) => {
            let config_path = dir.join("config.toml");
            if config_path.is_file() {
                Config::from_file(&config_path)?
            } else {
                Config::default()
            }
        }
        Err(_) => Config::default(),
    };
    Ok(cfg)
}

/// Runs the daemon until `Quit`, a signal, or compositor close; resources are released in order.
pub fn run(stderr: &mut dyn io::Write) -> Result<(), AppError> {
    let env_snap = EnvSnapshot::capture();
    let paths = env_snap.resolve_paths();
    let mut cfg = load_startup_config(&env_snap)?;
    let _ = evoker_core::i18n::set_language(cfg.general.language);

    // Initialize text engine before opening any Wayland connection or surfaces so
    // missing fonts fail cleanly upfront.
    let primary_font = expand_tilde(&cfg.general.font_primary, env_snap.home.as_deref())?;
    let font_size = f32::from(cfg.general.font_size);
    let text_engine = TextEngine::load(&primary_font, font_size, stderr)?;

    if env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
        return Err(WaylandError::NoDisplay.into());
    }

    // Bind `$XDG_RUNTIME_DIR/evoker/ipc.sock` (`0700` dir, `0600` socket + `pid`), aborting
    // cleanly if another live daemon already responds on the socket.
    let ipc_server = IpcServer::bind_in_xdg(env_snap.runtime_dir.as_deref())?;

    let shell_state = match paths.as_ref() {
        Some(resolved_paths) => match ShellState::load(resolved_paths) {
            Ok(loaded) => loaded,
            Err(err) => {
                let _ = writeln!(
                    stderr,
                    "{}: warning: ignoring invalid state.toml (`{}`): {err}",
                    evoker_core::APP_ID,
                    resolved_paths.state_file().display()
                );
                ShellState::default()
            }
        },
        None => ShellState::default(),
    };

    let initial_palette_scheme_override = shell_state.palette_scheme;
    if let Some(scheme_override) = initial_palette_scheme_override {
        cfg.palette.scheme = scheme_override;
    }
    let initial_night_light_enabled_override = shell_state.night_light_enabled;
    if let Some(enabled_override) = initial_night_light_enabled_override {
        cfg.night_light.enabled = enabled_override;
    }
    let initial_night_light_temp_override = shell_state.night_light_temp;
    if let Some(temp_override) = initial_night_light_temp_override {
        cfg.night_light.temperature = temp_override.clamp(
            evoker_core::config::NIGHT_LIGHT_TEMP_MIN_K,
            evoker_core::config::NIGHT_LIGHT_TEMP_MAX_K,
        );
    }
    let initial_palette_profile_override = shell_state.palette_profile;
    if let Some(profile_override) = initial_palette_profile_override {
        cfg.palette.profile = profile_override;
    }

    let initial_wallpaper =
        resolve_initial_wallpaper(&cfg, &shell_state, env_snap.home.as_deref(), stderr);
    let initial_palette = match cfg.palette.mode {
        PaletteMode::Fixed => {
            Palette::fixed_for_options(cfg.palette.fixed, cfg.palette.scheme, cfg.palette.profile)
        }
        PaletteMode::Auto => match initial_wallpaper.as_ref() {
            Some((_, decoded)) => extract_palette_from_decoded_with_options(
                decoded,
                cfg.palette.scheme,
                cfg.palette.profile,
            )
            .unwrap_or_else(|_| {
                Palette::fallback_accessible_for_options(cfg.palette.scheme, cfg.palette.profile)
            }),
            None => {
                Palette::fallback_accessible_for_options(cfg.palette.scheme, cfg.palette.profile)
            }
        },
    }
    .with_accent_override(cfg.palette.accent);

    let conn = Connection::connect_to_env().map_err(|e| WaylandError::Connect(e.to_string()))?;
    let (globals, event_queue) =
        registry_queue_init(&conn).map_err(|e| WaylandError::Global(e.to_string()))?;
    let qh = event_queue.handle();
    let mut state = WaylandState::new(
        &globals,
        &qh,
        StartupContext {
            text_engine,
            config: cfg,
            paths,
            home_dir: env_snap.home,
            initial_wallpaper,
            initial_dnd: shell_state.dnd,
            initial_palette_scheme_override,
            initial_night_light_enabled_override,
            initial_night_light_temp_override,
            initial_palette_profile_override,
            initial_favorite_wallpapers: shell_state.favorite_wallpapers,
            palette: initial_palette,
        },
    )?;

    let mut event_loop: EventLoop<'static, WaylandState> =
        EventLoop::try_new().map_err(loop_err)?;
    let handle = event_loop.handle();
    state.set_loop_handle(handle.clone());
    state.start_sources();

    WaylandSource::new(conn.clone(), event_queue)
        .insert(handle.clone())
        .map_err(loop_err)?;

    let signals = Signals::new(&[Signal::SIGINT, Signal::SIGTERM]).map_err(loop_err)?;
    handle
        .insert_source(signals, |_event, _, state| state.request_exit())
        .map_err(loop_err)?;

    let mut ipc_guard = ipc_server.register(&handle, |state, req| {
        let mut err_out = io::stderr();
        state.handle_ipc_request(req, &mut err_out)
    })?;

    let stop = event_loop.get_signal();
    let mut failure: Option<WaylandError> = None;
    event_loop
        .run(None, &mut state, |state| {
            if let Err(e) = state.draw_if_dirty(stderr) {
                failure = Some(e);
                state.request_exit();
            }
            let _ = conn.flush();
            if state.should_exit() {
                stop.stop();
            }
        })
        .map_err(loop_err)?;

    // Orderly teardown: remove `ipc.sock` + `pid`, destroy all output surfaces/timers/pools,
    // and restore any backed-up shared/GUI app configs so no Evoker theme leaks after exit.
    ipc_guard.shutdown(&handle);
    state.shutdown();
    crate::modules::themed_apps::suspend_session_apps_default();
    drop(ipc_guard);
    drop(state);
    drop(event_loop);
    let _ = conn.flush();

    match failure {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}
