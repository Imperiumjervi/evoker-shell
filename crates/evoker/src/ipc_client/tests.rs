use evoker_core::ipc::{
    IpcRequest, NotesAction, PomodoroAction, WidgetAction, WidgetKind, WidgetTarget,
};

use super::parse_ctl_subcommand;

#[test]
fn parses_widget_ctl_subcommands() -> Result<(), String> {
    assert_eq!(
        parse_ctl_subcommand(&["widget", "status"])?,
        IpcRequest::Widget {
            action: WidgetAction::Status,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "show", "all"])?,
        IpcRequest::Widget {
            action: WidgetAction::Show {
                target: WidgetTarget::All,
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "hide", "ping"])?,
        IpcRequest::Widget {
            action: WidgetAction::Hide {
                target: WidgetTarget::Ping,
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "toggle", "pomodoro"])?,
        IpcRequest::Widget {
            action: WidgetAction::Toggle {
                kind: WidgetKind::Pomodoro,
            },
        }
    );
    for alias in ["now_playing", "now-playing", "media"] {
        assert_eq!(
            parse_ctl_subcommand(&["widget", "toggle", alias])?,
            IpcRequest::Widget {
                action: WidgetAction::Toggle {
                    kind: WidgetKind::NowPlaying,
                },
            }
        );
        assert_eq!(
            parse_ctl_subcommand(&["widget", "show", alias])?,
            IpcRequest::Widget {
                action: WidgetAction::Show {
                    target: WidgetTarget::NowPlaying,
                },
            }
        );
    }
    assert_eq!(
        parse_ctl_subcommand(&["widget", "pomodoro", "start"])?,
        IpcRequest::Widget {
            action: WidgetAction::Pomodoro {
                action: PomodoroAction::Start,
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "notes", "add", "hacer", "deploy"])?,
        IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Add {
                    text: "hacer deploy".to_owned(),
                },
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "notes", "toggle", "2"])?,
        IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Toggle { index: 2 },
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "notes", "remove", "0"])?,
        IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::Remove { index: 0 },
            },
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["widget", "notes", "clear-done"])?,
        IpcRequest::Widget {
            action: WidgetAction::Notes {
                action: NotesAction::ClearDone,
            },
        }
    );
    assert!(parse_ctl_subcommand(&["widget", "command", "run"]).is_err());
    assert!(parse_ctl_subcommand(&["widget", "toggle", "command"]).is_err());
    assert_eq!(
        parse_ctl_subcommand(&["widget", "ping", "now"])?,
        IpcRequest::Widget {
            action: WidgetAction::PingNow,
        }
    );
    assert!(parse_ctl_subcommand(&["widget", "toggle", "all"]).is_err());
    assert!(parse_ctl_subcommand(&["widget", "notes", "add"]).is_err());
    assert!(parse_ctl_subcommand(&["widget", "notes", "toggle", "abc"]).is_err());
    Ok(())
}

#[test]
fn parses_settings_commands() -> Result<(), String> {
    use evoker_core::ipc::SettingsAction;

    assert_eq!(
        parse_ctl_subcommand(&["settings"])?,
        IpcRequest::Settings {
            action: SettingsAction::Toggle,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["settings", "toggle"])?,
        IpcRequest::Settings {
            action: SettingsAction::Toggle,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["settings", "open"])?,
        IpcRequest::Settings {
            action: SettingsAction::Open,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["settings", "close"])?,
        IpcRequest::Settings {
            action: SettingsAction::Close,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["settings", "status"])?,
        IpcRequest::Settings {
            action: SettingsAction::Status,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["monitors"])?,
        IpcRequest::Monitors {
            action: SettingsAction::Toggle,
        }
    );
    assert_eq!(
        parse_ctl_subcommand(&["keybinds", "open"])?,
        IpcRequest::Keybinds {
            action: SettingsAction::Open,
        }
    );
    assert!(parse_ctl_subcommand(&["settings", "invalid"]).is_err());
    Ok(())
}
