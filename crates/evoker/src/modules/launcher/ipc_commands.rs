//! Curated Evoker IPC command catalog and `:` prefix parser for `evoker:launcher`.

use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::IpcRequest;

use crate::ipc_client::parse_ctl_subcommand;
use crate::sources::ascii_emoticons::normalize_search;

/// Built-in IPC command suggestion displayed when the user types `:` in `evoker:launcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpcCommandPreset {
    pub command: &'static str,
    pub description_key: TextKey,
}

/// Curated set of common `evoker ctl` commands (all validated against `parse_ctl_subcommand`).
pub const IPC_COMMAND_PRESETS: &[IpcCommandPreset] = &[
    IpcCommandPreset {
        command: "settings",
        description_key: TextKey::IpcDescSettings,
    },
    IpcCommandPreset {
        command: "apps",
        description_key: TextKey::IpcDescApps,
    },
    IpcCommandPreset {
        command: "monitors",
        description_key: TextKey::IpcDescMonitors,
    },
    IpcCommandPreset {
        command: "keybinds",
        description_key: TextKey::IpcDescKeybinds,
    },
    IpcCommandPreset {
        command: "gallery",
        description_key: TextKey::IpcDescGallery,
    },
    IpcCommandPreset {
        command: "quick",
        description_key: TextKey::IpcDescQuick,
    },
    IpcCommandPreset {
        command: "palette toggle",
        description_key: TextKey::IpcDescPaletteToggle,
    },
    IpcCommandPreset {
        command: "palette light",
        description_key: TextKey::IpcDescPaletteLight,
    },
    IpcCommandPreset {
        command: "palette dark",
        description_key: TextKey::IpcDescPaletteDark,
    },
    IpcCommandPreset {
        command: "palette refresh",
        description_key: TextKey::IpcDescPaletteRefresh,
    },
    IpcCommandPreset {
        command: "dnd toggle",
        description_key: TextKey::IpcDescDndToggle,
    },
    IpcCommandPreset {
        command: "caffeine toggle",
        description_key: TextKey::IpcDescCaffeineToggle,
    },
    IpcCommandPreset {
        command: "wifi toggle",
        description_key: TextKey::IpcDescWifiToggle,
    },
    IpcCommandPreset {
        command: "bluetooth toggle",
        description_key: TextKey::IpcDescBluetoothToggle,
    },
    IpcCommandPreset {
        command: "bar toggle",
        description_key: TextKey::IpcDescBarToggle,
    },
    IpcCommandPreset {
        command: "cap ui",
        description_key: TextKey::IpcDescCapUi,
    },
    IpcCommandPreset {
        command: "rec toggle",
        description_key: TextKey::IpcDescRecToggle,
    },
    IpcCommandPreset {
        command: "calendar",
        description_key: TextKey::IpcDescCalendar,
    },
    IpcCommandPreset {
        command: "audio",
        description_key: TextKey::IpcDescAudio,
    },
    IpcCommandPreset {
        command: "metrics",
        description_key: TextKey::IpcDescMetrics,
    },
    IpcCommandPreset {
        command: "media",
        description_key: TextKey::IpcDescMedia,
    },
    IpcCommandPreset {
        command: "lyrics",
        description_key: TextKey::IpcDescLyrics,
    },
    IpcCommandPreset {
        command: "power-profile toggle",
        description_key: TextKey::IpcDescPowerProfileToggle,
    },
    IpcCommandPreset {
        command: "weather refresh",
        description_key: TextKey::IpcDescWeatherRefresh,
    },
    IpcCommandPreset {
        command: "widget show all",
        description_key: TextKey::IpcDescWidgetShowAll,
    },
    IpcCommandPreset {
        command: "widget hide all",
        description_key: TextKey::IpcDescWidgetHideAll,
    },
    IpcCommandPreset {
        command: "lock",
        description_key: TextKey::IpcDescLock,
    },
    IpcCommandPreset {
        command: "power",
        description_key: TextKey::IpcDescPower,
    },
    IpcCommandPreset {
        command: "reload",
        description_key: TextKey::IpcDescReload,
    },
    IpcCommandPreset {
        command: "clip clear",
        description_key: TextKey::IpcDescClipClear,
    },
    IpcCommandPreset {
        command: "notifications clear",
        description_key: TextKey::IpcDescNotificationsClear,
    },
    IpcCommandPreset {
        command: "quit",
        description_key: TextKey::IpcDescQuit,
    },
];

/// Single selectable IPC entry rendered when `:` prefix mode is active in `evoker:launcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpcLauncherMatch {
    pub command: String,
    pub description_key: TextKey,
    pub request: IpcRequest,
}

/// Splits an IPC command string into tokens supporting `'...'` and `"..."` quoting without panicking.
pub fn split_ipc_args(input: &str) -> Result<Vec<String>, &'static str> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut token_started = false;

    for ch in input.chars() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
        } else if in_double {
            if ch == '"' {
                in_double = false;
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '\'' => {
                    in_single = true;
                    token_started = true;
                }
                '"' => {
                    in_double = true;
                    token_started = true;
                }
                c if c.is_whitespace() => {
                    if token_started {
                        args.push(std::mem::take(&mut current));
                        token_started = false;
                    }
                }
                other => {
                    current.push(other);
                    token_started = true;
                }
            }
        }
    }

    if in_single || in_double {
        return Err("comilla sin cerrar");
    }
    if token_started {
        args.push(current);
    }
    Ok(args)
}

/// Parses a raw IPC command string (without the leading `:`) into an [`IpcRequest`].
pub fn parse_ipc_command_line(raw: &str) -> Result<IpcRequest, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("comando vacío".to_owned());
    }
    let tokens = split_ipc_args(trimmed).map_err(str::to_owned)?;
    let slices: Vec<&str> = tokens.iter().map(String::as_str).collect();
    parse_ctl_subcommand(&slices)
}

/// Resolves selectable IPC command matches for text following `:` in `evoker:launcher`.
///
/// Combines:
/// 1. Exact parsed custom command (e.g. `wallpaper set "/path/img.png"` or `widget notes add ...`),
///    placed first unless it already matches a preset verbatim.
/// 2. Curated [`IPC_COMMAND_PRESETS`] filtered by command or Spanish description (prefix first).
#[must_use]
pub fn resolve_ipc_matches(raw_after_colon: &str) -> Vec<IpcLauncherMatch> {
    let trimmed = raw_after_colon.trim();
    let needle = normalize_search(trimmed);

    let mut prefix_presets = Vec::new();
    let mut contains_presets = Vec::new();
    let mut exact_preset_match = false;

    for preset in IPC_COMMAND_PRESETS {
        let Ok(request) = parse_ipc_command_line(preset.command) else {
            continue;
        };
        if trimmed.is_empty() {
            prefix_presets.push(IpcLauncherMatch {
                command: preset.command.to_owned(),
                description_key: preset.description_key,
                request,
            });
            continue;
        }
        let cmd_norm = normalize_search(preset.command);
        let desc_matches = [
            evoker_core::i18n::active_lang(),
            ResolvedLang::En,
            ResolvedLang::Es,
        ]
        .into_iter()
        .any(|l| normalize_search(tr_for(l, preset.description_key)).contains(&needle));
        if cmd_norm == needle {
            exact_preset_match = true;
        }
        if cmd_norm.starts_with(&needle) {
            prefix_presets.push(IpcLauncherMatch {
                command: preset.command.to_owned(),
                description_key: preset.description_key,
                request,
            });
        } else if cmd_norm.contains(&needle) || desc_matches {
            contains_presets.push(IpcLauncherMatch {
                command: preset.command.to_owned(),
                description_key: preset.description_key,
                request,
            });
        }
    }

    let mut results = Vec::with_capacity(1 + prefix_presets.len() + contains_presets.len());
    if !trimmed.is_empty()
        && !exact_preset_match
        && let Ok(request) = parse_ipc_command_line(trimmed)
    {
        results.push(IpcLauncherMatch {
            command: trimmed.to_owned(),
            description_key: TextKey::LauncherIpcRun,
            request,
        });
    }
    results.extend(prefix_presets);
    results.extend(contains_presets);
    results
}
