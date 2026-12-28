//! `KeyboardHandler` implementation and overlay/modal keyboard navigation.

use super::*;

impl WaylandState {
    pub(super) fn handle_key_press(
        &mut self,
        keyboard: &wl_keyboard::WlKeyboard,
        event: &KeyEvent,
        serial: u32,
    ) {
        self.last_key_serial = serial;

        if self.session_lock.is_some() {
            self.handle_lock_key_press(event);
            return;
        }

        if self.greeter.is_some() {
            self.close_greeter();
            return;
        }

        if self.handle_themed_apps_key(event) {
            return;
        }
        if self.handle_system_modals_key(event) {
            return;
        }

        if self.settings.is_some() {
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;
            let plain = !ctrl && !alt && !logo;
            let outcome = self.settings.as_mut().map_or(SettingsOutcome::None, |s| {
                if ctrl && !alt && !logo && matches!(event.keysym, Keysym::s | Keysym::S) {
                    return s.state.press_save();
                }
                if s.state.is_editing_text() {
                    match event.keysym {
                        Keysym::Escape => s.state.press_escape(),
                        Keysym::Return | Keysym::KP_Enter => s.state.press_activate(),
                        Keysym::BackSpace => s.state.backspace(),
                        Keysym::u | Keysym::U if ctrl && !alt && !logo => {
                            s.state.clear_active_text()
                        }
                        Keysym::v | Keysym::V if ctrl && !alt && !logo => {
                            if let Some(clip) = self.clipboard_history.latest() {
                                s.state.push_text(clip.trim())
                            } else {
                                SettingsOutcome::None
                            }
                        }
                        _ if plain => event
                            .utf8
                            .as_deref()
                            .map_or(SettingsOutcome::None, |u| s.state.push_text(u)),
                        _ => SettingsOutcome::None,
                    }
                } else {
                    match event.keysym {
                        Keysym::Escape => s.state.press_escape(),
                        Keysym::Up => s.state.move_up(),
                        Keysym::Down => s.state.move_down(),
                        Keysym::Left => s.state.press_left(),
                        Keysym::Right => s.state.press_right(),
                        Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                            s.state.press_activate()
                        }
                        _ if plain => match event.utf8.as_deref() {
                            Some("1") => s.state.select_tab(SettingsTab::General),
                            Some("2") => s.state.select_tab(SettingsTab::Bars),
                            Some("3") => s.state.select_tab(SettingsTab::Widgets),
                            Some("4") => s.state.select_tab(SettingsTab::Capture),
                            Some("5") => s.state.select_tab(SettingsTab::Idle),
                            Some("6") => s.state.select_tab(SettingsTab::Effects),
                            Some("7") => s.state.select_tab(SettingsTab::System),
                            Some("8") => s.state.select_tab(SettingsTab::Profiles),
                            Some("9") => s.state.select_tab(SettingsTab::Extras),
                            _ => SettingsOutcome::None,
                        },
                        _ => SettingsOutcome::None,
                    }
                }
            });
            self.apply_settings_outcome(outcome);
            return;
        }

        if self.power_menu.is_some() {
            let plain = !self.keyboard_modifiers.ctrl
                && !self.keyboard_modifiers.alt
                && !self.keyboard_modifiers.logo;
            let outcome = self
                .power_menu
                .as_mut()
                .map_or(PowerMenuOutcome::None, |m| match event.keysym {
                    Keysym::Escape => m.state.press_escape(),
                    Keysym::Up => m.state.move_up(),
                    Keysym::Down => m.state.move_down(),
                    Keysym::Return | Keysym::KP_Enter => m.state.press_enter(),
                    Keysym::b | Keysym::B if plain => m.state.press_b(),
                    _ => PowerMenuOutcome::None,
                });
            self.apply_power_menu_outcome(outcome);
            return;
        }

        if self.tray_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_tray_popup(),
                Keysym::Up => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut popup) = self.tray_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self.tray_popup.as_ref().and_then(|p| p.state.activate());
                    if let Some(action) = chosen {
                        self.apply_tray_popup_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.quick_panel.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_quick_panel(),
                Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.quick_panel
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    let chosen = self.quick_panel.as_ref().and_then(|p| p.state.activate());
                    if let Some(action) = chosen {
                        self.apply_quick_panel_action(action);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.power_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_power_popup(),
                Keysym::Up => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut popup) = self.power_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self.power_popup.as_ref().and_then(|p| p.state.activate());
                    if chosen.is_some() {
                        self.apply_power_popup_selection(chosen);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.media_popup.is_some() {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            match event.keysym {
                Keysym::Escape => self.close_media_popup(),
                Keysym::Left | Keysym::h => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.move_left(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right | Keysym::Tab => {
                    if let Some(ref mut popup) = self.media_popup
                        && popup.state.move_right(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::l | Keysym::L => {
                    if mask.lyrics {
                        let _ = self.open_lyrics_popup();
                    } else if event.keysym == Keysym::l
                        && let Some(ref mut popup) = self.media_popup
                        && popup.state.move_right(mask)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::space => {
                    let _ = self.dispatch_media_control(MediaControl::PlayPause);
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let chosen = self
                        .media_popup
                        .as_ref()
                        .and_then(|p| p.state.activate(mask));
                    if let Some(control) = chosen {
                        let _ = self.dispatch_media_control(control);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.lyrics_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_lyrics_popup(),
                Keysym::m | Keysym::M => {
                    let _ = self.open_media_popup();
                }
                Keysym::Down | Keysym::j => self.scroll_lyrics_plain(1),
                Keysym::Up | Keysym::k => self.scroll_lyrics_plain(-1),
                Keysym::Page_Down => self.scroll_lyrics_plain(8),
                Keysym::Page_Up => self.scroll_lyrics_plain(-8),
                Keysym::Home => self.scroll_lyrics_plain(i32::MIN / 2),
                Keysym::End => self.scroll_lyrics_plain(i32::MAX / 2),
                _ => {}
            }
            return;
        }

        if self.calendar_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_calendar_popup(),
                Keysym::Left | Keysym::h => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.prev_month();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right | Keysym::l => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.next_month();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Page_Up | Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.prev_year();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Page_Down | Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.state.next_year();
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::t | Keysym::T => {
                    if let Some(ref mut popup) = self.calendar_popup
                        && popup.state.go_today()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::r | Keysym::R => {
                    self.trigger_weather_fetch(true);
                }
                _ => {}
            }
            return;
        }

        if self.audio_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_audio_popup(),
                Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.audio_popup
                        && popup.state.move_up()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.audio_popup
                        && popup.state.move_down()
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Left | Keysym::h => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    match row {
                        Some(0) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_volume(-SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(1) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_mic_volume(-SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(2) => {
                            if let Some(cur) =
                                self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                            {
                                let next = apply_brightness_delta(cur, -SLIDER_STEP_PERCENT);
                                if let Some(applied) = apply_system_brightness_percent(next)
                                    && let Some(ref mut popup) = self.audio_popup
                                {
                                    popup.state.brightness = Some(applied);
                                    popup.surface.redraw.mark_dirty();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Keysym::Right | Keysym::l => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    match row {
                        Some(0) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_volume(SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(1) => {
                            if let Some(ref audio) = self.audio_handle {
                                audio.adjust_mic_volume(SLIDER_STEP_PERCENT);
                            }
                        }
                        Some(2) => {
                            if let Some(cur) =
                                self.audio_popup.as_ref().and_then(|p| p.state.brightness)
                            {
                                let next = apply_brightness_delta(cur, SLIDER_STEP_PERCENT);
                                if let Some(applied) = apply_system_brightness_percent(next)
                                    && let Some(ref mut popup) = self.audio_popup
                                {
                                    popup.state.brightness = Some(applied);
                                    popup.surface.redraw.mark_dirty();
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Keysym::m | Keysym::M => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    if let Some(ref audio) = self.audio_handle {
                        if row == Some(1) {
                            audio.toggle_mic_mute();
                        } else {
                            audio.toggle_mute();
                        }
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                    let row = self.audio_popup.as_ref().map(|p| p.state.focused_row);
                    if row == Some(0) {
                        if let Some(ref audio) = self.audio_handle {
                            audio.toggle_mute();
                        }
                    } else if row == Some(1) {
                        if let Some(ref audio) = self.audio_handle {
                            audio.toggle_mic_mute();
                        }
                    } else if let Some(sink_name) = self
                        .audio_popup
                        .as_ref()
                        .and_then(|p| p.state.focused_sink_name().map(str::to_owned))
                        && let Some(ref audio) = self.audio_handle
                    {
                        audio.set_default_sink(sink_name);
                    } else if let Some(source_name) = self
                        .audio_popup
                        .as_ref()
                        .and_then(|p| p.state.focused_source_name().map(str::to_owned))
                        && let Some(ref audio) = self.audio_handle
                    {
                        audio.set_default_source(source_name);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.notif_history_popup.is_some() {
            let len = self.notif_history.len();
            match event.keysym {
                Keysym::Escape => self.close_notif_history_popup(),
                Keysym::Up | Keysym::k => {
                    if let Some(ref mut popup) = self.notif_history_popup
                        && popup.state.move_up(len)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down | Keysym::j => {
                    if let Some(ref mut popup) = self.notif_history_popup
                        && popup.state.move_down(len)
                    {
                        popup.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter | Keysym::c | Keysym::C => {
                    if let Some(idx) = self.notif_history_popup.as_ref().map(|p| p.state.selected) {
                        self.copy_selected_notif_history(idx);
                    }
                }
                Keysym::d | Keysym::D | Keysym::Delete => {
                    if let Some(idx) = self.notif_history_popup.as_ref().map(|p| p.state.selected) {
                        self.dismiss_notif_history_entry(idx);
                    }
                }
                _ => {}
            }
            return;
        }

        if self.metrics_popup.is_some() {
            match event.keysym {
                Keysym::Escape => self.close_metrics_popup(),
                Keysym::b | Keysym::B => {
                    if let Some(argv) = btop_argv(&self.config.general.terminal) {
                        let _ = spawn_detached(&argv, None);
                    }
                    self.close_metrics_popup();
                }
                _ => {}
            }
            return;
        }

        if self.launcher.is_some() {
            let keysym = event.keysym;
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;

            match keysym {
                Keysym::Escape => {
                    self.close_launcher();
                }
                Keysym::Tab => {
                    if let Some(ref mut launcher) = self.launcher {
                        launcher.state.toggle_tab();
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::ISO_Left_Tab => {
                    if let Some(ref mut launcher) = self.launcher {
                        launcher.state.toggle_tab_prev();
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Up => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_up()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Down => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_down()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Left => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_left()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Right => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_right()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::p | Keysym::P if ctrl && !alt && !logo => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_up()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::n | Keysym::N if ctrl && !alt && !logo => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.move_down()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::BackSpace => {
                    if let Some(ref mut launcher) = self.launcher
                        && launcher.state.backspace()
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    let selection = self.launcher.as_ref().and_then(|l| l.state.activate());
                    let seat_id = self
                        .keyboards
                        .iter()
                        .find(|(_, kb)| kb.id() == keyboard.id())
                        .map(|(seat_id, _)| seat_id.clone());
                    self.execute_launcher_selection(
                        selection,
                        seat_id.as_ref(),
                        self.last_key_serial,
                    );
                }
                _ => {
                    if !ctrl
                        && !alt
                        && !logo
                        && let Some(ref utf8) = event.utf8
                        && let Some(ref mut launcher) = self.launcher
                        && launcher.state.push_text(utf8)
                    {
                        launcher.surface.redraw.mark_dirty();
                    }
                }
            }
            return;
        }

        let keysym = event.keysym;
        if self.gallery.is_some() {
            let plain = !self.keyboard_modifiers.ctrl
                && !self.keyboard_modifiers.alt
                && !self.keyboard_modifiers.logo;
            match keysym {
                Keysym::Left | Keysym::h | Keysym::H => {
                    self.gallery_step_left();
                }
                Keysym::Right | Keysym::l | Keysym::L => {
                    self.gallery_step_right();
                }
                Keysym::Tab | Keysym::ISO_Left_Tab => {
                    self.gallery_cycle_filter();
                }
                Keysym::f | Keysym::F if plain => {
                    self.gallery_toggle_favorite();
                }
                Keysym::Return | Keysym::KP_Enter => {
                    self.apply_gallery_selection();
                }
                Keysym::Escape => {
                    self.close_gallery();
                }
                _ if plain => match event.utf8.as_deref() {
                    Some("1") => {
                        self.gallery_set_filter(crate::modules::gallery::GalleryFilter::All)
                    }
                    Some("2") => {
                        self.gallery_set_filter(crate::modules::gallery::GalleryFilter::Images)
                    }
                    Some("3") => {
                        self.gallery_set_filter(crate::modules::gallery::GalleryFilter::Gifs)
                    }
                    Some("4") => {
                        self.gallery_set_filter(crate::modules::gallery::GalleryFilter::Live)
                    }
                    Some("5") => {
                        self.gallery_set_filter(crate::modules::gallery::GalleryFilter::Favorites)
                    }
                    _ => {}
                },
                _ => {}
            }
            return;
        }

        if self.handle_ai_widget_key(event) {
            return;
        }

        if self.notes_widget.is_some() && self.notes_state.focused {
            let ctrl = self.keyboard_modifiers.ctrl;
            let alt = self.keyboard_modifiers.alt;
            let logo = self.keyboard_modifiers.logo;
            match keysym {
                Keysym::BackSpace => {
                    if self.notes_state.pop_draft_char()
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Return | Keysym::KP_Enter => {
                    if self.notes_state.commit_draft() {
                        self.save_notes_state();
                    }
                    if let Some(ref mut w) = self.notes_widget {
                        w.surface.redraw.mark_dirty();
                    }
                }
                Keysym::Escape => {
                    if !self.notes_state.draft.is_empty() {
                        self.notes_state.draft.clear();
                        if let Some(ref mut w) = self.notes_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
                _ => {
                    if !ctrl
                        && !alt
                        && !logo
                        && let Some(ref utf8) = event.utf8
                        && self.notes_state.push_draft_text(utf8)
                        && let Some(ref mut w) = self.notes_widget
                    {
                        w.surface.redraw.mark_dirty();
                    }
                }
            }
        }
    }
}

impl KeyboardHandler for WaylandState {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.keyboard_focus_surface = Some(surface.id());
        if let Some(ref mut w) = self.notes_widget
            && w.surface.matches_wl_surface(surface)
        {
            self.notes_state.focused = true;
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.ai_widget.surface
            && w.surface.matches_wl_surface(surface)
        {
            self.ai_widget.state.focused = true;
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut lock_session) = self.session_lock
            && let Some(&focused_id) = lock_session
                .surfaces
                .iter()
                .find(|(_, entry)| entry.matches_wl_surface(surface))
                .map(|(id, _)| id)
            && lock_session.primary_output_id != focused_id
        {
            lock_session.primary_output_id = focused_id;
            for entry in lock_session.surfaces.values_mut() {
                entry.redraw.mark_dirty();
            }
        }
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.keyboard_focus_surface.as_ref() == Some(&surface.id()) {
            self.keyboard_focus_surface = None;
        }
        if let Some(ref mut w) = self.notes_widget
            && w.surface.matches_wl_surface(surface)
        {
            self.notes_state.focused = false;
            w.surface.redraw.mark_dirty();
        }
        if let Some(ref mut w) = self.ai_widget.surface
            && w.surface.matches_wl_surface(surface)
        {
            self.ai_widget.state.focused = false;
            w.surface.redraw.mark_dirty();
        }
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_press(keyboard, &event, serial);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        keyboard: &wl_keyboard::WlKeyboard,
        serial: u32,
        event: KeyEvent,
    ) {
        self.handle_key_press(keyboard, &event, serial);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.keyboard_modifiers = modifiers;
        if let Some(ref mut lock_session) = self.session_lock
            && lock_session.state.set_caps_lock(modifiers.caps_lock)
        {
            let primary = lock_session.primary_output_id;
            if let Some(entry) = lock_session.surfaces.get_mut(&primary) {
                entry.redraw.mark_dirty();
            }
        }
    }
}
