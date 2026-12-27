//! CLI subcommand `evoker apps <resume|suspend|sync|status|set>` for shell-switcher,
//! live toggling, and standalone session lifecycle of Evoker's isolated opt-in themed apps.

use std::io::Write;

use crate::modules::themed_apps::{
    THEMED_APPS_TOTAL, ThemedAppKind, ThemedAppsPaths, ThemedAppsSnapshot, load_cached_palette,
    resume_session_apps, set_app_enabled, suspend_session_apps, sync_active_optin_apps_at,
};

pub const APPS_HELP: &str = "\
Evoker Shell themed-apps session helper

USAGE:
    evoker apps <SUBCOMMAND>

SUBCOMMANDS:
    resume                   Mark Evoker session active and re-apply enabled opt-in app themes
    suspend                  Clear session flag and restore backed-up GUI/terminal configs cleanly
    sync                     Regenerate isolated CLI/TUI themes from cached palette.json
    status                   Print active opt-in apps and session state
    set <app|all> <on|off>   Toggle one opt-in app (or all) live with backups/restore

OPTIONS:
    -h, --help  Show this help message
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsTarget {
    One(ThemedAppKind),
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsAction {
    Resume,
    Suspend,
    Sync,
    Status,
    Set(AppsTarget, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppsArgs {
    pub action: AppsAction,
}

fn parse_app_target(raw: &str) -> Result<AppsTarget, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(AppsTarget::All),
        "fastfetch" => Ok(AppsTarget::One(ThemedAppKind::Fastfetch)),
        "nvim" | "neovim" | "lazyvim" => Ok(AppsTarget::One(ThemedAppKind::Nvim)),
        "rmpc" => Ok(AppsTarget::One(ThemedAppKind::Rmpc)),
        "lazygit" => Ok(AppsTarget::One(ThemedAppKind::Lazygit)),
        "yazi" => Ok(AppsTarget::One(ThemedAppKind::Yazi)),
        "btop" => Ok(AppsTarget::One(ThemedAppKind::Btop)),
        "terminals" | "terminal" | "kitty" | "foot" | "alacritty" | "fish" => {
            Ok(AppsTarget::One(ThemedAppKind::Terminals))
        }
        "gtk" => Ok(AppsTarget::One(ThemedAppKind::Gtk)),
        "desktop" | "desktop_apps" | "vesktop" | "spicetify" => {
            Ok(AppsTarget::One(ThemedAppKind::DesktopApps))
        }
        "obsidian" => Ok(AppsTarget::One(ThemedAppKind::Obsidian)),
        "browsers" | "browser" => Ok(AppsTarget::One(ThemedAppKind::Browsers)),
        other => Err(format!(
            "unknown app `{other}` for `evoker apps set` (try `evoker apps --help`)"
        )),
    }
}

pub fn parse_apps_args(args: &[&str]) -> Result<AppsArgs, String> {
    match args {
        ["resume"] => Ok(AppsArgs {
            action: AppsAction::Resume,
        }),
        ["suspend"] => Ok(AppsArgs {
            action: AppsAction::Suspend,
        }),
        ["sync"] => Ok(AppsArgs {
            action: AppsAction::Sync,
        }),
        ["status"] => Ok(AppsArgs {
            action: AppsAction::Status,
        }),
        ["set", target, state] => {
            let parsed_target = parse_app_target(target)?;
            let enabled = match state.trim().to_ascii_lowercase().as_str() {
                "on" | "1" | "true" | "enable" => true,
                "off" | "0" | "false" | "disable" => false,
                other => {
                    return Err(format!(
                        "invalid state `{other}` for `evoker apps set` (expected `on` or `off`)"
                    ));
                }
            };
            Ok(AppsArgs {
                action: AppsAction::Set(parsed_target, enabled),
            })
        }
        other => Err(format!(
            "invalid arguments for `evoker apps`: {} (try `evoker apps --help`)",
            other.join(" ")
        )),
    }
}

pub fn run_apps(args: AppsArgs, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let Some(paths) = ThemedAppsPaths::detect() else {
        let _ = writeln!(stderr, "evoker apps: HOME is not set");
        return 1;
    };
    match args.action {
        AppsAction::Resume => {
            let palette = load_cached_palette(&paths);
            resume_session_apps(&paths, &palette);
            0
        }
        AppsAction::Suspend => {
            suspend_session_apps(&paths);
            0
        }
        AppsAction::Sync => {
            let palette = load_cached_palette(&paths);
            sync_active_optin_apps_at(&paths, &palette);
            0
        }
        AppsAction::Set(target, enabled) => {
            let palette = load_cached_palette(&paths);
            match target {
                AppsTarget::One(app) => match set_app_enabled(&paths, app, enabled, &palette) {
                    Ok(msg) => {
                        let _ = writeln!(stdout, "{msg}");
                        0
                    }
                    Err(err) => {
                        let _ = writeln!(stderr, "evoker apps: {err}");
                        1
                    }
                },
                AppsTarget::All => {
                    for app in ThemedAppKind::ALL {
                        if let Err(err) = set_app_enabled(&paths, app, enabled, &palette) {
                            let _ = writeln!(stderr, "evoker apps: {err}");
                            return 1;
                        }
                    }
                    let _ = writeln!(
                        stdout,
                        "{}",
                        if enabled {
                            "Todas las apps tematizadas activadas"
                        } else {
                            "Todas las apps tematizadas desactivadas y restauradas"
                        }
                    );
                    0
                }
            }
        }
        AppsAction::Status => {
            let snap = ThemedAppsSnapshot::detect_at(&paths);
            let active = paths.theme_active_flag().is_file();
            let _ = writeln!(
                stdout,
                "session_active={} enabled={}/{}",
                active,
                snap.active_count(),
                THEMED_APPS_TOTAL
            );
            let rows = [
                ("fastfetch", snap.fastfetch_enabled),
                ("nvim", snap.nvim_enabled),
                ("rmpc", snap.rmpc_enabled),
                ("lazygit", snap.lazygit_enabled),
                ("yazi", snap.yazi_enabled),
                ("btop", snap.btop_enabled),
                ("terminals", snap.terminals_enabled),
                ("gtk", snap.gtk_enabled),
                ("desktop_apps", snap.desktop_apps_enabled),
                ("obsidian", snap.obsidian_enabled),
                ("browsers", snap.browsers_enabled),
            ];
            for (name, on) in rows {
                let mark = if on { "ON" } else { "OFF" };
                let _ = writeln!(stdout, "  {name:<14} {mark}");
            }
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_apps_subcommands_and_rejects_unknown() {
        assert_eq!(
            parse_apps_args(&["resume"]).expect("resume"),
            AppsArgs {
                action: AppsAction::Resume
            }
        );
        assert_eq!(
            parse_apps_args(&["suspend"]).expect("suspend"),
            AppsArgs {
                action: AppsAction::Suspend
            }
        );
        assert_eq!(
            parse_apps_args(&["sync"]).expect("sync"),
            AppsArgs {
                action: AppsAction::Sync
            }
        );
        assert_eq!(
            parse_apps_args(&["status"]).expect("status"),
            AppsArgs {
                action: AppsAction::Status
            }
        );
        assert_eq!(
            parse_apps_args(&["set", "nvim", "on"]).expect("set nvim on"),
            AppsArgs {
                action: AppsAction::Set(AppsTarget::One(ThemedAppKind::Nvim), true)
            }
        );
        assert_eq!(
            parse_apps_args(&["set", "all", "off"]).expect("set all off"),
            AppsArgs {
                action: AppsAction::Set(AppsTarget::All, false)
            }
        );
        assert!(parse_apps_args(&["set", "unknown", "on"]).is_err());
        assert!(parse_apps_args(&["nope"]).is_err());
    }
}
