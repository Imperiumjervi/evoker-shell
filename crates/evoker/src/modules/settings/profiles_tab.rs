//! Dedicated renderer for the `8:PERFILES` tab of `evoker:settings`
//! (create/save by slug, scrollable list, and Apply / Update / Export / Delete actions).

use super::*;

/// Fixed rows above the saved profile list (`0: name`, `1: save current`, `2: include wallpaper`).
pub(super) const PROFILES_FIXED_ROWS: usize = 3;

/// Button actions operating on the currently selected saved profile in `8:PERFILES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileAction {
    Apply,
    Update,
    Export,
    Delete,
}

fn on_off(flag: bool) -> &'static str {
    if flag { "[ON]" } else { "[OFF]" }
}

/// Renders the `8:PERFILES` tab inside the scrollable right settings viewport.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_profiles_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    state: &SettingsState,
    scale: ScaleFactor,
    start_y: i32,
    row_step: i32,
    section_h: u32,
    gap_i: i32,
) -> i32 {
    let mut y = start_y;
    let sel = state.selected();
    let hov = state.hovered();
    let editing = state.is_editing_text();
    let compact_gap = scale.snap_px(3.0).max(2);

    // 1) Save current visual setup under a user-chosen slug.
    y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        y,
        section_h,
        tr_settings(SettingsKey::ProfSecCreate),
        palette,
    )
    .saturating_add(compact_gap);

    let name_editing = sel == 0 && editing;
    let name_val = if name_editing || !state.profile_name().is_empty() {
        state.profile_name()
    } else {
        "cyber-neon"
    };
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        0,
        y,
        tr_settings(SettingsKey::ProfName),
        name_val,
        sel == 0,
        hov == Some(SettingsHit::Row(0)),
        name_editing,
    );
    y = y.saturating_add(row_step);

    let save_val = format_action_value(tr_settings(SettingsKey::BtnSaveProfile));
    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        1,
        y,
        tr_settings(SettingsKey::EffSaveProfile),
        &save_val,
        sel == 1,
        hov == Some(SettingsHit::Row(1)),
        false,
    );
    y = y.saturating_add(row_step);

    draw_key_value_row(
        pixmap,
        text_engine,
        layout,
        ctx,
        2,
        y,
        tr_settings(SettingsKey::ProfIncludeWallpaper),
        on_off(state.export_with_wallpaper()),
        sel == 2,
        hov == Some(SettingsHit::Row(2)),
        false,
    );
    y = y.saturating_add(row_step).saturating_add(gap_i);

    // 2) Saved profiles section + 4 action buttons (`APPLY`, `UPDATE`, `EXPORT`, `DELETE`).
    y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        y,
        section_h,
        tr_settings(SettingsKey::ProfSecSaved),
        palette,
    )
    .saturating_add(compact_gap);

    let has_sel = state.selected_profile().is_some();
    let btn_gap_i = scale.snap_px(5.0).max(3);
    let btn_gap_u = u32::try_from(btn_gap_i).unwrap_or(5);
    let btn_h = px_u32(scale, 26.0, 18);
    let btn_w = ctx
        .content_w
        .saturating_sub(btn_gap_u.saturating_mul(3))
        .saturating_div(4)
        .max(48);
    let btn_w_i = i32::try_from(btn_w).unwrap_or(100);
    let actions = [
        (
            ProfileAction::Apply,
            tr_settings(SettingsKey::ProfBtnApply),
            true,
        ),
        (
            ProfileAction::Update,
            tr_settings(SettingsKey::ProfBtnUpdate),
            false,
        ),
        (
            ProfileAction::Export,
            tr_settings(SettingsKey::ProfBtnExport),
            false,
        ),
        (
            ProfileAction::Delete,
            tr_settings(SettingsKey::ProfBtnDelete),
            false,
        ),
    ];
    for (idx, (action, label, is_primary)) in actions.into_iter().enumerate() {
        let bx = ctx
            .content_x
            .saturating_add(i32::try_from(idx).unwrap_or(0) * (btn_w_i + btn_gap_i));
        let bw = if idx == 3 {
            ctx.content_w
                .saturating_sub((btn_w + btn_gap_u).saturating_mul(3))
        } else {
            btn_w
        };
        let hit = SettingsHit::ProfileAction(action);
        let colors = if !has_sel {
            ctx.disabled
        } else if hov == Some(hit) {
            ctx.hover
        } else if is_primary {
            ctx.focus
        } else {
            ctx.normal
        };
        let shown = truncate_for_width(text_engine, label, bw.saturating_sub(8));
        draw_button(
            pixmap,
            text_engine,
            (bx, y, bw, btn_h),
            &shown,
            colors,
            ctx.border_px,
        );
        layout.regions.push(SettingsHitRegion {
            x: bx,
            y,
            w: bw,
            h: btn_h,
            target: hit,
        });
    }
    y = y
        .saturating_add(i32::try_from(btn_h).unwrap_or(26))
        .saturating_add(gap_i);

    // 3) Scrollable saved profile list.
    let profiles = state.profiles();
    if profiles.is_empty() {
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            ctx.content_x,
            y,
            ctx.row_h,
            tr_settings(SettingsKey::ProfileNone),
            palette.muted,
        );
        return y.saturating_add(i32::try_from(ctx.row_h).unwrap_or(25));
    }

    let active_idx = state.selected_profile_index();
    for (i, slug) in profiles.iter().enumerate() {
        let row_idx = PROFILES_FIXED_ROWS + i;
        let is_active_profile = i == active_idx;
        let badge = if is_active_profile { "[★]" } else { "" };
        draw_key_value_row(
            pixmap,
            text_engine,
            layout,
            ctx,
            row_idx,
            y,
            slug,
            badge,
            sel == row_idx || is_active_profile,
            hov == Some(SettingsHit::Row(row_idx)),
            false,
        );
        y = y.saturating_add(row_step);
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_tab_edits_slug_toggles_wallpaper_and_dispatches_actions() {
        let mut st = SettingsState::new(Config::default());
        assert_eq!(
            st.select_tab(SettingsTab::Profiles),
            SettingsOutcome::Redraw
        );
        assert_eq!(st.tab().prev(), SettingsTab::System);
        assert_eq!(st.tab().next(), SettingsTab::General);

        // Row 0: type profile name slug.
        assert_eq!(st.click(SettingsHit::Row(0)), SettingsOutcome::Redraw);
        assert!(st.is_editing_text());
        assert_eq!(st.push_text("tokyo-neon"), SettingsOutcome::Redraw);
        assert_eq!(st.profile_name(), "tokyo-neon");
        assert_eq!(st.press_activate(), SettingsOutcome::Redraw);
        assert!(!st.is_editing_text());

        // Row 1: Save current triggers SaveCurrentProfile.
        assert_eq!(
            st.click(SettingsHit::Row(1)),
            SettingsOutcome::SaveCurrentProfile
        );

        // Row 2: Include wallpaper toggle.
        assert!(!st.export_with_wallpaper());
        assert_eq!(st.click(SettingsHit::Row(2)), SettingsOutcome::Redraw);
        assert!(st.export_with_wallpaper());

        // Without saved profiles, action buttons are no-ops.
        assert_eq!(
            st.click(SettingsHit::ProfileAction(ProfileAction::Apply)),
            SettingsOutcome::None
        );

        // Populate saved profiles, select second one, and verify Apply/Update/Export/Delete.
        st.set_profiles(vec!["alpha".into(), "beta".into()], None);
        assert_eq!(st.selected_profile(), Some("alpha"));
        assert_eq!(
            st.click(SettingsHit::Row(PROFILES_FIXED_ROWS + 1)),
            SettingsOutcome::Redraw
        );
        assert_eq!(st.selected_profile(), Some("beta"));
        assert_eq!(
            st.click(SettingsHit::ProfileAction(ProfileAction::Apply)),
            SettingsOutcome::ApplySelectedProfile
        );
        assert_eq!(
            st.click(SettingsHit::ProfileAction(ProfileAction::Update)),
            SettingsOutcome::UpdateSelectedProfile
        );
        assert_eq!(
            st.click(SettingsHit::ProfileAction(ProfileAction::Export)),
            SettingsOutcome::ExportSelectedProfile
        );
        assert_eq!(
            st.click(SettingsHit::ProfileAction(ProfileAction::Delete)),
            SettingsOutcome::DeleteSelectedProfile
        );

        // Render 8: PROFILES and verify all 4 action buttons are hit-testable inside viewport.
        let mut log = Vec::new();
        let mut text = TextEngine::load_default(&mut log).expect("text engine");
        let palette = Palette::default_fixed();
        let scale = ScaleFactor::default();
        let mut pm = Pixmap::new(SETTINGS_WIDTH, SettingsTab::Profiles.preferred_height())
            .expect("profiles pixmap");
        let layout = draw_settings(&mut pm, &mut text, &st, &palette, scale);
        for act in [
            ProfileAction::Apply,
            ProfileAction::Update,
            ProfileAction::Export,
            ProfileAction::Delete,
        ] {
            let r = layout
                .regions
                .iter()
                .find(|reg| reg.target == SettingsHit::ProfileAction(act))
                .expect("profile action button");
            assert_eq!(
                layout.hit_test(r.x + 2, r.y + 2),
                Some(SettingsHit::ProfileAction(act))
            );
        }
    }
}
