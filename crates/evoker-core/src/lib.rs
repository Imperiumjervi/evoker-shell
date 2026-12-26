//! Core pure-Rust types and utilities for Evoker Shell.
//!
//! This crate intentionally has no Wayland or GUI dependencies so all logic
//! remains testable in headless environments.

pub mod calendar;
pub mod config;
pub mod i18n;
pub mod ipc;
pub mod lrc;
pub mod palette;
pub mod state;
pub mod theme;

pub use state::{ShellState, StateError, write_atomic_0600};

/// Technical identifier used for XDG directories, sockets, and namespaces.
pub const APP_ID: &str = "evoker";

/// Human-readable project name.
pub const APP_NAME: &str = "Evoker Shell";

/// Filename used for crash diagnostics inside `$XDG_STATE_HOME/evoker/`.
pub const CRASH_LOG_FILENAME: &str = "crash.log";

/// Builds a Wayland layer-shell namespace scoped to Evoker (e.g. `evoker:wallpaper`).
#[must_use]
pub fn namespace(surface: &str) -> String {
    format!("{APP_ID}:{surface}")
}

#[cfg(test)]
mod tests {
    use super::{APP_ID, APP_NAME, CRASH_LOG_FILENAME, namespace};

    #[test]
    fn identity_constants_match_evoker_contract() {
        assert_eq!(APP_ID, "evoker");
        assert_eq!(APP_NAME, "Evoker Shell");
        assert_eq!(CRASH_LOG_FILENAME, "crash.log");
    }

    #[test]
    fn namespace_prefixes_surface_with_app_id() {
        assert_eq!(namespace("wallpaper"), "evoker:wallpaper");
        assert_eq!(namespace("bar-top"), "evoker:bar-top");
    }
}
