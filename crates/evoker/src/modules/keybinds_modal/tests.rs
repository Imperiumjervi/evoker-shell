use crate::render::Pixmap;
use evoker_core::config::SystemConfig;
use evoker_core::palette::Palette;

use super::*;
use crate::sources::niri_binds_parser::DiscoveredBind;

fn sample_discovered() -> Vec<DiscoveredBind> {
    vec![
        DiscoveredBind {
            key: "Mod+Shift+B".to_owned(),
            label: "Abrir navegador".to_owned(),
            action: "spawn \"brave\"".to_owned(),
            source: "Niri",
        },
        DiscoveredBind {
            key: "Mod+1".to_owned(),
            label: "Ir al espacio 1".to_owned(),
            action: "focus-workspace 1".to_owned(),
            source: "Niri",
        },
    ]
}

#[test]
fn keybinds_shows_all_discovered_adds_custom_and_promotes_niri_binds() {
    let mut state = KeybindsState::new(SystemConfig::default(), sample_discovered());
    // 16 built-ins + 2 discovered = 18
    assert_eq!(state.visible_rows().len(), 18);

    // Filter by search
    assert_eq!(state.start_search(), KeybindsOutcome::Redraw);
    assert_eq!(state.push_text("brave"), KeybindsOutcome::Redraw);
    assert_eq!(state.visible_rows().len(), 1);
    assert_eq!(state.press_escape(), KeybindsOutcome::Redraw);
    assert_eq!(state.press_escape(), KeybindsOutcome::Redraw); // clears search
    assert_eq!(state.visible_rows().len(), 18);

    // Add a custom shortcut and edit all 3 fields
    assert_eq!(state.add_custom_bind(), KeybindsOutcome::Redraw);
    assert_eq!(state.edit_target(), EditTarget::Key);
    assert_eq!(state.push_text("G"), KeybindsOutcome::Redraw);
    assert_eq!(state.press_tab(), KeybindsOutcome::Redraw);
    assert_eq!(state.edit_target(), EditTarget::Label);
    assert_eq!(state.press_tab(), KeybindsOutcome::Redraw);
    assert_eq!(state.edit_target(), EditTarget::Action);
    assert_eq!(state.push_text("gimp"), KeybindsOutcome::Redraw);
    assert_eq!(state.draft().custom_binds.len(), 1);
    assert_eq!(state.draft().custom_binds[0].key, "Mod+G");
    assert_eq!(state.draft().custom_binds[0].action, "gimp");

    // Delete custom shortcut
    assert_eq!(state.delete_custom_bind(0), KeybindsOutcome::Redraw);
    assert!(state.draft().custom_binds.is_empty());
}

#[test]
fn keybinds_render_exposes_categories_search_editor_and_footer() {
    let Ok(mut te) = TextEngine::load_default(&mut std::io::sink()) else {
        return;
    };
    let state = KeybindsState::new(SystemConfig::default(), sample_discovered());
    let mut pixmap = Pixmap::new(KEYBINDS_WIDTH, KEYBINDS_HEIGHT).expect("pixmap");
    let layout = draw_keybinds_modal(
        &mut pixmap,
        &mut te,
        &state,
        &Palette::fallback_accessible(),
        ScaleFactor::default(),
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == KeybindsHit::SearchBox)
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == KeybindsHit::AddCustom)
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == KeybindsHit::EditKey)
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == KeybindsHit::EditAction)
    );
    assert!(
        layout
            .regions
            .iter()
            .any(|r| r.target == KeybindsHit::SaveApply)
    );
}
