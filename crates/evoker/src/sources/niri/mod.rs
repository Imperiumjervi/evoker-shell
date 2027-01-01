//! `niri` IPC `EventStream` source: pure state machine (`NiriState`), line framing, backoff,
//! and connection bookkeeping (`NiriLink`). The `calloop` wiring lives in `WaylandState`.

use evoker_core::config::LivePauseMode;
use serde::Deserialize;
use serde_json::Value;

/// Maximum accepted size of a single JSON line from `niri` (256 KiB).
pub const MAX_LINE_BYTES: usize = 256 * 1024;

pub(super) const BACKOFF_STEPS_MS: [u64; 4] = [500, 1_000, 2_000, 5_000];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Workspace {
    id: u64,
    #[serde(default)]
    idx: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    is_urgent: bool,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    is_focused: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct WindowLayout {
    #[serde(default)]
    tile_size: Option<[f64; 2]>,
    #[serde(default)]
    window_size: Option<[i32; 2]>,
}

impl Eq for WindowLayout {}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Window {
    id: u64,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    workspace_id: Option<u64>,
    #[serde(default)]
    is_focused: bool,
    #[serde(default)]
    is_floating: bool,
    #[serde(default)]
    is_urgent: bool,
    #[serde(default)]
    layout: Option<WindowLayout>,
}

#[derive(Deserialize)]
struct WorkspacesChanged {
    workspaces: Vec<Workspace>,
}

#[derive(Deserialize)]
struct WindowsChanged {
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct WorkspaceActivated {
    id: u64,
    #[serde(default)]
    focused: bool,
}

#[derive(Deserialize)]
struct WorkspaceUrgencyChanged {
    id: u64,
    #[serde(default)]
    urgent: bool,
}

#[derive(Deserialize)]
struct WindowOpenedOrChanged {
    window: Window,
}

#[derive(Deserialize)]
struct WindowClosed {
    id: u64,
}

#[derive(Deserialize)]
struct WindowFocusChanged {
    #[serde(default)]
    id: Option<u64>,
}

#[derive(Deserialize)]
struct WindowUrgencyChanged {
    id: u64,
    #[serde(default)]
    urgent: bool,
}

#[derive(Deserialize)]
struct WindowLayoutsChanged {
    changes: Vec<(u64, WindowLayout)>,
}

#[derive(Deserialize)]
struct OverviewOpenedOrClosed {
    #[serde(default)]
    is_open: bool,
}

/// Workspace cell data for one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceView {
    pub id: u64,
    pub label: String,
    pub name: Option<String>,
    pub active: bool,
    pub focused: bool,
    pub urgent: bool,
}

/// Readable compact app label (e.g. `alacritty`, `firefox`, `ghostty`) for a window of the active workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppView {
    pub id: u64,
    pub label: String,
    pub focused: bool,
    pub urgent: bool,
}

/// Maximum Unicode scalar characters rendered for a window name on `bar-top`.
const APP_LABEL_MAX_CHARS: usize = 14;

/// Clean readable app name from `app_id` (stripping reverse-DNS prefix), falling back to `title`, then `"app"`.
#[must_use]
pub fn compact_label(app_id: Option<&str>, title: Option<&str>) -> String {
    let from_app_id = app_id.and_then(|id| {
        let trimmed = id.trim().strip_suffix(".desktop").unwrap_or(id.trim());
        let last = trimmed.rsplit('.').next().unwrap_or(trimmed);
        clean_app_name(last).or_else(|| clean_app_name(trimmed))
    });
    from_app_id
        .or_else(|| title.and_then(clean_app_name))
        .unwrap_or_else(|| "app".to_owned())
}

fn clean_app_name(raw: &str) -> Option<String> {
    let candidate = raw
        .split_whitespace()
        .find(|part| part.chars().any(char::is_alphanumeric))?;
    let cleaned: String = candidate
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+'))
        .flat_map(char::to_lowercase)
        .collect();
    let trimmed = cleaned.trim_matches(|c| matches!(c, '-' | '_'));
    if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
        return None;
    }
    let count = trimmed.chars().count();
    if count <= APP_LABEL_MAX_CHARS {
        Some(trimmed.to_owned())
    } else {
        let mut short: String = trimmed
            .chars()
            .take(APP_LABEL_MAX_CHARS.saturating_sub(1))
            .collect();
        short.push('…');
        Some(short)
    }
}

/// Pure `niri` workspace/window model, updated from `EventStream` JSON lines.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct NiriState {
    workspaces: Vec<Workspace>,
    windows: Vec<Window>,
    overview_open: bool,
}

impl NiriState {
    /// Applies one JSON line. Unknown events are ignored; returns whether state changed
    /// without cloning `workspaces` or `windows`.
    ///
    /// # Errors
    /// Returns the JSON error for malformed lines (state is left untouched).
    pub fn apply_line(&mut self, line: &str) -> Result<bool, serde_json::Error> {
        let value: Value = serde_json::from_str(line)?;
        let Some((key, payload)) = value.as_object().and_then(|o| o.iter().next()) else {
            return Ok(false);
        };
        Ok(self.apply_event(key, payload))
    }

    fn apply_event(&mut self, key: &str, payload: &Value) -> bool {
        match key {
            "WorkspacesChanged" => {
                if let Ok(p) = WorkspacesChanged::deserialize(payload)
                    && self.workspaces != p.workspaces
                {
                    self.workspaces = p.workspaces;
                    return true;
                }
                false
            }
            "WindowsChanged" => {
                if let Ok(p) = WindowsChanged::deserialize(payload)
                    && self.windows != p.windows
                {
                    self.windows = p.windows;
                    return true;
                }
                false
            }
            "WorkspaceActivated" => {
                if let Ok(p) = WorkspaceActivated::deserialize(payload) {
                    return self.activate_workspace(p.id, p.focused);
                }
                false
            }
            // Windows are resolved by `workspace_id`; nothing to store.
            "WorkspaceActiveWindowChanged" => false,
            "WorkspaceUrgencyChanged" => {
                if let Ok(p) = WorkspaceUrgencyChanged::deserialize(payload)
                    && let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == p.id)
                    && ws.is_urgent != p.urgent
                {
                    ws.is_urgent = p.urgent;
                    return true;
                }
                false
            }
            "WindowOpenedOrChanged" => {
                if let Ok(p) = WindowOpenedOrChanged::deserialize(payload) {
                    return self.upsert_window(p.window);
                }
                false
            }
            "WindowClosed" => {
                if let Ok(p) = WindowClosed::deserialize(payload) {
                    let prev_len = self.windows.len();
                    self.windows.retain(|w| w.id != p.id);
                    return self.windows.len() != prev_len;
                }
                false
            }
            "WindowFocusChanged" => {
                if let Ok(p) = WindowFocusChanged::deserialize(payload) {
                    let mut changed = false;
                    for w in &mut self.windows {
                        let next = Some(w.id) == p.id;
                        if w.is_focused != next {
                            w.is_focused = next;
                            changed = true;
                        }
                    }
                    return changed;
                }
                false
            }
            "WindowUrgencyChanged" => {
                if let Ok(p) = WindowUrgencyChanged::deserialize(payload)
                    && let Some(w) = self.windows.iter_mut().find(|w| w.id == p.id)
                    && w.is_urgent != p.urgent
                {
                    w.is_urgent = p.urgent;
                    return true;
                }
                false
            }
            "WindowLayoutsChanged" => {
                if let Ok(p) = WindowLayoutsChanged::deserialize(payload) {
                    let mut changed = false;
                    for (id, layout) in p.changes {
                        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id)
                            && w.layout.as_ref() != Some(&layout)
                        {
                            w.layout = Some(layout);
                            changed = true;
                        }
                    }
                    return changed;
                }
                false
            }
            "OverviewOpenedOrClosed" => {
                if let Ok(p) = OverviewOpenedOrClosed::deserialize(payload)
                    && self.overview_open != p.is_open
                {
                    self.overview_open = p.is_open;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn activate_workspace(&mut self, id: u64, focused: bool) -> bool {
        let Some(output) = self
            .workspaces
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.output.clone())
        else {
            return false;
        };
        let mut changed = false;
        for ws in &mut self.workspaces {
            if ws.output == output {
                let next_active = ws.id == id;
                if ws.is_active != next_active {
                    ws.is_active = next_active;
                    changed = true;
                }
            }
            if focused {
                let next_focused = ws.id == id;
                if ws.is_focused != next_focused {
                    ws.is_focused = next_focused;
                    changed = true;
                }
            }
        }
        changed
    }

    fn upsert_window(&mut self, window: Window) -> bool {
        let mut changed = false;
        if window.is_focused {
            for w in &mut self.windows {
                if w.id != window.id && w.is_focused {
                    w.is_focused = false;
                    changed = true;
                }
            }
        }
        match self.windows.iter_mut().find(|w| w.id == window.id) {
            Some(slot) => {
                if *slot != window {
                    *slot = window;
                    changed = true;
                }
            }
            None => {
                self.windows.push(window);
                changed = true;
            }
        }
        changed
    }

    /// Name of the output holding the focused workspace.
    #[must_use]
    pub fn focused_output(&self) -> Option<&str> {
        self.workspaces
            .iter()
            .find(|w| w.is_focused)
            .and_then(|w| w.output.as_deref())
    }

    /// Currently focused window id, if any.
    #[cfg(test)]
    #[must_use]
    pub fn focused_window_id(&self) -> Option<u64> {
        self.windows.iter().find(|w| w.is_focused).map(|w| w.id)
    }

    /// Workspaces of `output_name` ordered by `idx`.
    #[must_use]
    pub fn workspaces_for(&self, output_name: Option<&str>) -> Vec<WorkspaceView> {
        let Some(name) = output_name else {
            return Vec::new();
        };
        let mut list: Vec<&Workspace> = self
            .workspaces
            .iter()
            .filter(|w| w.output.as_deref() == Some(name))
            .collect();
        list.sort_by_key(|w| w.idx);
        list.into_iter()
            .map(|w| WorkspaceView {
                id: w.id,
                label: w.idx.to_string(),
                name: w.name.clone(),
                active: w.is_active,
                focused: w.is_focused,
                urgent: w.is_urgent,
            })
            .collect()
    }

    /// Windows of the active workspace of `output_name` as compact chips (ordered by window id).
    #[must_use]
    pub fn apps_for(&self, output_name: Option<&str>) -> Vec<AppView> {
        let Some(name) = output_name else {
            return Vec::new();
        };
        let Some(active) = self
            .workspaces
            .iter()
            .find(|w| w.is_active && w.output.as_deref() == Some(name))
        else {
            return Vec::new();
        };
        let mut list: Vec<&Window> = self
            .windows
            .iter()
            .filter(|w| w.workspace_id == Some(active.id))
            .collect();
        list.sort_by_key(|w| w.id);
        list.into_iter()
            .map(|w| AppView {
                id: w.id,
                label: compact_label(w.app_id.as_deref(), w.title.as_deref()),
                focused: w.is_focused,
                urgent: w.is_urgent,
            })
            .collect()
    }
    /// Returns `true` when `output_name`'s wallpaper is occluded according to `mode`.
    ///
    /// While Niri's overview is open the wallpaper/backdrop is always visible (`false`).
    /// For [`LivePauseMode::MaximizedOrFullscreen`], a non-floating or fullscreen window
    /// covering `>= 90%` width and `>= 85%` height of `usable_size` counts as occluding.
    #[must_use]
    pub fn is_output_occluded(
        &self,
        output_name: Option<&str>,
        mode: LivePauseMode,
        usable_size: Option<(u32, u32)>,
    ) -> bool {
        if mode == LivePauseMode::Never || self.overview_open {
            return false;
        }
        let Some(name) = output_name else {
            return false;
        };
        let Some(active) = self
            .workspaces
            .iter()
            .find(|w| w.is_active && w.output.as_deref() == Some(name))
        else {
            return false;
        };
        let mut active_windows = self
            .windows
            .iter()
            .filter(|w| w.workspace_id == Some(active.id));
        match mode {
            LivePauseMode::Never => false,
            LivePauseMode::AnyWindow => active_windows.next().is_some(),
            LivePauseMode::MaximizedOrFullscreen => {
                let Some((avail_w, avail_h)) = usable_size.filter(|&(w, h)| w > 0 && h > 0) else {
                    return false;
                };
                let min_w = f64::from(avail_w) * 0.90;
                let min_h = f64::from(avail_h) * 0.85;
                active_windows.any(|w| {
                    let Some(ref layout) = w.layout else {
                        return false;
                    };
                    let (ww, wh) = if let Some([tw, th]) = layout.tile_size {
                        (tw, th)
                    } else if let Some([iw, ih]) = layout.window_size {
                        (f64::from(iw.max(0)), f64::from(ih.max(0)))
                    } else {
                        return false;
                    };
                    let covers = ww >= min_w && wh >= min_h;
                    // Floating windows only occlude if fullscreen-sized; tiled columns occlude when maximized.
                    covers
                        && (!w.is_floating
                            || (ww >= f64::from(avail_w) * 0.98 && wh >= f64::from(avail_h) * 0.98))
                })
            }
        }
    }

    /// Lightweight snapshot for `evoker:launcher` (`split`/`hub`): returns
    /// `(active_workspace_label, active_window_title, open_windows[(app_id_lower, ws_label)])`.
    #[must_use]
    pub fn launcher_snapshot(&self) -> (String, String, Vec<(String, String)>) {
        let active_ws = self
            .workspaces
            .iter()
            .find(|w| w.is_focused)
            .or_else(|| self.workspaces.iter().find(|w| w.is_active));
        let ws_label = |ws: &Workspace| {
            ws.name
                .as_deref()
                .filter(|n| !n.trim().is_empty())
                .map_or_else(|| ws.idx.to_string(), str::to_owned)
        };
        let active_ws_label = active_ws.map_or_else(String::new, ws_label);
        let active_win_title = self
            .windows
            .iter()
            .find(|w| w.is_focused)
            .and_then(|w| w.title.clone())
            .unwrap_or_default();
        let open_windows = self
            .windows
            .iter()
            .filter_map(|win| {
                let app_id = win.app_id.as_deref()?.trim().to_ascii_lowercase();
                if app_id.is_empty() {
                    return None;
                }
                let wsl = win
                    .workspace_id
                    .and_then(|id| self.workspaces.iter().find(|ws| ws.id == id))
                    .map_or_else(|| "?".to_owned(), ws_label);
                Some((app_id, wsl))
            })
            .collect();
        (active_ws_label, active_win_title, open_windows)
    }
}

mod ipc;
pub use self::ipc::*;

#[cfg(test)]
mod tests;
