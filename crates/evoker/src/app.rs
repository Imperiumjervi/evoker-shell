//! Daemon event loop: `calloop` + Wayland source + `SIGINT`/`SIGTERM` via signalfd.

use std::env;
use std::io;
use std::path::PathBuf;

use calloop::{
    EventLoop,
    signals::{Signal, Signals},
};
use evoker_core::{
    config::{Config, ConfigError, expand_tilde, resolve_config_dir},
    palette::Palette,
};
use smithay_client_toolkit::reexports::{
    calloop_wayland_source::WaylandSource,
    client::{Connection, globals::registry_queue_init},
};

use crate::render::{FontError, TextEngine};
use crate::wayland::{WaylandError, WaylandState};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Font(#[from] FontError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Wayland(#[from] WaylandError),
    #[error("event loop error: {0}")]
    Loop(String),
}

fn loop_err(e: impl std::fmt::Display) -> AppError {
    AppError::Loop(e.to_string())
}

fn load_startup_font_settings() -> Result<(PathBuf, f32), AppError> {
    let home = env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let xdg_config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);

    let cfg = match resolve_config_dir(xdg_config.as_deref(), home.as_deref()) {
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

    let primary_path = expand_tilde(&cfg.general.font_primary, home.as_deref())?;
    Ok((primary_path, f32::from(cfg.general.font_size)))
}

/// Runs the daemon until a signal or compositor close; resources are released in order.
pub fn run(stderr: &mut dyn io::Write) -> Result<(), AppError> {
    // Initialize text engine before opening any Wayland connection or surfaces so
    // missing fonts fail cleanly upfront.
    let (primary_font, font_size) = load_startup_font_settings()?;
    let text_engine = TextEngine::load(&primary_font, font_size, stderr)?;

    if env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
        return Err(WaylandError::NoDisplay.into());
    }
    let conn = Connection::connect_to_env().map_err(|e| WaylandError::Connect(e.to_string()))?;
    let (globals, event_queue) =
        registry_queue_init(&conn).map_err(|e| WaylandError::Global(e.to_string()))?;
    let qh = event_queue.handle();
    let mut state = WaylandState::new(&globals, &qh, text_engine, Palette::default())?;

    let mut event_loop: EventLoop<WaylandState> = EventLoop::try_new().map_err(loop_err)?;
    let handle = event_loop.handle();
    WaylandSource::new(conn.clone(), event_queue)
        .insert(handle.clone())
        .map_err(loop_err)?;

    let signals = Signals::new(&[Signal::SIGINT, Signal::SIGTERM]).map_err(loop_err)?;
    handle
        .insert_source(signals, |_event, _, state| state.request_exit())
        .map_err(loop_err)?;

    let stop = event_loop.get_signal();
    let mut failure: Option<WaylandError> = None;
    event_loop
        .run(None, &mut state, |state| {
            if let Err(e) = state.draw_if_dirty() {
                failure = Some(e);
                state.request_exit();
            }
            if state.should_exit() {
                stop.stop();
            }
        })
        .map_err(loop_err)?;

    // Orderly teardown: destroy all output surfaces and wl_shm pools, then flush requests.
    state.shutdown();
    drop(state);
    drop(event_loop);
    let _ = conn.flush();

    match failure {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}
