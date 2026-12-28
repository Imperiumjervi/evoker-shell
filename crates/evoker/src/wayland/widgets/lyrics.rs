//! Runtime slot, pointer dispatch, and one-shot line-sync timer for `evoker:widget-lyrics`.

use super::super::*;

/// Owns the optional `evoker:widget-lyrics` Wayland surface, resolved lyrics status, and timer.
#[derive(Default)]
pub(in crate::wayland) struct LyricsWidgetSlot {
    pub(in crate::wayland) surface: Option<WidgetSurface<LyricsWidgetHitTarget>>,
    pub(in crate::wayland) status: LyricsStatus,
    pub(in crate::wayland) track_key: Option<String>,
    pub(in crate::wayland) hovered: Option<LyricsWidgetHitTarget>,
    pub(in crate::wayland) sync_timer: Option<RegistrationToken>,
}

impl WaylandState {
    pub(in crate::wayland) fn draw_lyrics_widget_if_dirty(&mut self) -> Result<(), WaylandError> {
        let Some(ref w) = self.lyrics_widget.surface else {
            return Ok(());
        };
        if !w.surface.redraw.is_dirty() {
            return Ok(());
        }
        let opacity = self.widgets_opacity();
        let now = Instant::now();
        let resumed_after_gap = self
            .last_media_draw
            .is_some_and(|prev| now.saturating_duration_since(prev) > Duration::from_secs(2));
        self.last_media_draw = Some(now);
        if let Some(p) = self
            .mpris
            .active_player()
            .filter(|p| p.status == PlaybackStatus::Playing)
        {
            let reached_end = p
                .metadata
                .length_us
                .is_some_and(|len| len > 0 && p.extrapolated_position_us(now) >= len);
            if resumed_after_gap || reached_end {
                let bus_name = p.bus_name.clone();
                self.request_mpris_position_refresh(bus_name, now, false);
            }
        }
        let player = self.mpris.active_player();
        let active_line = match (&self.lyrics_widget.status, player) {
            (LyricsStatus::Synced { lines, .. }, Some(p)) => {
                let pos_ms = p.extrapolated_position_us(now) / 1000;
                synced_line_at(lines, pos_ms).active_index
            }
            _ => None,
        };
        let track_title = player.map(|p| p.metadata.title.as_str());
        let track_artist = player.map(|p| p.metadata.artist.as_str());
        let status = &self.lyrics_widget.status;
        let hovered = self.lyrics_widget.hovered;
        let Some(ref mut w) = self.lyrics_widget.surface else {
            return Ok(());
        };
        let tui = self.config.tui;
        Self::paint_overlay_surface(
            &self.compositor,
            &mut w.surface,
            self.palette.bg,
            opacity,
            |pixmap, scale| {
                w.layout = draw_lyrics_widget(
                    pixmap,
                    &mut self.text_engine,
                    &self.palette,
                    scale,
                    &tui,
                    &LyricsWidgetView {
                        track_title,
                        track_artist,
                        status,
                        active_line,
                        hovered,
                    },
                );
            },
        )
    }

    pub(in crate::wayland) fn cancel_lyrics_widget_timer(&mut self) {
        if let Some(tok) = self.lyrics_widget.sync_timer.take()
            && let Some(ref handle) = self.loop_handle
        {
            handle.remove(tok);
        }
    }

    pub(in crate::wayland) fn sync_lyrics_widget_timer(&mut self) {
        self.cancel_lyrics_widget_timer();
        let next_delay_ms = match (
            &self.lyrics_widget.surface,
            &self.lyrics_widget.status,
            self.mpris.active_player(),
        ) {
            (Some(_), LyricsStatus::Synced { lines, .. }, Some(player))
                if player.status == PlaybackStatus::Playing =>
            {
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
                    st.lyrics_widget.sync_timer = None;
                    if let Some(ref mut w) = st.lyrics_widget.surface {
                        w.surface.redraw.mark_dirty();
                    }
                    st.sync_lyrics_widget_timer();
                    TimeoutAction::Drop
                },
            )
            .ok();
        self.lyrics_widget.sync_timer = token;
    }

    pub(in crate::wayland) fn refresh_lyrics_widget_for_active_track(&mut self) {
        if self.lyrics_widget.surface.is_none() {
            return;
        }
        let Some(meta) = self.mpris.active_player().map(|p| p.metadata.clone()) else {
            self.lyrics_widget.status = LyricsStatus::Idle;
            self.lyrics_widget.track_key = None;
            if let Some(ref mut w) = self.lyrics_widget.surface {
                w.surface.redraw.mark_dirty();
            }
            self.sync_lyrics_widget_timer();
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
                self.lyrics_widget.status = status;
                self.lyrics_widget.track_key = Some(meta.track_key());
                if let Some(ref mut w) = self.lyrics_widget.surface {
                    w.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_widget_timer();
            }
            LyricsResolution::FetchHttp {
                url,
                fallback_search_url,
                expected_duration_secs,
                cache_key,
                track_key,
            } => {
                self.lyrics_widget.status = LyricsStatus::Loading {
                    track_key: track_key.clone(),
                };
                self.lyrics_widget.track_key = Some(track_key.clone());
                if let Some(ref mut w) = self.lyrics_widget.surface {
                    w.surface.redraw.mark_dirty();
                }
                self.sync_lyrics_widget_timer();
                // Skip duplicate HTTP request if popup already requested the same track.
                let already_inflight = self.pending_http.values().any(|k| {
                    matches!(k, PendingHttpKind::LyricsLrcLib { track_key: tk, .. } if tk == &track_key)
                });
                if already_inflight {
                    return;
                }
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
                    self.lyrics_widget.status = LyricsStatus::Offline;
                    if let Some(ref mut w) = self.lyrics_widget.surface {
                        w.surface.redraw.mark_dirty();
                    }
                }
            }
        }
    }

    pub(in crate::wayland) fn handle_lyrics_widget_pointer(
        &mut self,
        event: &PointerEvent,
    ) -> bool {
        let surface = &event.surface;
        if !self
            .lyrics_widget
            .surface
            .as_ref()
            .is_some_and(|w| w.surface.matches_wl_surface(surface))
        {
            return false;
        }
        match event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                if matches!(event.kind, PointerEventKind::Motion { .. })
                    && self.handle_widget_drag_motion(
                        WidgetKind::Lyrics,
                        event.position.0,
                        event.position.1,
                    )
                {
                    return true;
                }
                let target = self.lyrics_widget.surface.as_ref().and_then(|w| {
                    let (px, py) =
                        logical_to_physical_point(w.surface.render_scale(), event.position);
                    w.layout.hit_test(px, py)
                });
                if self.lyrics_widget.hovered != target {
                    self.lyrics_widget.hovered = target;
                    if let Some(ref mut w) = self.lyrics_widget.surface {
                        w.surface.redraw.mark_dirty();
                    }
                }
            }
            PointerEventKind::Leave { .. } => {
                if self.lyrics_widget.hovered.take().is_some()
                    && let Some(ref mut w) = self.lyrics_widget.surface
                {
                    w.surface.redraw.mark_dirty();
                }
            }
            PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                self.finish_widget_drag();
            }
            PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                let hit = self.lyrics_widget.surface.as_ref().and_then(|w| {
                    let (px, py) =
                        logical_to_physical_point(w.surface.render_scale(), event.position);
                    w.layout.hit_test(px, py)
                });
                match hit {
                    Some(LyricsWidgetHitTarget::OpenLyricsPopup) => {
                        let _ = self.handle_lyrics_ipc(LyricsAction::Toggle);
                    }
                    Some(LyricsWidgetHitTarget::Header) => {
                        self.begin_widget_drag(
                            WidgetKind::Lyrics,
                            event.position.0,
                            event.position.1,
                        );
                    }
                    None if is_widget_header_y(event.position.1) => {
                        self.begin_widget_drag(
                            WidgetKind::Lyrics,
                            event.position.0,
                            event.position.1,
                        );
                    }
                    None => {}
                }
            }
            _ => {}
        }
        true
    }
}
