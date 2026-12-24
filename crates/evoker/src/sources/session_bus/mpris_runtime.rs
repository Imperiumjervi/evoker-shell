//! Session D-Bus MPRIS player discovery, signal dispatch, and control calls.

use super::*;

pub(super) struct MprisRuntime {
    pub(super) bus_to_unique: HashMap<String, String>,
    pub(super) tx: Sender<SessionBusEvent>,
}

impl MprisRuntime {
    pub(super) fn new(tx: Sender<SessionBusEvent>) -> Self {
        Self {
            bus_to_unique: HashMap::new(),
            tx,
        }
    }

    pub(super) async fn init(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        queue: &CommandQueue,
    ) {
        let Some(dbus_proxy) = dbus else {
            return;
        };

        add_signal_rule(dbus_proxy, DBUS_IFACE, "NameOwnerChanged").await;
        add_mpris_signal_rule(
            dbus_proxy,
            DBUS_PROPERTIES_IFACE,
            "PropertiesChanged",
            MPRIS_OBJECT_PATH,
        )
        .await;
        add_mpris_signal_rule(dbus_proxy, MPRIS_PLAYER_IFACE, "Seeked", MPRIS_OBJECT_PATH).await;

        let Ok(names) = dbus_proxy.list_names().await else {
            return;
        };
        for name in names {
            if queue.is_stopped() {
                break;
            }
            let bus = name.as_str();
            if bus.starts_with(MPRIS_BUS_PREFIX) {
                self.refresh_player(conn, Some(dbus_proxy), bus).await;
            }
        }
    }

    pub(super) async fn handle_name_owner_changed(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
        new_owner: &str,
    ) {
        if new_owner.is_empty() {
            if self.bus_to_unique.remove(bus_name).is_some() {
                let _ = self
                    .tx
                    .send(SessionBusEvent::Mpris(MprisEvent::PlayerRemoved {
                        bus_name: bus_name.to_owned(),
                    }));
            }
            return;
        }
        self.bus_to_unique
            .insert(bus_name.to_owned(), new_owner.to_owned());
        self.refresh_player(conn, dbus, bus_name).await;
    }

    pub(super) async fn refresh_player(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
    ) {
        if let Some(owner) = resolve_unique_owner(dbus, bus_name).await {
            self.bus_to_unique.insert(bus_name.to_owned(), owner);
        }

        let Some(player_proxy) =
            build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE).await
        else {
            return;
        };

        let identity = if let Some(root_proxy) =
            build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_ROOT_IFACE).await
        {
            let Some(raw) =
                unwrap_property_or_bail(root_proxy.get_property::<String>("Identity").await)
            else {
                return;
            };
            sanitize_media_text(&raw)
        } else {
            String::new()
        };

        let Some(raw_status) =
            unwrap_property_or_bail(player_proxy.get_property::<String>("PlaybackStatus").await)
        else {
            return;
        };
        let status = if raw_status.is_empty() {
            PlaybackStatus::Stopped
        } else {
            PlaybackStatus::from_mpris_str(&raw_status)
        };

        let Some(raw_metadata) = unwrap_property_or_bail(
            player_proxy
                .get_property::<HashMap<String, OwnedVariant>>("Metadata")
                .await,
        ) else {
            return;
        };
        let metadata = parse_metadata_map(&raw_metadata);

        let Some(can_go_next) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanGoNext").await)
        else {
            return;
        };
        let Some(can_go_previous) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanGoPrevious").await)
        else {
            return;
        };
        let Some(can_play) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanPlay").await)
        else {
            return;
        };
        let Some(can_pause) =
            unwrap_property_or_bail(player_proxy.get_property::<bool>("CanPause").await)
        else {
            return;
        };
        let can_control = match player_proxy.get_property::<bool>("CanControl").await {
            Ok(val) => val,
            Err(err) if is_fatal_peer_error(&err) => return,
            Err(_) => true,
        };
        let capabilities = PlayerCapabilities {
            can_go_next,
            can_go_previous,
            can_play,
            can_pause,
            can_control,
        };

        let position_us = match player_proxy.get_property::<i64>("Position").await {
            Ok(v) => u64::try_from(v).unwrap_or(0),
            Err(err) if is_fatal_peer_error(&err) => return,
            Err(_) => 0,
        };

        let rate = match player_proxy.get_property::<f64>("Rate").await {
            Ok(r) if r.is_finite() && r > 0.0 => r,
            Err(err) if is_fatal_peer_error(&err) => return,
            Ok(_) | Err(_) => 1.0,
        };

        let snap = PlayerSnapshot {
            bus_name: bus_name.to_owned(),
            identity,
            status,
            metadata,
            capabilities,
            position_us,
            position_anchor: Instant::now(),
            rate,
            last_active_seq: 0,
        };

        let _ = self
            .tx
            .send(SessionBusEvent::Mpris(MprisEvent::PlayerUpsert(Box::new(
                snap,
            ))));
    }

    pub(super) fn bus_names_for_sender(&self, sender: &str) -> Vec<String> {
        self.bus_to_unique
            .iter()
            .filter(|(bus, owner)| bus.as_str() == sender || owner.as_str() == sender)
            .map(|(bus, _)| bus.clone())
            .collect()
    }

    pub(super) async fn resolve_bus_names_for_sender(
        &mut self,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
    ) -> Vec<String> {
        let existing = self.bus_names_for_sender(sender);
        if !existing.is_empty() {
            return existing;
        }
        let Some(dbus_proxy) = dbus else {
            return Vec::new();
        };
        let Ok(names) = dbus_proxy.list_names().await else {
            return Vec::new();
        };
        for name in names {
            let bus = name.as_str();
            if bus.starts_with(MPRIS_BUS_PREFIX)
                && let Some(owner) = resolve_unique_owner(Some(dbus_proxy), bus).await
            {
                self.bus_to_unique.insert(bus.to_owned(), owner);
            }
        }
        self.bus_names_for_sender(sender)
    }

    pub(super) async fn handle_properties_changed(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        msg: &zbus::Message,
    ) {
        let Ok((iface_name, changed, invalidated)) =
            msg.body()
                .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        else {
            return;
        };
        if iface_name != MPRIS_PLAYER_IFACE {
            return;
        }
        let bus_names = self.resolve_bus_names_for_sender(dbus, sender).await;
        if bus_names.is_empty() {
            return;
        }
        let metadata_key_present = changed.contains_key("Metadata");
        let patch = parse_player_properties_patch(&changed);
        if !patch.is_empty() {
            for bus_name in &bus_names {
                let _ = self
                    .tx
                    .send(SessionBusEvent::Mpris(MprisEvent::PropertiesChanged {
                        bus_name: bus_name.clone(),
                        patch: Box::new(patch.clone()),
                    }));
            }
        }
        if properties_changed_needs_refresh(&patch, &invalidated, metadata_key_present) {
            for bus_name in &bus_names {
                self.refresh_player(conn, dbus, bus_name).await;
            }
        }
    }

    pub(super) async fn handle_seeked(
        &mut self,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        msg: &zbus::Message,
    ) {
        let Ok(raw_pos) = msg.body().deserialize::<i64>() else {
            return;
        };
        let position_us = u64::try_from(raw_pos).unwrap_or(0);
        for bus_name in self.resolve_bus_names_for_sender(dbus, sender).await {
            let _ = self.tx.send(SessionBusEvent::Mpris(MprisEvent::Seeked {
                bus_name,
                position_us,
            }));
        }
    }

    pub(super) async fn dispatch_command(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        cmd: MprisCommand,
    ) {
        match cmd {
            MprisCommand::PlayPause { bus_name } => {
                if !toggle_mpris_playback(conn, &bus_name).await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Next { bus_name } => {
                if !call_mpris_method(conn, &bus_name, "Next").await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Previous { bus_name } => {
                if !call_mpris_method(conn, &bus_name, "Previous").await {
                    return;
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::Refresh { bus_name } => {
                self.refresh_player(conn, dbus, &bus_name).await;
            }
            MprisCommand::SeekTo {
                bus_name,
                track_id,
                target_us,
                current_us,
            } => {
                let Some(proxy) =
                    build_dynamic_proxy(conn, &bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE)
                        .await
                else {
                    return;
                };
                let mut sought = false;
                if let Some(tid) = track_id.as_deref()
                    && let Ok(obj_path) = ObjectPath::try_from(tid)
                    && let Ok(pos_i64) = i64::try_from(target_us)
                {
                    match proxy
                        .call::<_, _, ()>("SetPosition", &(obj_path, pos_i64))
                        .await
                    {
                        Ok(()) => sought = true,
                        Err(err) if is_fatal_peer_error(&err) => return,
                        Err(_) => {}
                    }
                }
                if !sought {
                    let delta = i128::from(target_us) - i128::from(current_us);
                    let delta_i64 =
                        i64::try_from(delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)))
                            .unwrap_or(0);
                    if let Err(err) = proxy.call::<_, _, ()>("Seek", &(delta_i64,)).await
                        && is_fatal_peer_error(&err)
                    {
                        return;
                    }
                }
                self.refresh_player(conn, dbus, &bus_name).await;
            }
        }
    }
}

/// Invokes a zero-arg MPRIS `Player` method; returns `false` if the proxy could not be built
/// or the peer timed out / vanished (so the caller skips a doomed follow-up refresh).
pub(super) async fn call_mpris_method(conn: &Connection, bus_name: &str, method: &str) -> bool {
    let Some(proxy) =
        build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE).await
    else {
        return false;
    };
    let res: zbus::Result<()> = proxy.call(method, &()).await;
    should_continue_after_call(&res)
}

/// Toggles playback reliably across browsers (Brave/Chromium/Firefox), Spotify, and `mpd-mpris`:
/// prefers explicit `Play`/`Pause` matching the live D-Bus `PlaybackStatus`, waits briefly for
/// async browser MediaSession state transition, and falls back to `PlayPause` if status did not flip.
async fn toggle_mpris_playback(conn: &Connection, bus_name: &str) -> bool {
    let Some(proxy) =
        build_dynamic_proxy(conn, bus_name, MPRIS_OBJECT_PATH, MPRIS_PLAYER_IFACE).await
    else {
        return false;
    };
    let initial = proxy
        .get_property::<String>("PlaybackStatus")
        .await
        .ok()
        .map(|s| PlaybackStatus::from_mpris_str(&s));

    let primary = match initial {
        Some(PlaybackStatus::Playing) => "Pause",
        Some(PlaybackStatus::Paused | PlaybackStatus::Stopped) => "Play",
        None => "PlayPause",
    };

    let first_res: zbus::Result<()> = proxy.call(primary, &()).await;
    if !should_continue_after_call(&first_res) {
        return false;
    }

    // Give Chromium/browser MediaSession a brief window to flip PlaybackStatus asynchronously
    // before refreshing or trying the fallback `PlayPause` method.
    if primary != "PlayPause" {
        std::thread::sleep(Duration::from_millis(120));
        let after = proxy
            .get_property::<String>("PlaybackStatus")
            .await
            .ok()
            .map(|s| PlaybackStatus::from_mpris_str(&s));
        let flipped = match (initial, after) {
            (Some(PlaybackStatus::Playing), Some(s)) => s != PlaybackStatus::Playing,
            (Some(PlaybackStatus::Paused | PlaybackStatus::Stopped), Some(s)) => {
                s == PlaybackStatus::Playing
            }
            _ => true,
        };
        if !flipped {
            let fallback: zbus::Result<()> = proxy.call("PlayPause", &()).await;
            if !should_continue_after_call(&fallback) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    true
}

pub(super) fn should_continue_after_call(res: &zbus::Result<()>) -> bool {
    match res {
        Ok(()) => true,
        Err(err) => !is_fatal_peer_error(err),
    }
}

pub(super) async fn add_mpris_signal_rule(
    dbus: &DBusProxy<'_>,
    iface: &str,
    member: &str,
    path: &str,
) {
    let Ok(obj_path) = ObjectPath::try_from(path) else {
        return;
    };
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .path(obj_path)
        .build()
    else {
        return;
    };
    let _ = dbus.add_match_rule(rule).await;
}
