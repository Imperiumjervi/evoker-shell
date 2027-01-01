//! Layout geometry, category filters, quick applets, and live read-only daemon context
//! shared across all `evoker:launcher` styles.

use evoker_core::config::LauncherStyle;
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};

use crate::render::Pixmap;
use crate::sources::desktop_entries::DesktopEntry;

use super::{LAUNCHER_HEIGHT, LAUNCHER_WIDTH};

/// Logical height of the thin horizontal `strip` launcher bar.
pub const LAUNCHER_STRIP_HEIGHT: u32 = 38;

/// Anchor placement mode for each launcher style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherPlacement {
    /// Anchored to bottom center above the bottom bar (`classic`).
    Bottom,
    /// Anchored to top center right below the top bar (`strip`).
    Top,
    /// Centered modal (`split`, `hub`, `showcase`).
    Center,
}

/// Logical geometry and placement computed for a `(LauncherStyle, output_logical)` pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LauncherGeometry {
    pub width: u32,
    pub height: u32,
    pub placement: LauncherPlacement,
}

/// Computes logical dimensions and anchor placement for `style`, clamped to `output_logical`.
#[must_use]
pub fn compute_launcher_geometry(
    style: LauncherStyle,
    output_logical: Option<(u32, u32)>,
) -> LauncherGeometry {
    let (out_w, out_h) = output_logical.unwrap_or((1366, 768));
    let max_w = out_w.saturating_sub(24).max(320).min(out_w.max(320));
    let max_h = out_h.saturating_sub(64).max(240).min(out_h.max(240));
    match style {
        LauncherStyle::Classic => LauncherGeometry {
            width: LAUNCHER_WIDTH.min(max_w),
            height: LAUNCHER_HEIGHT.min(max_h),
            placement: LauncherPlacement::Bottom,
        },
        LauncherStyle::Strip => LauncherGeometry {
            width: out_w
                .saturating_sub(24)
                .clamp(520, 1280)
                .min(out_w.max(320)),
            height: LAUNCHER_STRIP_HEIGHT,
            placement: LauncherPlacement::Top,
        },
        LauncherStyle::Split => LauncherGeometry {
            width: 760u32.min(max_w),
            height: 412u32.min(max_h),
            placement: LauncherPlacement::Center,
        },
        LauncherStyle::Hub => LauncherGeometry {
            width: 820u32.min(max_w),
            height: 444u32.min(max_h),
            placement: LauncherPlacement::Center,
        },
        LauncherStyle::Showcase => LauncherGeometry {
            width: 760u32.min(max_w),
            height: 404u32.min(max_h),
            placement: LauncherPlacement::Center,
        },
    }
}

/// Quick category filter pill used in `hub` (and compatible with all launcher styles).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LauncherCategory {
    #[default]
    All,
    Sys,
    Dev,
    Net,
    Med,
}

impl LauncherCategory {
    pub const ALL: [Self; 5] = [Self::All, Self::Sys, Self::Dev, Self::Net, Self::Med];

    /// Localized short pill label for this category.
    #[must_use]
    pub const fn label(self, lang: ResolvedLang) -> &'static str {
        match self {
            Self::All => tr_for(lang, TextKey::LauncherCatAll),
            Self::Sys => tr_for(lang, TextKey::LauncherCatSys),
            Self::Dev => tr_for(lang, TextKey::LauncherCatDev),
            Self::Net => tr_for(lang, TextKey::LauncherCatNet),
            Self::Med => tr_for(lang, TextKey::LauncherCatMed),
        }
    }

    /// Returns `true` when `entry` belongs to this category filter.
    #[must_use]
    pub fn matches(self, entry: &DesktopEntry) -> bool {
        if self == Self::All {
            return true;
        }
        let check = |s: &str| {
            let low = s.to_ascii_lowercase();
            match self {
                Self::All => true,
                Self::Sys => {
                    low.contains("system")
                        || low.contains("settings")
                        || low.contains("utility")
                        || low.contains("terminal")
                        || low.contains("filemanager")
                        || low.contains("monitor")
                        || low.contains("security")
                }
                Self::Dev => {
                    low.contains("development")
                        || low.contains("ide")
                        || low.contains("programming")
                        || low.contains("editor")
                        || low.contains("debugger")
                        || low.contains("git")
                        || low.contains("code")
                }
                Self::Net => {
                    low.contains("network")
                        || low.contains("webbrowser")
                        || low.contains("browser")
                        || low.contains("chat")
                        || low.contains("email")
                        || low.contains("irc")
                        || low.contains("messenger")
                }
                Self::Med => {
                    low.contains("audiovideo")
                        || low.contains("audio")
                        || low.contains("video")
                        || low.contains("music")
                        || low.contains("graphics")
                        || low.contains("player")
                        || low.contains("game")
                }
            }
        };
        if entry.categories.iter().any(|c| check(c)) {
            return true;
        }
        if entry.terminal && self == Self::Sys {
            return true;
        }
        entry.keywords.iter().any(|k| check(k))
            || entry.generic_name.as_deref().is_some_and(check)
            || check(&entry.name)
    }
}

/// Real Evoker daemon quick-system applets exposed in the `hub` launcher panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherQuickApplet {
    Power,
    Wallpaper,
    Volume,
    Brightness,
    Wifi,
    Bluetooth,
}

/// Live read-only daemon context passed into the launcher renderer (zero extra processes).
#[derive(Debug, Clone, Default)]
pub struct LauncherContext<'a> {
    pub active_workspace: String,
    pub active_window_title: String,
    /// `(app_id_lower, workspace_label)` pairs for currently open Niri windows.
    pub open_windows: Vec<(String, String)>,
    pub cpu_pct: Option<u8>,
    pub ram_pct: Option<u8>,
    pub bat_pct: Option<u8>,
    pub volume_pct: Option<u8>,
    pub volume_muted: bool,
    pub brightness_pct: Option<u8>,
    pub wifi_enabled: Option<bool>,
    pub bt_enabled: Option<bool>,
    pub showcase_preview: Option<&'a Pixmap>,
}

impl LauncherContext<'_> {
    /// Finds the active Niri workspace label where `entry` is currently running, if any.
    #[must_use]
    pub fn running_workspace_for(&self, entry: &DesktopEntry) -> Option<&str> {
        let stem = entry
            .desktop_id
            .strip_suffix(".desktop")
            .unwrap_or(&entry.desktop_id)
            .to_ascii_lowercase();
        let exec_bin = entry
            .exec_argv
            .first()
            .and_then(|p| std::path::Path::new(p).file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name_low = entry.name.to_ascii_lowercase();
        self.open_windows.iter().find_map(|(app_id, ws)| {
            if !app_id.is_empty()
                && (app_id == &stem
                    || (!exec_bin.is_empty() && app_id == &exec_bin)
                    || app_id == &name_low
                    || stem.ends_with(app_id.as_str()))
            {
                Some(ws.as_str())
            } else {
                None
            }
        })
    }
}
