//! CLI subcommand `evoker apps <resume|suspend|sync|status>` for shell-switcher and
//! standalone session lifecycle of Evoker's isolated opt-in themed apps.

use std::io::Write;

use crate::modules::themed_apps::{
    THEMED_APPS_TOTAL, ThemedAppsPaths, ThemedAppsSnapshot, load_cached_palette,
    resume_session_apps, suspend_session_apps, sync_active_optin_apps_at,
};

pub const APPS_HELP: &str = "\
Evoker Shell themed-apps session helper

USAGE:
    evoker apps <SUBCOMMAND>

SUBCOMMANDS:
    resume      Mark Evoker session active and re-apply enabled opt-in app themes
    suspend     Clear session flag and restore backed-up GUI/terminal configs cleanly
    sync        Regenerate isolated CLI/TUI themes from cached palette.json
    status      Print active opt-in apps and session state

OPTIONS:
    -h, --help  Show this help message
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsAction {
    Resume,
    Suspend,
    Sync,
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppsArgs {
    pub action: AppsAction,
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
        assert!(parse_apps_args(&["nope"]).is_err());
    }
}
