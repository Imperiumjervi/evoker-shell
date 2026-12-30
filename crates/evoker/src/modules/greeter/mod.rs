//! Fullscreen TUI startup greeter (`evoker:greeter`): procedural edge-connected maze,
//! Pac-Man / Snake / Minimal modes, `/etc/os-release` distro reader, and `wl_shm` CPU renderer.

pub mod maze;
pub mod render;
#[cfg(test)]
mod tests;

use std::fs;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use evoker_core::config::{GreeterConfig, GreeterStyle};

pub use self::maze::GreeterMaze;
pub use self::render::draw_greeter;

/// Duration of the corridor reveal intro phase in milliseconds.
pub const INTRO_MAZE_MS: u64 = 520;
/// Duration of the welcome card fade-in phase in milliseconds.
pub const INTRO_CARD_MS: u64 = 320;
/// Intro animation refresh cadence (~30 FPS) before switching to `config.fps`.
pub const INTRO_FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// Runtime info snapshot displayed in the central greeter card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GreeterInfo {
    pub username: String,
    pub distro: String,
    pub date_time: String,
    pub battery: Option<String>,
    pub power_profile: Option<String>,
    pub version: &'static str,
    pub rss_mib: Option<u32>,
}

/// Normalizes a battery label so it always carries a single `BAT ` prefix (never `BAT BAT`).
#[must_use]
pub fn format_greeter_battery(raw: &str) -> String {
    let mut rest = raw.trim();
    loop {
        let trimmed = rest.trim_start();
        if trimmed.len() >= 3
            && trimmed[..3].eq_ignore_ascii_case("bat")
            && trimmed
                .as_bytes()
                .get(3)
                .is_none_or(|b| b.is_ascii_whitespace())
        {
            rest = trimmed[3..].trim_start();
        } else {
            break;
        }
    }
    if rest.is_empty() {
        String::new()
    } else {
        format!("BAT {rest}")
    }
}

impl GreeterInfo {
    #[must_use]
    pub fn format_status_line(&self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(3);
        if !self.date_time.trim().is_empty() {
            parts.push(self.date_time.trim().to_owned());
        }
        if let Some(ref bat) = self.battery {
            let normalized = format_greeter_battery(bat);
            if !normalized.is_empty() {
                parts.push(normalized);
            }
        }
        if let Some(ref prof) = self.power_profile
            && !prof.trim().is_empty()
        {
            parts.push(prof.trim().to_owned());
        }
        parts.join(" · ")
    }

    #[must_use]
    pub fn format_system_line(&self) -> String {
        match self.rss_mib {
            Some(mib) => format!("niri · evoker v{} · {mib} MiB RSS", self.version),
            None => format!("niri · evoker v{}", self.version),
        }
    }
}

/// Live state machine for an active `evoker:greeter` overlay instance.
#[derive(Debug, Clone)]
pub struct GreeterState {
    pub config: GreeterConfig,
    pub maze: GreeterMaze,
    pub started_at: Instant,
    pub last_sim_tick: Instant,
    intro_settled: bool,
}

impl GreeterState {
    #[must_use]
    pub fn new(config: GreeterConfig, view_w: u32, view_h: u32, now: Instant) -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x5eed_cafe, |d| d.as_nanos() as u64)
            ^ u64::from(std::process::id());
        Self::with_seed(config, view_w, view_h, now, seed)
    }

    #[must_use]
    pub fn with_seed(
        config: GreeterConfig,
        view_w: u32,
        view_h: u32,
        now: Instant,
        seed: u64,
    ) -> Self {
        let maze = GreeterMaze::new(view_w, view_h, config.density, seed);
        Self {
            config,
            maze,
            started_at: now,
            last_sim_tick: now,
            intro_settled: false,
        }
    }

    /// Rebuilds the maze layout when the Wayland surface logical dimensions change.
    pub fn resize(&mut self, view_w: u32, view_h: u32, now: Instant) {
        if self.maze.view_w == view_w && self.maze.view_h == view_h {
            return;
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x5eed_cafe, |d| d.as_nanos() as u64)
            ^ u64::from(view_w)
            ^ (u64::from(view_h) << 16);
        self.maze = GreeterMaze::new(view_w, view_h, self.config.density, seed);
        self.last_sim_tick = now;
    }

    /// Returns `true` while the intro reveal animation is still in progress.
    #[must_use]
    pub fn is_intro_active(&self, now: Instant) -> bool {
        let elapsed_ms = now.saturating_duration_since(self.started_at).as_millis() as u64;
        elapsed_ms < INTRO_MAZE_MS + INTRO_CARD_MS
    }

    /// Target interval until the next animation frame (`None` when `minimal` intro has finished).
    #[must_use]
    pub fn next_tick_interval(&self, now: Instant) -> Option<Duration> {
        if self.is_intro_active(now) {
            return Some(INTRO_FRAME_INTERVAL);
        }
        if self.config.style == GreeterStyle::Minimal {
            return None;
        }
        let fps = u64::from(self.config.fps.max(4));
        Some(Duration::from_millis((1000 / fps).max(40)))
    }

    /// Advances the intro or simulation state and returns `true` if a redraw is needed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.is_intro_active(now) {
            return true;
        }
        if !self.intro_settled {
            self.intro_settled = true;
            return true;
        }
        if self.config.style == GreeterStyle::Minimal {
            return false;
        }
        let fps = u64::from(self.config.fps.max(4));
        let interval = Duration::from_millis((1000 / fps).max(40));
        if now.saturating_duration_since(self.last_sim_tick) >= interval {
            self.maze.step(self.config.style, self.config.fps);
            self.last_sim_tick = now;
            return true;
        }
        false
    }
}

/// Parses `PRETTY_NAME` (falling back to `NAME`) from `/etc/os-release` contents.
#[must_use]
pub fn parse_os_release(content: &str) -> Option<String> {
    let mut pretty: Option<String> = None;
    let mut name: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
            if let Some(clean) = unquote_os_release_value(val) {
                pretty = Some(clean);
            }
        } else if let Some(val) = line.strip_prefix("NAME=")
            && let Some(clean) = unquote_os_release_value(val)
        {
            name = Some(clean);
        }
    }

    pretty.or(name)
}

fn unquote_os_release_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let unquoted = if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut out = String::with_capacity(unquoted.len());
    let mut chars = unquoted.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(ch);
        }
    }
    let final_str = out.trim();
    if final_str.is_empty() {
        None
    } else {
        Some(final_str.to_owned())
    }
}

/// Reads the Linux distribution name directly from `/etc/os-release` (no external subprocesses).
#[must_use]
pub fn read_distro_name() -> String {
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(content) = fs::read_to_string(path)
            && let Some(name) = parse_os_release(&content)
        {
            return name;
        }
    }
    "Linux".to_owned()
}

/// Reads the current process resident set size (MiB) from `/proc/self/statm` (zero subprocesses).
#[must_use]
pub fn read_self_rss_mib() -> Option<u32> {
    let content = fs::read_to_string("/proc/self/statm").ok()?;
    let rss_pages: u64 = content.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: `sysconf(_SC_PAGESIZE)` has no preconditions and returns the OS page size.
    #[allow(unsafe_code)]
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page_bytes = u64::try_from(page_size).ok()?;
    let mib = (rss_pages.saturating_mul(page_bytes)) / (1024 * 1024);
    u32::try_from(mib).ok()
}
