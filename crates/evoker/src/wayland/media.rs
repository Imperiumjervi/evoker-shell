//! `evoker:media`, `evoker:lyrics`, MPRIS events, and on-demand HTTP client dispatch.

use super::*;

impl WaylandState {
    pub(super) fn draw_media_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut popup) = self.media_popup else {
            return Ok(());
        };
        if !popup.surface.redraw.is_dirty() {
            return Ok(());
        }
        let player = self.mpris.active_player();
        let now = Instant::now();
        let position_us = player.map_or(0, |p| p.extrapolated_position_us(now));
        let lyrics_enabled = self.config.lyrics.enabled;
        let cover = popup.cover.as_deref();
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_media_popup(
                    pixmap,
                    &mut self.text_engine,
                    &MediaPopupView {
                        player,
                        position_us,
                        cover,
                        lyrics_enabled,
                        state,
                    },
                    &self.palette,
                    scale,
                );
            },
        )
    }

    pub(super) fn draw_lyrics_popup_if_dirty(&mut self) -> Result<(), WaylandError> {
        let opacity = self.popups_opacity();
        let Some(ref mut popup) = self.lyrics_popup else {
            return Ok(());
        };
        if !popup.surface.redraw.is_dirty() {
            return Ok(());
        }
        let player = self.mpris.active_player();
        let now = Instant::now();
        let active_line = match (&popup.status, player) {
            (LyricsStatus::Synced { lines, .. }, Some(p)) => {
                let pos_ms = p.extrapolated_position_us(now) / 1000;
                synced_line_at(lines, pos_ms).active_index
            }
            _ => None,
        };
        let track_title = player.map(|p| p.metadata.title.as_str());
        let track_artist = player.map(|p| p.metadata.artist.as_str());
        let status = &popup.status;
        let state = &popup.state;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut popup.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                popup.layout = draw_lyrics_popup(
                    pixmap,
                    &mut self.text_engine,
                    &LyricsPopupView {
                        track_title,
                        track_artist,
                        status,
                        active_line,
                        state,
                    },
                    &self.palette,
                    scale,
                );
            },
        )
    }

    pub(super) fn media_popup_bottom_margin(&self) -> i32 {
        self.effective_bottom_bar_inset()
            .saturating_add(MEDIA_POPUP_BOTTOM_GAP)
    }

    pub(super) fn lyrics_popup_bottom_margin(&self) -> i32 {
        self.effective_bottom_bar_inset()
            .saturating_add(LYRICS_POPUP_BOTTOM_GAP)
    }

    pub(super) fn send_mpris_command(&self, cmd: MprisCommand) -> bool {
        if let Some(ref handle) = self.session_bus_handle {
            handle.send(SessionBusCommand::Mpris(cmd));
            true
        } else {
            false
        }
    }

    pub(super) fn handle_media_ipc(&mut self, action: MediaAction) -> IpcResponse {
        match action {
            MediaAction::Toggle => {
                if self.media_popup.is_some() {
                    self.close_media_popup();
                    IpcResponse::visible(false)
                } else {
                    match self.open_media_popup() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
            MediaAction::PlayPause => self.dispatch_media_control(MediaControl::PlayPause),
            MediaAction::Next => self.dispatch_media_control(MediaControl::Next),
            MediaAction::Prev => self.dispatch_media_control(MediaControl::Prev),
        }
    }

    pub(super) fn handle_lyrics_ipc(&mut self, action: LyricsAction) -> IpcResponse {
        match action {
            LyricsAction::Toggle => {
                if self.lyrics_popup.is_some() {
                    self.close_lyrics_popup();
                    IpcResponse::visible(false)
                } else {
                    match self.open_lyrics_popup() {
                        Ok(()) => IpcResponse::visible(true),
                        Err(err) => IpcResponse::error(err),
                    }
                }
            }
        }
    }

    pub(super) fn dispatch_media_control(&mut self, control: MediaControl) -> IpcResponse {
        if control == MediaControl::Lyrics {
            return match self.open_lyrics_popup() {
                Ok(()) => IpcResponse::visible(true),
                Err(err) => IpcResponse::error(err),
            };
        }
        let Some(player) = self.mpris.active_player() else {
            return IpcResponse::error("unavailable");
        };
        let mask = MediaControlMask::from_player(Some(player), self.config.lyrics.enabled);
        if !mask.is_enabled(control) {
            return IpcResponse::error("unavailable");
        }
        let bus_name = player.bus_name.clone();
        let cmd = match control {
            MediaControl::PlayPause => MprisCommand::PlayPause { bus_name },
            MediaControl::Next => MprisCommand::Next { bus_name },
            MediaControl::Prev => MprisCommand::Previous { bus_name },
            MediaControl::Lyrics => unreachable!(),
        };
        if self.send_mpris_command(cmd) {
            IpcResponse::ok()
        } else {
            IpcResponse::error("unavailable")
        }
    }

    pub(super) fn open_media_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_lyrics_popup();
        self.close_t20_t25_popups();
        self.close_quick_panel();
        self.close_media_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for media popup".to_owned())?;
        let requested_size = (MEDIA_POPUP_WIDTH, MEDIA_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "media",
            Anchor::BOTTOM,
            (0, 0, self.media_popup_bottom_margin(), 0),
            requested_size,
        )?;
        let mask =
            MediaControlMask::from_player(self.mpris.active_player(), self.config.lyrics.enabled);
        self.media_popup = Some(MediaPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: MediaPopupState::new(mask),
            layout: MediaPopupLayout::default(),
            cover: None,
            cover_art_url: None,
            progress_timer: None,
            last_end_refresh: None,
        });
        if let Some(bus_name) = self.mpris.active_player().map(|p| p.bus_name.clone()) {
            let _ = self.send_mpris_command(MprisCommand::Refresh { bus_name });
        }
        self.refresh_media_popup_cover();
        self.sync_media_progress_timer();
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:media`, its `SlotPool`, its single cover image, and its 1 s progress timer.
    pub(super) fn close_media_popup(&mut self) {
        let Some(mut popup) = self.media_popup.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, popup.progress_timer.take()) {
            handle.remove(token);
        }
        drop(popup);
        self.mark_all_bars_dirty();
    }

    pub(super) fn sync_media_progress_timer(&mut self) {
        if let Some(ref mut popup) = self.media_popup
            && let Some(token) = popup.progress_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let should_tick = self.media_popup.is_some()
            && self
                .mpris
                .active_player()
                .is_some_and(|p| p.status == PlaybackStatus::Playing);
        if !should_tick {
            return;
        }
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, st| {
                let now = Instant::now();
                let active_playing =
                    st.mpris
                        .active_player()
                        .filter(|p| p.status == PlaybackStatus::Playing)
                        .map(|p| {
                            let reached_end = p.metadata.length_us.is_some_and(|len| {
                                len > 0 && p.extrapolated_position_us(now) >= len
                            });
                            (p.bus_name.clone(), reached_end)
                        });
                let keep = st.media_popup.is_some() && active_playing.is_some();
                if keep {
                    let mut should_refresh_bus: Option<String> = None;
                    if let Some(ref mut popup) = st.media_popup {
                        popup.surface.redraw.mark_dirty();
                        if let Some((bus_name, true)) = active_playing
                            && popup.last_end_refresh.is_none_or(|prev| {
                                now.saturating_duration_since(prev) >= Duration::from_secs(2)
                            })
                        {
                            popup.last_end_refresh = Some(now);
                            should_refresh_bus = Some(bus_name);
                        }
                    }
                    if let Some(bus_name) = should_refresh_bus {
                        let _ = st.send_mpris_command(MprisCommand::Refresh { bus_name });
                    }
                    TimeoutAction::ToDuration(Duration::from_secs(1))
                } else {
                    if let Some(ref mut popup) = st.media_popup {
                        popup.progress_timer = None;
                    }
                    TimeoutAction::Drop
                }
            })
            .ok();
        if let Some(ref mut popup) = self.media_popup {
            popup.progress_timer = token;
        }
    }

    /// Resolves `art_url` from the shared bounded [`CoverArtLru`], local `file://`, or HTTP cache,
    /// scheduling an async HTTPS fetch only on cache miss.
    fn resolve_or_fetch_cover(
        &mut self,
        url: &str,
        max_px: u32,
    ) -> Option<std::sync::Arc<CoverImage>> {
        if let Some(hit) = self.cover_lru.get(url, max_px) {
            return Some(hit);
        }
        if let Some(path) = percent_decode_file_url(url) {
            let loaded = load_local_cover(&path, max_px).map(std::sync::Arc::new)?;
            self.cover_lru
                .insert(url.to_owned(), max_px, std::sync::Arc::clone(&loaded));
            return Some(loaded);
        }
        if url.starts_with("https://") {
            if let Some(ref cache) = self.http_cache
                && let Ok(Some(bytes)) = cache.get(url)
                && let Some(loaded) = decode_cover_bytes(&bytes, max_px).map(std::sync::Arc::new)
            {
                self.cover_lru
                    .insert(url.to_owned(), max_px, std::sync::Arc::clone(&loaded));
                return Some(loaded);
            }
            let already_inflight = self
                .pending_http
                .values()
                .any(|k| matches!(k, PendingHttpKind::MediaCover { art_url } if art_url == url));
            if !already_inflight {
                let id = self.next_http_request_id();
                self.pending_http.insert(
                    id,
                    PendingHttpKind::MediaCover {
                        art_url: url.to_owned(),
                    },
                );
                let req = HttpRequest::image(id, url.to_owned());
                if !self.submit_http_request(req) {
                    self.pending_http.remove(&id);
                }
            }
        }
        None
    }

    pub(super) fn refresh_media_popup_cover(&mut self) {
        let art_url = self
            .mpris
            .active_player()
            .and_then(|p| p.metadata.art_url.clone());
        if self
            .media_popup
            .as_ref()
            .is_some_and(|p| p.cover_art_url == art_url)
        {
            return;
        }
        let max_px = self.config.media.cover_max_px;
        let loaded = art_url
            .as_deref()
            .and_then(|u| self.resolve_or_fetch_cover(u, max_px));
        if let Some(ref mut popup) = self.media_popup {
            popup.cover = loaded;
            popup.cover_art_url = art_url;
            popup.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn refresh_now_playing_widget_cover(&mut self) {
        if self.now_playing_widget.is_none() {
            return;
        }
        let art_url = self
            .mpris
            .active_player()
            .and_then(|p| p.metadata.art_url.clone());
        if self.now_playing_cover_url == art_url {
            return;
        }
        let max_px = self.config.media.cover_max_px;
        let loaded = art_url
            .as_deref()
            .and_then(|u| self.resolve_or_fetch_cover(u, max_px));
        self.now_playing_cover = loaded;
        self.now_playing_cover_url = art_url;
        if let Some(ref mut w) = self.now_playing_widget {
            w.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn open_lyrics_popup(&mut self) -> Result<(), String> {
        self.close_launcher();
        self.close_gallery();
        self.close_tray_popup();
        self.close_power_popup();
        self.close_power_menu();
        self.close_settings();
        self.close_themed_apps();
        self.close_system_modals();
        self.close_media_popup();
        self.close_quick_panel();
        self.close_t20_t25_popups();
        self.close_lyrics_popup();

        let output_id = self
            .tracker
            .active_overlay_output()
            .ok_or_else(|| "no active Wayland output available for lyrics popup".to_owned())?;
        let requested_size = (LYRICS_POPUP_WIDTH, LYRICS_POPUP_HEIGHT);
        let surface = self.create_overlay_surface(
            output_id,
            "lyrics",
            Anchor::BOTTOM,
            (0, 0, self.lyrics_popup_bottom_margin(), 0),
            requested_size,
        )?;
        self.lyrics_popup = Some(LyricsPopupOverlay {
            output_id,
            requested_size,
            surface,
            state: LyricsPopupState::default(),
            layout: LyricsPopupLayout::default(),
            status: LyricsStatus::Idle,
            track_key: None,
            sync_timer: None,
        });
        self.refresh_lyrics_popup_for_active_track();
        self.mark_all_bars_dirty();
        Ok(())
    }

    /// Destroys `evoker:lyrics`, its `SlotPool`, and its single sync timer.
    pub(super) fn close_lyrics_popup(&mut self) {
        let Some(mut popup) = self.lyrics_popup.take() else {
            return;
        };
        if let (Some(handle), Some(token)) = (&self.loop_handle, popup.sync_timer.take()) {
            handle.remove(token);
        }
        drop(popup);
        self.mark_all_bars_dirty();
    }

    pub(super) fn scroll_lyrics_plain(&mut self, delta: i32) {
        if let Some(ref mut popup) = self.lyrics_popup
            && let LyricsStatus::Plain { ref lines, .. } = popup.status
            && popup
                .state
                .scroll_by(delta, lines.len(), popup.layout.visible_plain_lines)
        {
            popup.surface.redraw.mark_dirty();
        }
    }

    pub(super) fn refresh_lyrics_popup_for_active_track(&mut self) {
        if self.lyrics_popup.is_none() {
            return;
        }
        let Some(meta) = self.mpris.active_player().map(|p| p.metadata.clone()) else {
            if let Some(ref mut popup) = self.lyrics_popup {
                popup.status = LyricsStatus::Idle;
                popup.track_key = None;
                popup.state.reset_scroll();
                popup.surface.redraw.mark_dirty();
            }
            self.sync_lyrics_timer();
            return;
        };

        let resolution = resolve_lyrics(
            &meta,
            self.config.lyrics.enabled,
            &self.config.lyrics.local_dirs,
            self.home_dir.as_deref(),
            self.config.lyrics.lrclib,
            self.lyrics_cache.as_ref(),
        );
        match resolution {
            LyricsResolution::Ready(status) => {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.status = status;
                    popup.track_key = Some(meta.track_key());
                    popup.state.reset_scroll();
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
            }
            LyricsResolution::FetchHttp {
                url,
                fallback_search_url,
                expected_duration_secs,
                cache_key,
                track_key,
            } => {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.status = LyricsStatus::Loading {
                        track_key: track_key.clone(),
                    };
                    popup.track_key = Some(track_key.clone());
                    popup.state.reset_scroll();
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
                let id = self.next_http_request_id();
                self.pending_http.insert(
                    id,
                    PendingHttpKind::LyricsLrcLib {
                        track_key,
                        cache_key,
                        fallback_search_url,
                        expected_duration_secs,
                    },
                );
                let req = HttpRequest::json(id, url);
                if !self.submit_http_request(req) {
                    self.pending_http.remove(&id);
                    if let Some(ref mut popup) = self.lyrics_popup {
                        popup.status = LyricsStatus::Offline;
                        popup.surface.redraw.mark_dirty();
                    }
                }
            }
        }
    }

    /// Schedules a single one-shot timer strictly to the next synchronized lyric line.
    ///
    /// Cancels any previous timer; installs `0` timers when closed, paused, plain, or on last line.
    pub(super) fn sync_lyrics_timer(&mut self) {
        if let Some(ref mut popup) = self.lyrics_popup
            && let Some(token) = popup.sync_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(token);
        }
        let next_delay_ms = match (&self.lyrics_popup, self.mpris.active_player()) {
            (
                Some(LyricsPopupOverlay {
                    status: LyricsStatus::Synced { lines, .. },
                    ..
                }),
                Some(player),
            ) if player.status == PlaybackStatus::Playing => {
                let pos_ms = player.extrapolated_position_us(Instant::now()) / 1000;
                synced_line_at(lines, pos_ms).next_delay_ms
            }
            _ => None,
        };
        let Some(delay_ms) = next_delay_ms else {
            return;
        };
        let Some(handle) = self.loop_handle.clone() else {
            return;
        };
        let token = handle
            .insert_source(
                Timer::from_duration(Duration::from_millis(delay_ms)),
                |_, _, st| {
                    if let Some(ref mut popup) = st.lyrics_popup {
                        popup.sync_timer = None;
                        popup.surface.redraw.mark_dirty();
                    }
                    st.sync_lyrics_timer();
                    TimeoutAction::Drop
                },
            )
            .ok();
        if let Some(ref mut popup) = self.lyrics_popup {
            popup.sync_timer = token;
        }
    }

    pub(super) fn handle_mpris_event(&mut self, event: MprisEvent) {
        let change = self.mpris.apply_event(event, Instant::now());
        if !change.ui_dirty {
            return;
        }
        self.mark_all_bars_dirty();

        if let Some(ref mut w) = self.now_playing_widget {
            if change.track_changed {
                self.now_playing_cover_url = None;
            }
            w.surface.redraw.mark_dirty();
        }
        if self.now_playing_widget.is_some() && (change.art_changed || change.track_changed) {
            self.refresh_now_playing_widget_cover();
        }

        if change.status_changed || change.active_changed || change.track_changed {
            self.sync_now_playing_timer();
        }
        if self.media_popup.is_some() {
            let mask = MediaControlMask::from_player(
                self.mpris.active_player(),
                self.config.lyrics.enabled,
            );
            if let Some(ref mut popup) = self.media_popup {
                popup.state.sync_mask(mask);
                if change.track_changed || change.seeked || change.active_changed {
                    popup.last_end_refresh = None;
                }
                if change.track_changed {
                    popup.cover_art_url = None;
                }
                popup.surface.redraw.mark_dirty();
            }
            if change.art_changed || change.track_changed {
                self.refresh_media_popup_cover();
            }
            if change.status_changed || change.active_changed || change.track_changed {
                self.sync_media_progress_timer();
            }
        }

        if self.lyrics_popup.is_some() {
            if change.track_changed {
                self.refresh_lyrics_popup_for_active_track();
            } else if change.seeked || change.status_changed {
                if let Some(ref mut popup) = self.lyrics_popup {
                    popup.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_timer();
            }
        }
        if self.lyrics_widget.surface.is_some() {
            if change.track_changed {
                self.refresh_lyrics_widget_for_active_track();
            } else if change.seeked || change.status_changed {
                if let Some(ref mut w) = self.lyrics_widget.surface {
                    w.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_widget_timer();
            }
        }
    }

    pub(super) fn next_http_request_id(&mut self) -> u64 {
        let id = self.next_http_id;
        self.next_http_id = self.next_http_id.wrapping_add(1).max(1);
        id
    }

    pub(super) fn submit_http_request(&mut self, req: HttpRequest) -> bool {
        if self.http_client.is_none() {
            let Some(handle) = self.loop_handle.clone() else {
                return false;
            };
            let (tx, rx) = calloop::channel::channel::<HttpEvent>();
            let Ok(token) = handle.insert_source(rx, |event, (), state| {
                if let ChannelEvent::Msg(http_event) = event {
                    state.handle_http_event(http_event);
                }
            }) else {
                return false;
            };
            self.http_token = Some(token);
            self.http_client = Some(HttpClient::new(tx));
        }
        self.http_client
            .as_mut()
            .is_some_and(|client| client.request(req).is_ok())
    }

    pub(super) fn handle_http_event(&mut self, event: HttpEvent) {
        let Some(kind) = self.pending_http.remove(&event.id) else {
            return;
        };
        match kind {
            PendingHttpKind::MediaCover { art_url } => {
                let Ok(resp) = event.result else {
                    return;
                };
                if let Some(ref cache) = self.http_cache {
                    let _ = cache.put(&art_url, &resp.body, Duration::from_secs(24 * 3600));
                }
                let max_px = self.config.media.cover_max_px;
                let popup_wants = self
                    .media_popup
                    .as_ref()
                    .is_some_and(|p| p.cover_art_url.as_deref() == Some(art_url.as_str()));
                let widget_wants = self.now_playing_widget.is_some()
                    && self.now_playing_cover_url.as_deref() == Some(art_url.as_str());
                if (popup_wants || widget_wants)
                    && let Some(loaded) =
                        decode_cover_bytes(&resp.body, max_px).map(std::sync::Arc::new)
                {
                    self.cover_lru
                        .insert(art_url, max_px, std::sync::Arc::clone(&loaded));
                    if popup_wants && let Some(ref mut popup) = self.media_popup {
                        popup.cover = Some(std::sync::Arc::clone(&loaded));
                        popup.surface.redraw.mark_dirty();
                    }
                    if widget_wants {
                        self.now_playing_cover = Some(loaded);
                        if let Some(ref mut w) = self.now_playing_widget {
                            w.surface.redraw.mark_dirty();
                        }
                    }
                }
            }
            PendingHttpKind::LyricsLrcLib {
                track_key,
                cache_key,
                fallback_search_url,
                expected_duration_secs,
            } => {
                let status =
                    apply_lrclib_http_result(event.result, self.lyrics_cache.as_ref(), &cache_key);
                let popup_wants = self
                    .lyrics_popup
                    .as_ref()
                    .is_some_and(|p| p.track_key.as_deref() == Some(track_key.as_str()));
                let widget_wants = self.lyrics_widget.surface.is_some()
                    && self.lyrics_widget.track_key.as_deref() == Some(track_key.as_str());
                if popup_wants || widget_wants {
                    if status == LyricsStatus::NotFound
                        && let Some(search_url) = fallback_search_url
                    {
                        let id = self.next_http_request_id();
                        self.pending_http.insert(
                            id,
                            PendingHttpKind::LyricsLrcLibSearch {
                                track_key,
                                cache_key,
                                expected_duration_secs,
                            },
                        );
                        let req = HttpRequest::json(id, search_url);
                        if self.submit_http_request(req) {
                            return;
                        }
                        self.pending_http.remove(&id);
                    }
                    if popup_wants {
                        if let Some(ref mut popup) = self.lyrics_popup {
                            popup.status = status.clone();
                            popup.state.reset_scroll();
                            popup.surface.redraw.mark_dirty();
                        }
                        self.sync_lyrics_timer();
                    }
                    if widget_wants {
                        self.lyrics_widget.status = status;
                        if let Some(ref mut w) = self.lyrics_widget.surface {
                            w.surface.redraw.mark_dirty();
                        }
                        self.sync_lyrics_widget_timer();
                    }
                }
            }
            PendingHttpKind::LyricsLrcLibSearch {
                track_key,
                cache_key,
                expected_duration_secs,
            } => {
                let status = crate::sources::lyrics::apply_lrclib_search_result(
                    event.result,
                    self.lyrics_cache.as_ref(),
                    &cache_key,
                    expected_duration_secs,
                );
                let popup_wants = self
                    .lyrics_popup
                    .as_ref()
                    .is_some_and(|p| p.track_key.as_deref() == Some(track_key.as_str()));
                let widget_wants = self.lyrics_widget.surface.is_some()
                    && self.lyrics_widget.track_key.as_deref() == Some(track_key.as_str());
                if popup_wants {
                    if let Some(ref mut popup) = self.lyrics_popup {
                        popup.status = status.clone();
                        popup.state.reset_scroll();
                        popup.surface.redraw.mark_dirty();
                    }
                    self.sync_lyrics_timer();
                }
                if widget_wants {
                    self.lyrics_widget.status = status;
                    if let Some(ref mut w) = self.lyrics_widget.surface {
                        w.surface.redraw.mark_dirty();
                    }
                    self.sync_lyrics_widget_timer();
                }
            }
            PendingHttpKind::Weather => {
                let fallback_cache = HttpCache::disabled();
                let cache = self.http_cache.as_ref().unwrap_or(&fallback_cache);
                if self.weather.apply_http_result(
                    event.id,
                    &event.result,
                    &self.config.weather,
                    cache,
                ) {
                    if let Some(ref mut popup) = self.calendar_popup {
                        popup.surface.redraw.mark_dirty();
                    }
                    self.mark_all_bars_dirty();
                }
            }
            PendingHttpKind::AiChat {
                provider,
                request_gen,
            } => {
                self.handle_ai_http_result(provider, request_gen, event.result);
            }
        }
    }
}
