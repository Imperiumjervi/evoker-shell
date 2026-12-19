//! Daemon event loop: `calloop` + Wayland source + `SIGINT`/`SIGTERM` via signalfd.

use std::env;

use calloop::{
    EventLoop,
    signals::{Signal, Signals},
};
use smithay_client_toolkit::reexports::{
    calloop_wayland_source::WaylandSource,
    client::{Connection, globals::registry_queue_init},
};

use crate::wayland::{WaylandError, WaylandState};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error(transparent)]
    Wayland(#[from] WaylandError),
    #[error("event loop error: {0}")]
    Loop(String),
}

fn loop_err(e: impl std::fmt::Display) -> AppError {
    AppError::Loop(e.to_string())
}

/// Runs the daemon until a signal or compositor close; resources are released in order.
pub fn run() -> Result<(), AppError> {
    if env::var_os("WAYLAND_DISPLAY").is_none_or(|v| v.is_empty()) {
        return Err(WaylandError::NoDisplay.into());
    }
    let conn = Connection::connect_to_env().map_err(|e| WaylandError::Connect(e.to_string()))?;
    let (globals, event_queue) =
        registry_queue_init(&conn).map_err(|e| WaylandError::Global(e.to_string()))?;
    let qh = event_queue.handle();
    let mut state = WaylandState::new(&globals, &qh)?;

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

    // Orderly teardown: destroy layer surface and wl_shm pool, then flush requests.
    drop(state);
    drop(event_loop);
    let _ = conn.flush();

    match failure {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}
