//! Settings row activation, inline text editing, and stepper mutation handlers.

use super::*;

impl SettingsState {
    pub(super) fn is_text_row(&self, idx: usize) -> bool {
        let wbase = WidgetKind::ALL.len();
        matches!(
            (self.tab, idx),
            (SettingsTab::General, 0 | 6 | 11)
                | (SettingsTab::Bars, bars_tab::BARS_LAUNCHER_LABEL_ROW)
                | (SettingsTab::Capture, 0)
                | (SettingsTab::Profiles, 0)
        ) || (self.tab == SettingsTab::Widgets
            && (idx == wbase + 2 || idx == wbase + 5 || idx == wbase + 6))
            || (self.tab == SettingsTab::System && system_tab::is_system_text_row(idx))
    }

    pub(super) fn active_text_mut(&mut self) -> Option<&mut String> {
        let wbase = WidgetKind::ALL.len();
        match (self.tab, self.selected) {
            (SettingsTab::General, 0) => Some(&mut self.draft.wallpaper.dir),
            (SettingsTab::General, 6) => Some(&mut self.draft.general.font_primary),
            (SettingsTab::General, 11) => Some(&mut self.draft.general.terminal),
            (SettingsTab::Bars, bars_tab::BARS_LAUNCHER_LABEL_ROW) => {
                Some(&mut self.draft.bars.launcher_label)
            }
            (SettingsTab::Widgets, i) if i == wbase + 2 => Some(&mut self.draft.widgets.ping_host),
            (SettingsTab::Widgets, i) if i == wbase + 5 => Some(&mut self.draft.ai.model),
            (SettingsTab::Widgets, i) if i == wbase + 6 => Some(&mut self.draft.ai.api_key),
            (SettingsTab::Capture, 0) => Some(&mut self.draft.capture.rec_dir),
            (SettingsTab::System, i) => system_tab::system_text_mut(&mut self.draft.system, i),
            (SettingsTab::Profiles, 0) => Some(&mut self.profile_name),
            _ => None,
        }
    }

    pub(super) fn activate_row(&mut self, idx: usize) -> SettingsOutcome {
        self.banner = None;
        if self.is_text_row(idx) {
            self.editing_text = true;
            return SettingsOutcome::Redraw;
        }
        match (self.tab, idx) {
            (SettingsTab::General, 1) => {
                self.draft.palette.mode = match self.draft.palette.mode {
                    PaletteMode::Auto => PaletteMode::Fixed,
                    PaletteMode::Fixed => PaletteMode::Auto,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 2) => {
                self.draft.palette.scheme = cycle_palette_scheme(self.draft.palette.scheme, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 3) => {
                self.draft.palette.profile = cycle_palette_profile(self.draft.palette.profile, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 4) => {
                self.draft.palette.accent = self.draft.palette.accent.cycle(1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 5) => SettingsOutcome::RefreshPalette,
            (SettingsTab::General, 8) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 9) => {
                self.draft.general.lock_on_startup = !self.draft.general.lock_on_startup;
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 10) => {
                self.draft.general.language = self.draft.general.language.cycle(1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::General, 12) => SettingsOutcome::OpenThemedApps,
            (SettingsTab::Bars, i) => {
                bars_tab::activate_bars_row(&mut self.draft.bars, &mut self.bars_target, i)
            }
            (SettingsTab::Widgets, i) if i < WidgetKind::ALL.len() => {
                let kind = WidgetKind::ALL[i];
                toggle_widget_kind(&mut self.draft.widgets.enabled, kind);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 4 => {
                self.draft.ai.provider = self.draft.ai.provider.cycle(1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 7 => {
                self.draft.media.visualizer_in_widget = !self.draft.media.visualizer_in_widget;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 8 => {
                self.draft.media.visualizer_in_bar = !self.draft.media.visualizer_in_bar;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Capture, 1) => {
                self.draft.capture.rec_audio = cycle_rec_audio(self.draft.capture.rec_audio, 1);
                SettingsOutcome::Redraw
            }
            (SettingsTab::Capture, 2) => {
                self.draft.capture.rec_remux_mp4 = !self.draft.capture.rec_remux_mp4;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Idle, i) => idle_tab::activate_idle_row(
                &mut self.draft.idle,
                &mut self.draft.night_light,
                &mut self.draft.gaming,
                i,
            ),
            (SettingsTab::Effects, i) => effects_tab::activate_effects_row(
                &mut self.draft.effects,
                &mut self.draft.wallpaper,
                &mut self.draft.tui,
                &mut self.draft.launcher,
                &mut self.draft.greeter,
                i,
            ),
            (SettingsTab::System, i) => {
                system_tab::activate_system_row(&mut self.draft.system, &mut self.draft.bars, i)
            }
            (SettingsTab::Profiles, 1) => SettingsOutcome::SaveCurrentProfile,
            (SettingsTab::Profiles, 2) => {
                self.export_with_wallpaper = !self.export_with_wallpaper;
                SettingsOutcome::Redraw
            }
            (SettingsTab::Profiles, i) if i >= profiles_tab::PROFILES_FIXED_ROWS => {
                let idx = i - profiles_tab::PROFILES_FIXED_ROWS;
                if idx < self.profiles.len() {
                    self.selected_profile = idx;
                    SettingsOutcome::Redraw
                } else {
                    SettingsOutcome::None
                }
            }
            (SettingsTab::Extras, i) => self.activate_extras_row(i),
            _ => SettingsOutcome::None,
        }
    }

    pub(super) fn step_row(&mut self, idx: usize, dir: i32) -> bool {
        match (self.tab, idx) {
            (SettingsTab::General, 1) => {
                self.draft.palette.mode = match self.draft.palette.mode {
                    PaletteMode::Auto => PaletteMode::Fixed,
                    PaletteMode::Fixed => PaletteMode::Auto,
                };
                self.banner = None;
                true
            }
            (SettingsTab::General, 2) => {
                self.draft.palette.scheme = cycle_palette_scheme(self.draft.palette.scheme, dir);
                self.banner = None;
                true
            }
            (SettingsTab::General, 3) => {
                self.draft.palette.profile = cycle_palette_profile(self.draft.palette.profile, dir);
                self.banner = None;
                true
            }
            (SettingsTab::General, 4) => {
                self.draft.palette.accent = self.draft.palette.accent.cycle(dir);
                self.banner = None;
                true
            }
            (SettingsTab::General, 7) => {
                let next = step_u16(
                    self.draft.general.font_size,
                    dir,
                    FONT_SIZE_MIN,
                    FONT_SIZE_MAX,
                );
                if next != self.draft.general.font_size {
                    self.draft.general.font_size = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::General, 8) => {
                self.draft.general.animations = match self.draft.general.animations {
                    AnimationsMode::Short => AnimationsMode::Off,
                    AnimationsMode::Off => AnimationsMode::Short,
                };
                self.banner = None;
                true
            }
            (SettingsTab::General, 10) => {
                self.draft.general.language = self.draft.general.language.cycle(dir);
                self.banner = None;
                true
            }
            (SettingsTab::Bars, i) => {
                let (handled, changed) =
                    bars_tab::step_bars_row(&mut self.draft.bars, &mut self.bars_target, i, dir);
                if changed {
                    self.banner = None;
                }
                handled
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() => {
                let next = step_u16(
                    self.draft.widgets.pomodoro_work_mins,
                    dir,
                    WIDGET_POMODORO_WORK_MIN,
                    WIDGET_POMODORO_WORK_MAX,
                );
                if next != self.draft.widgets.pomodoro_work_mins {
                    self.draft.widgets.pomodoro_work_mins = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 1 => {
                let next = step_u16(
                    self.draft.widgets.pomodoro_break_mins,
                    dir,
                    WIDGET_POMODORO_BREAK_MIN,
                    WIDGET_POMODORO_BREAK_MAX,
                );
                if next != self.draft.widgets.pomodoro_break_mins {
                    self.draft.widgets.pomodoro_break_mins = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 3 => {
                let next = step_u64(
                    self.draft.widgets.ping_interval_ms,
                    dir,
                    PING_INTERVAL_STEP_MS,
                    WIDGET_PING_INTERVAL_MIN_MS,
                    WIDGET_PING_INTERVAL_MAX_MS,
                );
                if next != self.draft.widgets.ping_interval_ms {
                    self.draft.widgets.ping_interval_ms = next;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 4 => {
                self.draft.ai.provider = self.draft.ai.provider.cycle(dir);
                self.banner = None;
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 7 => {
                self.draft.media.visualizer_in_widget = !self.draft.media.visualizer_in_widget;
                self.banner = None;
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 8 => {
                self.draft.media.visualizer_in_bar = !self.draft.media.visualizer_in_bar;
                self.banner = None;
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 9 => {
                let next = step_u16(
                    u16::from(self.draft.media.visualizer_bars),
                    dir,
                    u16::from(evoker_core::config::VISUALIZER_BARS_MIN),
                    u16::from(evoker_core::config::VISUALIZER_BARS_MAX),
                );
                let next_u8 = u8::try_from(next).unwrap_or(self.draft.media.visualizer_bars);
                if next_u8 != self.draft.media.visualizer_bars {
                    self.draft.media.visualizer_bars = next_u8;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Widgets, i) if i == WidgetKind::ALL.len() + 10 => {
                let next = step_u16(
                    u16::from(self.draft.media.visualizer_fps),
                    dir,
                    u16::from(evoker_core::config::VISUALIZER_FPS_MIN),
                    u16::from(evoker_core::config::VISUALIZER_FPS_MAX),
                );
                let next_u8 = u8::try_from(next).unwrap_or(self.draft.media.visualizer_fps);
                if next_u8 != self.draft.media.visualizer_fps {
                    self.draft.media.visualizer_fps = next_u8;
                    self.banner = None;
                }
                true
            }
            (SettingsTab::Capture, 1) => {
                self.draft.capture.rec_audio = cycle_rec_audio(self.draft.capture.rec_audio, dir);
                self.banner = None;
                true
            }
            (SettingsTab::Idle, i) => {
                let (handled, changed) = idle_tab::step_idle_row(
                    &mut self.draft.idle,
                    &mut self.draft.night_light,
                    &mut self.draft.gaming,
                    i,
                    dir,
                );
                if changed {
                    self.banner = None;
                }
                handled
            }
            (SettingsTab::Effects, i) => {
                let (handled, changed) = effects_tab::step_effects_row(
                    &mut self.draft.effects,
                    &mut self.draft.wallpaper,
                    &mut self.draft.tui,
                    &mut self.draft.launcher,
                    &mut self.draft.greeter,
                    i,
                    dir,
                );
                if changed {
                    self.banner = None;
                }
                handled
            }
            (SettingsTab::System, i) => {
                let handled = system_tab::step_system_row(
                    &mut self.draft.system,
                    &mut self.draft.bars,
                    i,
                    dir,
                );
                if handled {
                    self.banner = None;
                }
                handled
            }
            _ => false,
        }
    }

    pub(super) fn reorder_row(&mut self, idx: usize, dir: i32) -> bool {
        if self.tab == SettingsTab::Bars {
            let moved =
                bars_tab::reorder_bars_row(&mut self.draft.bars, self.bars_target, idx, dir);
            if moved {
                self.banner = None;
            }
            return moved;
        }
        false
    }

    pub(super) fn click_style_tile(&mut self, hit: SettingsHit) -> SettingsOutcome {
        self.editing_text = false;
        self.banner = None;
        match hit {
            SettingsHit::TuiFrame(s) => {
                self.selected = effects_tab::TUI_FRAME_ROW;
                self.draft.tui.frame_style = s;
            }
            SettingsHit::TuiTitle(s) => {
                self.selected = effects_tab::TUI_TITLE_ROW;
                self.draft.tui.title_style = s;
            }
            SettingsHit::LauncherStyle(s) => {
                self.selected = effects_tab::TUI_LAUNCHER_STYLE_ROW;
                self.draft.launcher.style = s;
            }
            SettingsHit::BarAppearance(mode) => {
                self.selected = bars_tab::BARS_APPEARANCE_ROW;
                self.draft.bars.appearance_mode = mode;
            }
            SettingsHit::BarSeparator(style) => {
                self.selected = bars_tab::BARS_SEPARATOR_ROW;
                self.draft.bars.separator_style = style;
            }
            _ => return SettingsOutcome::None,
        }
        SettingsOutcome::Redraw
    }
}
