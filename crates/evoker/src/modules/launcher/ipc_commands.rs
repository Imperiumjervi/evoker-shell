//! Curated Evoker IPC command catalog and `:` prefix parser for `evoker:launcher`.

use evoker_core::ipc::IpcRequest;

use crate::ipc_client::parse_ctl_subcommand;
use crate::sources::ascii_emoticons::normalize_search;

/// Built-in IPC command suggestion displayed when the user types `:` in `evoker:launcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IpcCommandPreset {
    pub command: &'static str,
    pub description: &'static str,
}

/// Curated set of common `evoker ctl` commands (all validated against `parse_ctl_subcommand`).
pub const IPC_COMMAND_PRESETS: &[IpcCommandPreset] = &[
    IpcCommandPreset {
        command: "settings",
        description: "Abrir Ajustes",
    },
    IpcCommandPreset {
        command: "apps",
        description: "Apps tematizadas (opt-in)",
    },
    IpcCommandPreset {
        command: "monitors",
        description: "Gestor de monitores",
    },
    IpcCommandPreset {
        command: "keybinds",
        description: "Atajos de teclado y ventanas",
    },
    IpcCommandPreset {
        command: "gallery",
        description: "Galería de fondos",
    },
    IpcCommandPreset {
        command: "quick",
        description: "Panel rápido",
    },
    IpcCommandPreset {
        command: "palette toggle",
        description: "Alternar tema claro/oscuro",
    },
    IpcCommandPreset {
        command: "palette light",
        description: "Tema claro",
    },
    IpcCommandPreset {
        command: "palette dark",
        description: "Tema oscuro",
    },
    IpcCommandPreset {
        command: "palette refresh",
        description: "Refrescar paleta",
    },
    IpcCommandPreset {
        command: "dnd toggle",
        description: "No molestar",
    },
    IpcCommandPreset {
        command: "caffeine toggle",
        description: "Alternar cafeína",
    },
    IpcCommandPreset {
        command: "wifi toggle",
        description: "Alternar Wi-Fi",
    },
    IpcCommandPreset {
        command: "bluetooth toggle",
        description: "Alternar Bluetooth",
    },
    IpcCommandPreset {
        command: "bar toggle",
        description: "Mostrar/ocultar barras",
    },
    IpcCommandPreset {
        command: "cap ui",
        description: "Captura de pantalla",
    },
    IpcCommandPreset {
        command: "rec toggle",
        description: "Grabar pantalla",
    },
    IpcCommandPreset {
        command: "calendar",
        description: "Calendario y clima",
    },
    IpcCommandPreset {
        command: "audio",
        description: "Control de audio",
    },
    IpcCommandPreset {
        command: "metrics",
        description: "Métricas del sistema",
    },
    IpcCommandPreset {
        command: "media",
        description: "Reproductor multimedia",
    },
    IpcCommandPreset {
        command: "lyrics",
        description: "Letras de canción",
    },
    IpcCommandPreset {
        command: "power-profile toggle",
        description: "Cambiar perfil de energía",
    },
    IpcCommandPreset {
        command: "weather refresh",
        description: "Actualizar clima",
    },
    IpcCommandPreset {
        command: "widget show all",
        description: "Mostrar widgets",
    },
    IpcCommandPreset {
        command: "widget hide all",
        description: "Ocultar widgets",
    },
    IpcCommandPreset {
        command: "lock",
        description: "Bloquear pantalla",
    },
    IpcCommandPreset {
        command: "power",
        description: "Menú de energía",
    },
    IpcCommandPreset {
        command: "reload",
        description: "Recargar configuración",
    },
    IpcCommandPreset {
        command: "clip clear",
        description: "Limpiar portapapeles",
    },
    IpcCommandPreset {
        command: "notifications clear",
        description: "Limpiar notificaciones",
    },
    IpcCommandPreset {
        command: "quit",
        description: "Salir de Evoker",
    },
];

/// Single selectable IPC entry rendered when `:` prefix mode is active in `evoker:launcher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpcLauncherMatch {
    pub command: String,
    pub description: &'static str,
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
                description: preset.description,
                request,
            });
            continue;
        }
        let cmd_norm = normalize_search(preset.command);
        let desc_norm = normalize_search(preset.description);
        if cmd_norm == needle {
            exact_preset_match = true;
        }
        if cmd_norm.starts_with(&needle) {
            prefix_presets.push(IpcLauncherMatch {
                command: preset.command.to_owned(),
                description: preset.description,
                request,
            });
        } else if cmd_norm.contains(&needle) || desc_norm.contains(&needle) {
            contains_presets.push(IpcLauncherMatch {
                command: preset.command.to_owned(),
                description: preset.description,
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
            description: "Ejecutar comando IPC",
            request,
        });
    }
    results.extend(prefix_presets);
    results.extend(contains_presets);
    results
}
