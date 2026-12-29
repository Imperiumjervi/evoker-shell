//! Dedicated `9: EXTRAS` tab renderer & state helpers for `evoker:settings`.
//!
//! Lists optional Evoker components (`rmpc` + `on_song_change`, `SDDM`, `Spotify/Spicetify`,
//! `fastfetch`, `lazy.nvim`, `Apps TUI Bundle`) with status badges and non-blocking action buttons.

use super::*;
use crate::extras::{ExtraId, ExtraOp, ExtraSnapshotItem, ExtraStatus};

/// Total rows in `9: EXTRAS`: one card per [`ExtraId`] plus the `rmpc` `on_song_change` toggle.
pub(super) const EXTRAS_ROW_COUNT: usize = ExtraId::ALL.len() + 1;
/// Row index of the optional `on_song_change` toggle for `rmpc`.
pub(super) const EXTRAS_RMPC_HOOK_ROW: usize = 1;

impl SettingsState {
    #[must_use]
    pub fn extras(&self) -> &[ExtraSnapshotItem] {
        &self.extras
    }

    pub fn set_extras(&mut self, items: Vec<ExtraSnapshotItem>) {
        self.extras = items;
    }

    #[must_use]
    pub const fn extras_busy(&self) -> bool {
        self.extras_busy
    }

    pub fn set_extras_busy(&mut self, busy: bool) {
        self.extras_busy = busy;
    }

    pub(super) fn activate_extras_row(&self, idx: usize) -> SettingsOutcome {
        if self.extras_busy {
            return SettingsOutcome::None;
        }
        if idx == EXTRAS_RMPC_HOOK_ROW {
            let cur = self
                .extras
                .iter()
                .find(|e| e.id == ExtraId::Rmpc)
                .is_some_and(|e| e.rmpc_on_song_change);
            return SettingsOutcome::RunExtraOp(ExtraOp::ToggleRmpcHook(!cur));
        }
        let extra_idx = if idx == 0 { 0 } else { idx.saturating_sub(1) };
        let Some(item) = self.extras.get(extra_idx) else {
            return SettingsOutcome::None;
        };
        let op = match item.status {
            ExtraStatus::Installed => ExtraOp::Reinstall(item.id),
            ExtraStatus::NotInstalled | ExtraStatus::MissingDep(_) => ExtraOp::Install(item.id),
        };
        SettingsOutcome::RunExtraOp(op)
    }
}

/// Renders the `9: EXTRAS` tab cleanly for `1366×768` and above.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn draw_extras_tab(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut SettingsLayout,
    ctx: DrawCtx,
    palette: &Palette,
    state: &SettingsState,
    scale: ScaleFactor,
    start_y: i32,
    section_h: u32,
) -> i32 {
    let mut y = draw_section_header(
        pixmap,
        text_engine,
        ctx,
        start_y,
        section_h,
        tr_settings(SettingsKey::ExtrasSecTitle),
        palette,
    )
    .saturating_add(scale.snap_px(6.0).max(3));

    let sel = state.selected();
    let hov = state.hovered();
    let busy = state.extras_busy();
    let card_h = px_u32(scale, 54.0, 44);
    let hook_h = px_u32(scale, 24.0, 20);
    let btn_h = px_u32(scale, 22.0, 18);
    let gap = scale.snap_px(6.0).max(4);
    let pad = ctx.pad_i;
    let line_h = px_u32(scale, 20.0, 16);

    let items: Vec<ExtraSnapshotItem> = if state.extras().is_empty() {
        ExtraId::ALL
            .into_iter()
            .map(|id| ExtraSnapshotItem {
                id,
                status: ExtraStatus::NotInstalled,
                rmpc_on_song_change: false,
            })
            .collect()
    } else {
        state.extras().to_vec()
    };

    for (idx, item) in items.iter().enumerate() {
        let row_idx = if idx == 0 { 0 } else { idx + 1 };
        let focused = sel == row_idx;
        let hovered = hov == Some(SettingsHit::Row(row_idx));
        let colors = if focused {
            ctx.focus
        } else if hovered {
            ctx.hover
        } else {
            ctx.normal
        };

        fill_rect(pixmap, ctx.content_x, y, ctx.content_w, card_h, colors.bg);
        stroke_rect_border(
            pixmap,
            ctx.content_x,
            y,
            ctx.content_w,
            card_h,
            ctx.border_px,
            colors.border,
        );
        if focused {
            fill_rect(
                pixmap,
                ctx.content_x,
                y,
                ctx.focus_bar_px,
                card_h,
                colors.border,
            );
        }

        let text_x = ctx
            .content_x
            .saturating_add(i32::try_from(ctx.focus_bar_px).unwrap_or(2))
            .saturating_add(pad);
        let status_label = match item.status {
            ExtraStatus::Installed => tr_settings(SettingsKey::ExtrasStatusInstalled).to_owned(),
            ExtraStatus::NotInstalled => {
                tr_settings(SettingsKey::ExtrasStatusNotInstalled).to_owned()
            }
            ExtraStatus::MissingDep(dep) => format!(
                "{} ({dep})",
                tr_settings(SettingsKey::ExtrasStatusMissingDep)
            ),
        };
        let status_fg = match item.status {
            ExtraStatus::Installed => palette.accent2,
            ExtraStatus::NotInstalled => palette.muted,
            ExtraStatus::MissingDep(_) => palette.accent1,
        };

        // Top row inside card: Name + status badge on left, action buttons on right.
        let top_y = y.saturating_add(3);
        let title_str = item.id.display_name();
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            text_x,
            top_y,
            line_h,
            title_str,
            colors.fg,
        );
        let name_w = i32::try_from(text_engine.measure_line_width(title_str)).unwrap_or(80);
        let badge_x = text_x.saturating_add(name_w).saturating_add(pad);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            badge_x,
            top_y,
            line_h,
            &status_label,
            status_fg,
        );

        // Right-aligned action buttons: [INSTALL] or [REINSTALL] + [REMOVE].
        let btn_y = y.saturating_add(3);
        let mut cursor_right = ctx
            .content_x
            .saturating_add(i32::try_from(ctx.content_w).unwrap_or(400))
            .saturating_sub(pad);

        let buttons: Vec<(SettingsHit, &str)> = if item.status == ExtraStatus::Installed {
            vec![
                (
                    SettingsHit::ExtraRemove(item.id),
                    tr_settings(SettingsKey::ExtrasBtnRemove),
                ),
                (
                    SettingsHit::ExtraReinstall(item.id),
                    tr_settings(SettingsKey::ExtrasBtnReinstall),
                ),
            ]
        } else {
            vec![(
                SettingsHit::ExtraInstall(item.id),
                tr_settings(SettingsKey::ExtrasBtnInstall),
            )]
        };

        layout.regions.push(SettingsHitRegion {
            x: ctx.content_x,
            y,
            w: ctx.content_w,
            h: card_h,
            target: SettingsHit::Row(row_idx),
        });

        for (hit, label) in buttons {
            let bw = text_engine
                .measure_line_width(label)
                .saturating_add(14)
                .max(76);
            let bw_i = i32::try_from(bw).unwrap_or(76);
            let bx = cursor_right.saturating_sub(bw_i);
            let bcol = if busy {
                ctx.disabled
            } else if hov == Some(hit) {
                ctx.hover
            } else {
                ctx.normal
            };
            draw_button(
                pixmap,
                text_engine,
                (bx, btn_y, bw, btn_h),
                label,
                bcol,
                ctx.border_px,
            );
            layout.regions.push(SettingsHitRegion {
                x: bx,
                y: btn_y,
                w: bw,
                h: btn_h,
                target: hit,
            });
            cursor_right = bx.saturating_sub(4);
        }

        // Bottom row inside card: concise description.
        let desc_y = y.saturating_add(i32::try_from(line_h).unwrap_or(20) + 6);
        let desc_max_w = ctx
            .content_w
            .saturating_sub(u32::try_from(pad * 2).unwrap_or(16));
        let desc = truncate_for_width(text_engine, item.id.description(), desc_max_w);
        let _ = draw_text_in_band(
            pixmap,
            text_engine,
            text_x,
            desc_y,
            line_h,
            &desc,
            palette.muted,
        );

        y = y
            .saturating_add(i32::try_from(card_h).unwrap_or(54))
            .saturating_add(gap);

        // Optional `on_song_change` toggle directly beneath `rmpc`.
        if item.id == ExtraId::Rmpc {
            let hook_ctx = DrawCtx {
                row_h: hook_h,
                ..ctx
            };
            let hook_val = if item.rmpc_on_song_change {
                "[ON]"
            } else {
                "[OFF]"
            };
            draw_key_value_row(
                pixmap,
                text_engine,
                layout,
                hook_ctx,
                EXTRAS_RMPC_HOOK_ROW,
                y,
                tr_settings(SettingsKey::ExtrasRmpcOnSongChange),
                hook_val,
                sel == EXTRAS_RMPC_HOOK_ROW,
                hov == Some(SettingsHit::Row(EXTRAS_RMPC_HOOK_ROW)),
                false,
            );
            y = y
                .saturating_add(i32::try_from(hook_h).unwrap_or(24))
                .saturating_add(gap);
        }
    }

    y
}

#[cfg(test)]
mod tests {
    use evoker_core::config::Config;
    use evoker_core::palette::Palette;

    use super::*;
    use crate::modules::settings::{SETTINGS_WIDTH, SettingsTab, draw_settings};
    use crate::render::{Pixmap, TextEngine};
    use crate::wayland::output::ScaleFactor;

    #[test]
    fn extras_remove_and_reinstall_buttons_win_over_card_row_in_hit_test() {
        let mut log = Vec::new();
        let Ok(mut text) = TextEngine::load_default(&mut log) else {
            return;
        };
        let mut state = SettingsState::new(Config::default());
        state.set_extras(vec![ExtraSnapshotItem {
            id: ExtraId::Rmpc,
            status: ExtraStatus::Installed,
            rmpc_on_song_change: false,
        }]);
        let _ = state.select_tab(SettingsTab::Extras);

        let h = SettingsTab::Extras.preferred_height();
        let mut pixmap = Pixmap::new(SETTINGS_WIDTH, h).expect("alloc extras pixmap");
        let layout = draw_settings(
            &mut pixmap,
            &mut text,
            &state,
            &Palette::default_fixed(),
            ScaleFactor::default(),
        );

        let remove_region = layout
            .regions
            .iter()
            .find(|r| r.target == SettingsHit::ExtraRemove(ExtraId::Rmpc))
            .expect("ExtraRemove button region must be recorded");
        assert_eq!(
            layout.hit_test(
                remove_region.x + i32::try_from(remove_region.w / 2).unwrap_or(1),
                remove_region.y + i32::try_from(remove_region.h / 2).unwrap_or(1),
            ),
            Some(SettingsHit::ExtraRemove(ExtraId::Rmpc)),
            "clicking [REMOVE] must hit ExtraRemove, not the parent Row"
        );
    }
}
