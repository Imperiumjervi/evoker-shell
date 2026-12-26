use std::time::Duration;

use super::{
    Backoff, LineBuffer, LinkError, MAX_LINE_BYTES, NiriAction, NiriLink, NiriState, compact_label,
};

#[test]
fn quit_action_serializes_to_niri_ipc_line() {
    assert_eq!(
        NiriAction::Quit.to_ipc_line(),
        "{\"Action\":{\"Quit\":{\"skip_confirmation\":true}}}\n"
    );
    assert_eq!(
        NiriAction::FocusWindow { id: 7 }.to_ipc_line(),
        "{\"Action\":{\"FocusWindow\":{\"id\":7}}}\n"
    );
}

const WORKSPACES: &str = r#"{"WorkspacesChanged":{"workspaces":[{"id":1,"idx":1,"name":null,"output":"eDP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":31}]}}"#;
const WINDOWS: &str = r#"{"WindowsChanged":{"windows":[{"id":31,"title":"...","app_id":"kitty","pid":25385,"workspace_id":1,"is_focused":true,"is_floating":false,"is_urgent":false,"layout":{"pos_in_scrolling_layout":[2,1],"tile_size":[1144.0,590.0],"window_size":[1144,590],"tile_pos_in_workspace_view":null,"window_offset_in_tile":[0.0,0.0]},"focus_timestamp":{"secs":8785,"nanos":629458988}}]}}"#;

fn loaded() -> NiriState {
    let mut s = NiriState::default();
    assert_eq!(s.apply_line(WORKSPACES).ok(), Some(true));
    assert_eq!(s.apply_line(WINDOWS).ok(), Some(true));
    s
}

#[test]
fn real_snapshots_populate_state() {
    let s = loaded();
    assert_eq!(s.focused_output(), Some("eDP-1"));
    assert_eq!(s.focused_window_id(), Some(31));
    let ws = s.workspaces_for(Some("eDP-1"));
    assert_eq!(ws.len(), 1);
    assert!(ws[0].active && ws[0].focused && !ws[0].urgent);
    let apps = s.apps_for(Some("eDP-1"));
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].label, "kitty");
    assert!(apps[0].focused);
    assert!(s.apps_for(Some("HDMI-A-1")).is_empty());
    assert!(s.workspaces_for(None).is_empty());
}

#[test]
fn incremental_events_update_state() {
    let mut s = loaded();
    let two = r#"{"WorkspacesChanged":{"workspaces":[{"id":2,"idx":2,"name":null,"output":"eDP-1","is_urgent":false,"is_active":false,"is_focused":false,"active_window_id":null},{"id":1,"idx":1,"name":null,"output":"eDP-1","is_urgent":false,"is_active":true,"is_focused":true,"active_window_id":31}]}}"#;
    assert_eq!(s.apply_line(two).ok(), Some(true));
    let ws = s.workspaces_for(Some("eDP-1"));
    assert_eq!(ws[0].label, "1");
    assert_eq!(ws[1].label, "2");

    assert_eq!(
        s.apply_line(r#"{"WorkspaceActivated":{"id":2,"focused":true}}"#)
            .ok(),
        Some(true)
    );
    let ws = s.workspaces_for(Some("eDP-1"));
    assert!(!ws[0].active && !ws[0].focused);
    assert!(ws[1].active && ws[1].focused);
    assert!(s.apps_for(Some("eDP-1")).is_empty());

    let opened = r#"{"WindowOpenedOrChanged":{"window":{"id":40,"title":"x","app_id":"org.mozilla.firefox","workspace_id":2,"is_focused":true,"is_urgent":false}}}"#;
    assert_eq!(s.apply_line(opened).ok(), Some(true));
    let apps = s.apps_for(Some("eDP-1"));
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].label, "firefox");
    assert_eq!(s.focused_window_id(), Some(40));

    assert_eq!(
        s.apply_line(r#"{"WindowFocusChanged":{"id":31}}"#).ok(),
        Some(true)
    );
    assert_eq!(s.focused_window_id(), Some(31));
    assert_eq!(
        s.apply_line(r#"{"WindowFocusChanged":{"id":null}}"#).ok(),
        Some(true)
    );
    assert_eq!(s.focused_window_id(), None);

    assert_eq!(
        s.apply_line(r#"{"WindowUrgencyChanged":{"id":40,"urgent":true}}"#)
            .ok(),
        Some(true)
    );
    assert!(s.apps_for(Some("eDP-1"))[0].urgent);
    assert_eq!(
        s.apply_line(r#"{"WorkspaceUrgencyChanged":{"id":1,"urgent":true}}"#)
            .ok(),
        Some(true)
    );
    assert_eq!(
        s.apply_line(
            r#"{"WorkspaceActiveWindowChanged":{"workspace_id":1,"active_window_id":31}}"#
        )
        .ok(),
        Some(false)
    );

    assert_eq!(
        s.apply_line(r#"{"WindowClosed":{"id":40}}"#).ok(),
        Some(true)
    );
    assert!(s.apps_for(Some("eDP-1")).is_empty());
}

#[test]
fn unknown_and_malformed_input_never_panics() {
    let mut s = loaded();
    let before = s.clone();
    for line in [
        r#"{"KeyboardLayoutsChanged":{"keyboard_layouts":{"names":["us"],"current_idx":0}}}"#,
        r#"{"OverviewOpenedOrClosed":{"is_open":false}}"#,
        r#"{"ConfigLoaded":{"failed":false}}"#,
        r#"{"CastsChanged":{"casts":[]}}"#,
        r#"{"WindowClosed":{"id":"not-a-number"}}"#,
        r#"[1,2,3]"#,
        r#"{}"#,
    ] {
        assert_eq!(s.apply_line(line).ok(), Some(false), "{line}");
    }
    assert_eq!(s, before);
    assert!(s.apply_line("{not json").is_err());
    assert!(s.apply_line("").is_err());
    assert_eq!(s, before);
}

#[test]
fn labels_are_one_to_three_uppercase_letters() {
    assert_eq!(compact_label(Some("kitty"), None), "kitty");
    assert_eq!(compact_label(Some("org.mozilla.firefox"), None), "firefox");
    assert_eq!(
        compact_label(Some("com.mitchellh.ghostty"), None),
        "ghostty"
    );
    assert_eq!(compact_label(Some("a"), None), "a");
    assert_eq!(compact_label(Some("---"), Some("zed")), "zed");
    assert_eq!(compact_label(None, Some("Terminal")), "terminal");
    assert_eq!(compact_label(None, None), "app");
    assert_eq!(compact_label(Some(""), Some("")), "app");
    assert_eq!(
        compact_label(Some("super-long-application-name"), None),
        "super-long-ap…"
    );
}

#[test]
fn line_buffer_frames_and_caps() {
    let mut b = LineBuffer::default();
    assert_eq!(
        b.push(b"{\"a\":1}\n{\"b\"").ok(),
        Some(vec!["{\"a\":1}".to_owned()])
    );
    assert_eq!(b.push(b":2}\n\n").ok(), Some(vec!["{\"b\":2}".to_owned()]));
    let big = vec![b'x'; MAX_LINE_BYTES + 1];
    assert_eq!(b.push(&big), Err(LinkError::LineTooLong));
}

#[test]
fn link_handshake_then_events_and_single_warning() {
    let mut link = NiriLink::default();
    assert_eq!(link.feed(b"{\"Ok\":\"Handled\"}\n").ok(), Some(false));
    let payload = format!("{WORKSPACES}\nnot-json\n{WINDOWS}\n");
    assert_eq!(link.feed(payload.as_bytes()).ok(), Some(true));
    assert_eq!(link.state.focused_output(), Some("eDP-1"));

    let d1 = link.on_disconnected();
    assert!(d1.warn && d1.cleared);
    assert_eq!(d1.retry_in, Duration::from_millis(500));
    assert!(link.state.focused_output().is_none());
    let d2 = link.on_disconnected();
    assert!(!d2.warn && !d2.cleared);
    assert_eq!(d2.retry_in, Duration::from_secs(1));

    let mut bad = NiriLink::default();
    assert_eq!(bad.feed(b"{\"Err\":\"nope\"}\n"), Err(LinkError::Handshake));
}

#[test]
fn backoff_is_bounded_and_resets() {
    let mut b = Backoff::default();
    let got: Vec<u64> = (0..6)
        .map(|_| u64::try_from(b.next_delay().as_millis()).unwrap_or(0))
        .collect();
    assert_eq!(got, [500, 1000, 2000, 5000, 5000, 5000]);
    b.reset();
    assert_eq!(b.next_delay(), Duration::from_millis(500));
}

#[test]
fn niri_actions_serialize_valid_ipc_json_and_roundtrip_socket() {
    use std::io::Read as _;
    use std::os::unix::net::UnixListener;

    let ws_line = super::NiriAction::FocusWorkspace { id: 7 }.to_ipc_line();
    assert_eq!(
        ws_line,
        "{\"Action\":{\"FocusWorkspace\":{\"reference\":{\"Id\":7}}}}\n"
    );
    assert!(serde_json::from_str::<serde_json::Value>(ws_line.trim()).is_ok());

    let win_line = super::NiriAction::FocusWindow { id: 31 }.to_ipc_line();
    assert_eq!(win_line, "{\"Action\":{\"FocusWindow\":{\"id\":31}}}\n");
    assert!(serde_json::from_str::<serde_json::Value>(win_line.trim()).is_ok());

    let sock_path = std::env::temp_dir().join(format!(
        "evoker-niri-action-test-{}.sock",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&sock_path);
    let Ok(listener) = UnixListener::bind(&sock_path) else {
        return;
    };
    let path_clone = sock_path.clone();
    let sender = std::thread::spawn(move || {
        super::send_action_to(&path_clone, super::NiriAction::FocusWindow { id: 31 })
    });
    if let Ok((mut peer, _)) = listener.accept() {
        let mut got = String::new();
        let _ = peer.read_to_string(&mut got);
        assert_eq!(got, win_line);
    }
    assert!(sender.join().is_ok_and(|res| res.is_ok()));
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn output_occlusion_handles_never_maximized_any_window_and_overview() {
    use evoker_core::config::LivePauseMode;

    let mut s = loaded();
    let usable = Some((1920, 1040));
    // Initial kitty window is 1144x590 -> not maximized, but counts for AnyWindow.
    assert!(!s.is_output_occluded(Some("eDP-1"), LivePauseMode::Never, usable));
    assert!(!s.is_output_occluded(Some("eDP-1"), LivePauseMode::MaximizedOrFullscreen, usable));
    assert!(s.is_output_occluded(Some("eDP-1"), LivePauseMode::AnyWindow, usable));
    assert!(!s.is_output_occluded(Some("HDMI-A-1"), LivePauseMode::AnyWindow, usable));

    // Maximize window via WindowLayoutsChanged.
    let layout_ev = r#"{"WindowLayoutsChanged":{"changes":[[31,{"pos_in_scrolling_layout":[1,1],"tile_size":[1900.0,1020.0],"window_size":[1896,1016]}]]}}"#;
    assert_eq!(s.apply_line(layout_ev).ok(), Some(true));
    assert!(s.is_output_occluded(Some("eDP-1"), LivePauseMode::MaximizedOrFullscreen, usable));

    // Opening overview reveals wallpaper/backdrop -> never occluded.
    assert_eq!(
        s.apply_line(r#"{"OverviewOpenedOrClosed":{"is_open":true}}"#)
            .ok(),
        Some(true)
    );
    assert!(!s.is_output_occluded(Some("eDP-1"), LivePauseMode::MaximizedOrFullscreen, usable));
    assert!(!s.is_output_occluded(Some("eDP-1"), LivePauseMode::AnyWindow, usable));
}
