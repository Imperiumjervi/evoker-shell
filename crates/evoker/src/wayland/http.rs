//! Asynchronous HTTP request dispatch and response routing (`media` covers, `lyrics`, `weather`, `ai`).

use super::*;

impl WaylandState {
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
