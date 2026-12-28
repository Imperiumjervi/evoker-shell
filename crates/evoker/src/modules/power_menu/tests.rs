use evoker_core::palette::Palette;

use super::{
    POWER_MENU_HEIGHT, POWER_MENU_WIDTH, PowerMenuAction, PowerMenuHit, PowerMenuOutcome,
    PowerMenuState, ResourceSummary, btop_argv, draw_power_menu,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::metrics::CpuTimes;
use crate::wayland::output::ScaleFactor;

fn menu() -> PowerMenuState {
    PowerMenuState::new(ResourceSummary::default())
}

fn select(state: &mut PowerMenuState, action: PowerMenuAction) {
    while state.selected_action() != action {
        let _ = state.move_down();
    }
}

#[test]
fn lock_and_suspend_execute_without_confirmation() {
    let mut state = menu();
    assert_eq!(
        state.press_enter(),
        PowerMenuOutcome::Execute(PowerMenuAction::Lock)
    );
    select(&mut state, PowerMenuAction::Suspend);
    assert_eq!(
        state.press_enter(),
        PowerMenuOutcome::Execute(PowerMenuAction::Suspend)
    );
    assert_eq!(state.pending(), None);
}

#[test]
fn destructive_actions_require_enter_to_confirm_and_esc_to_cancel() {
    for action in [
        PowerMenuAction::Logout,
        PowerMenuAction::Reboot,
        PowerMenuAction::PowerOff,
    ] {
        let mut state = menu();
        select(&mut state, action);
        assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
        assert_eq!(state.pending(), Some(action));
        // Esc cancels the confirmation without closing the modal.
        assert_eq!(state.press_escape(), PowerMenuOutcome::Redraw);
        assert_eq!(state.pending(), None);
        // Second Enter arms again; third confirms.
        assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
        assert_eq!(state.press_enter(), PowerMenuOutcome::Execute(action));
        assert_eq!(state.pending(), None);
    }
}

#[test]
fn escape_closes_only_when_idle_and_navigation_is_locked_while_pending() {
    let mut state = menu();
    assert_eq!(state.press_escape(), PowerMenuOutcome::Close);
    assert_eq!(state.move_up(), PowerMenuOutcome::None);
    select(&mut state, PowerMenuAction::PowerOff);
    assert_eq!(state.move_down(), PowerMenuOutcome::None);
    assert_eq!(state.press_enter(), PowerMenuOutcome::Redraw);
    let before = state.selected_index();
    assert_eq!(state.move_up(), PowerMenuOutcome::None);
    assert_eq!(state.selected_index(), before);
    assert_eq!(state.press_b(), PowerMenuOutcome::None);
}

#[test]
fn b_shortcut_opens_btop_when_idle() {
    let mut state = menu();
    assert_eq!(state.press_b(), PowerMenuOutcome::OpenBtop);
    assert_eq!(state.click(PowerMenuHit::Btop), PowerMenuOutcome::OpenBtop);
}

#[test]
fn pointer_clicks_follow_the_same_confirmation_flow() {
    let mut state = menu();
    // Row 4 = PowerOff.
    assert_eq!(
        state.click(PowerMenuHit::Action(4)),
        PowerMenuOutcome::Redraw
    );
    assert_eq!(state.pending(), Some(PowerMenuAction::PowerOff));
    // Rows are inert while pending.
    assert_eq!(state.click(PowerMenuHit::Action(0)), PowerMenuOutcome::None);
    assert_eq!(state.click(PowerMenuHit::Cancel), PowerMenuOutcome::Redraw);
    assert_eq!(state.pending(), None);
    assert_eq!(state.click(PowerMenuHit::Confirm), PowerMenuOutcome::None);
    assert_eq!(
        state.click(PowerMenuHit::Action(4)),
        PowerMenuOutcome::Redraw
    );
    assert_eq!(
        state.click(PowerMenuHit::Confirm),
        PowerMenuOutcome::Execute(PowerMenuAction::PowerOff)
    );
    assert_eq!(
        state.click(PowerMenuHit::Action(99)),
        PowerMenuOutcome::None
    );
}

#[test]
fn only_destructive_actions_require_confirmation_and_shutdown_has_alert_block() {
    assert!(!PowerMenuAction::Lock.requires_confirmation());
    assert!(!PowerMenuAction::Suspend.requires_confirmation());
    assert!(PowerMenuAction::Logout.requires_confirmation());
    assert!(PowerMenuAction::Reboot.requires_confirmation());
    assert!(PowerMenuAction::PowerOff.requires_confirmation());
    assert!(PowerMenuAction::PowerOff.uses_alert_block());
    assert!(!PowerMenuAction::Reboot.uses_alert_block());
    assert_eq!(
        PowerMenuAction::PowerOff.confirm_prompt(),
        "¿CONFIRMAR APAGADO?"
    );
}

#[test]
fn hover_changes_are_reported_once() {
    let mut state = menu();
    assert!(state.set_hovered(Some(PowerMenuHit::Btop)));
    assert!(!state.set_hovered(Some(PowerMenuHit::Btop)));
    assert!(state.set_hovered(None));
}

#[test]
fn summary_formats_available_metrics_and_degrades_cleanly() {
    let prev = CpuTimes {
        idle: 100,
        total: 200,
    };
    let curr = CpuTimes {
        idle: 150,
        total: 300,
    };
    let full = ResourceSummary::from_raw(
        Some(prev),
        Some(curr),
        Some(40),
        Some(55),
        Some(7),
        Some("BAT 84%+"),
    );
    assert_eq!(full.text(), "CPU 50%  RAM 40%  GPU 7%  TMP 55C  BAT 84%+");
    let bare = ResourceSummary::from_raw(None, None, None, None, None, None);
    assert_eq!(bare.text(), "CPU --  RAM --  TMP --");
}

#[test]
fn btop_argv_inserts_exec_flag_once() {
    assert_eq!(
        btop_argv("alacritty"),
        Some(vec![
            "alacritty".to_owned(),
            "-e".to_owned(),
            "btop".to_owned()
        ])
    );
    assert_eq!(
        btop_argv("kitty --"),
        Some(vec!["kitty".to_owned(), "--".to_owned(), "btop".to_owned()])
    );
    assert_eq!(btop_argv("   "), None);
}

#[test]
fn draw_is_opaque_and_layout_matches_confirmation_state() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    for scale in [ScaleFactor::default(), ScaleFactor::from_integer(2)] {
        let (w, h) = scale.physical_size(POWER_MENU_WIDTH, POWER_MENU_HEIGHT);
        let mut idle = menu();
        let Ok(mut pixmap) = new_opaque_pixmap(w, h, palette.bg) else {
            return;
        };
        let layout = draw_power_menu(
            &mut pixmap,
            &mut text,
            &idle,
            &palette,
            scale,
            &evoker_core::config::TuiConfig::default(),
        );
        assert_opaque(&pixmap);
        // 5 rows + btop button.
        assert_eq!(layout.regions.len(), 6);
        let btop = layout.regions[5];
        assert_eq!(btop.target, PowerMenuHit::Btop);
        assert!(i64::from(btop.y) + i64::from(btop.h) <= i64::from(h));
        assert_eq!(
            layout.hit_test(btop.x + 2, btop.y + 2),
            Some(PowerMenuHit::Btop)
        );

        select(&mut idle, PowerMenuAction::PowerOff);
        let _ = idle.press_enter();
        let Ok(mut pending_pm) = new_opaque_pixmap(w, h, palette.bg) else {
            return;
        };
        let pending_layout = draw_power_menu(
            &mut pending_pm,
            &mut text,
            &idle,
            &palette,
            scale,
            &evoker_core::config::TuiConfig::default(),
        );
        assert_opaque(&pending_pm);
        assert_eq!(pending_layout.regions.len(), 2);
        assert_eq!(pending_layout.regions[0].target, PowerMenuHit::Confirm);
        assert_eq!(pending_layout.regions[1].target, PowerMenuHit::Cancel);
        assert_ne!(pixmap.data(), pending_pm.data());
    }
}
