//! Session D-Bus SNI / StatusNotifierWatcher and DBusMenu runtime.

use super::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrayRole {
    Watcher,
    Host { host_name: Option<String> },
    Disabled,
}

#[derive(Debug, Clone)]
pub(super) struct TrackedItem {
    pub(super) bus_name: String,
    pub(super) unique_owner: Option<String>,
    pub(super) object_path: String,
    pub(super) menu_path: Option<String>,
}

pub(super) struct TrayRuntime {
    pub(super) role: TrayRole,
    pub(super) registry: Arc<Mutex<WatcherRegistry>>,
    pub(super) tracked: HashMap<String, TrackedItem>,
    pub(super) icon_cache: TrayIconCache,
    pub(super) tx: Sender<SessionBusEvent>,
}

impl TrayRuntime {
    pub(super) fn new(tx: Sender<SessionBusEvent>, registry: Arc<Mutex<WatcherRegistry>>) -> Self {
        Self {
            role: TrayRole::Disabled,
            registry,
            tracked: HashMap::new(),
            icon_cache: TrayIconCache::default(),
            tx,
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.role != TrayRole::Disabled
    }

    pub(super) async fn refresh_item(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        bus_name: &str,
        object_path: &str,
    ) {
        let key = canonical_item_key(bus_name, object_path);
        if !self.tracked.contains_key(&key) && self.tracked.len() >= TRAY_MAX_ITEMS {
            return;
        }
        let Some(item) = query_sni_item(conn, &mut self.icon_cache, bus_name, object_path).await
        else {
            return;
        };
        let unique_owner = resolve_unique_owner(dbus, bus_name).await;
        self.tracked.insert(
            key,
            TrackedItem {
                bus_name: bus_name.to_owned(),
                unique_owner,
                object_path: object_path.to_owned(),
                menu_path: item.menu_path.clone(),
            },
        );
        let _ = self
            .tx
            .send(SessionBusEvent::Tray(TrayEvent::Upsert(Box::new(item))));
    }

    pub(super) async fn remove_item(&mut self, conn: &Connection, key: &str) {
        let removed_tracked = self.tracked.remove(key).is_some();
        if self.role == TrayRole::Watcher {
            if let Ok(mut reg) = self.registry.lock() {
                let _ = reg.remove_by_bus_name(key);
            }
            emit_watcher_unregistered(conn, key).await;
        }
        if removed_tracked {
            let _ = self.tx.send(SessionBusEvent::Tray(TrayEvent::Remove {
                key: key.to_owned(),
            }));
        }
    }

    pub(super) async fn handle_owner_vanished(&mut self, conn: &Connection, name: &str) {
        let matching_keys: Vec<String> = self
            .tracked
            .iter()
            .filter(|(_, info)| info.bus_name == name || info.unique_owner.as_deref() == Some(name))
            .map(|(k, _)| k.clone())
            .collect();

        if self.role == TrayRole::Watcher {
            let reg_removed = self
                .registry
                .lock()
                .map(|mut reg| reg.remove_by_bus_name(name))
                .unwrap_or_default();
            for key in &reg_removed {
                emit_watcher_unregistered(conn, key).await;
            }
        }

        for key in matching_keys {
            self.tracked.remove(&key);
            if self.role == TrayRole::Watcher {
                emit_watcher_unregistered(conn, &key).await;
            }
            let _ = self
                .tx
                .send(SessionBusEvent::Tray(TrayEvent::Remove { key }));
        }
    }

    pub(super) async fn handle_sni_signal(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        sender: &str,
        path: &str,
    ) {
        let targets: Vec<(String, String)> = self
            .tracked
            .values()
            .filter(|info| {
                info.object_path == path
                    && (info.bus_name == sender || info.unique_owner.as_deref() == Some(sender))
            })
            .map(|info| (info.bus_name.clone(), info.object_path.clone()))
            .collect();
        for (bus, obj) in targets {
            self.refresh_item(conn, dbus, &bus, &obj).await;
        }
    }

    pub(super) async fn dispatch_command(
        &mut self,
        conn: &Connection,
        dbus: Option<&DBusProxy<'_>>,
        cmd: TrayCommand,
    ) {
        match cmd {
            TrayCommand::ItemRegistered {
                bus_name,
                object_path,
            } => {
                self.refresh_item(conn, dbus, &bus_name, &object_path).await;
            }
            TrayCommand::Activate { item_key, x, y } => {
                let Some(info) = self.tracked.get(&item_key).cloned() else {
                    return;
                };
                if let Some(proxy) =
                    build_dynamic_proxy(conn, &info.bus_name, &info.object_path, SNI_ITEM_IFACE)
                        .await
                {
                    let _ = proxy.call_noreply("Activate", &(x, y)).await;
                }
            }
            TrayCommand::FetchMenu { item_key } => {
                let entries = match self.tracked.get(&item_key).cloned() {
                    Some(info) => match info.menu_path.as_deref() {
                        Some(menu_path) => fetch_dbusmenu(conn, &info.bus_name, menu_path).await,
                        None => Vec::new(),
                    },
                    None => Vec::new(),
                };
                let _ = self.tx.send(SessionBusEvent::Tray(TrayEvent::MenuLoaded {
                    item_key,
                    entries,
                }));
            }
            TrayCommand::MenuClick {
                item_key,
                menu_item_id,
            } => {
                let Some(info) = self.tracked.get(&item_key).cloned() else {
                    return;
                };
                let Some(menu_path) = info.menu_path.as_deref() else {
                    return;
                };
                if let Some(proxy) =
                    build_dynamic_proxy(conn, &info.bus_name, menu_path, DBUSMENU_IFACE).await
                {
                    let empty_data = Variant::from("");
                    let _ = proxy
                        .call_noreply("Event", &(menu_item_id, "clicked", empty_data, 0u32))
                        .await;
                }
            }
        }
    }
}

pub(super) async fn init_tray(
    conn: &Connection,
    dbus: Option<&DBusProxy<'_>>,
    queue: &Arc<CommandQueue>,
    tray: &mut TrayRuntime,
) -> Vec<(String, String)> {
    let q_clone = Arc::clone(queue);
    let server = StatusNotifierWatcherServer::new(
        Arc::clone(&tray.registry),
        Arc::new(move |bus_name, object_path| {
            q_clone.push(SessionBusCommand::Tray(TrayCommand::ItemRegistered {
                bus_name,
                object_path,
            }));
        }),
    );

    let at_ok = conn.object_server().at(SNI_WATCHER_PATH, server).await;
    let claim_result = if at_ok.is_ok() {
        Some(
            conn.request_name_with_flags(SNI_WATCHER_BUS_NAME, RequestNameFlags::DO_NOT_QUEUE)
                .await,
        )
    } else {
        None
    };

    match claim_result {
        Some(Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner)) => {
            tray.role = TrayRole::Watcher;
            if let Some(dbus_proxy) = dbus {
                install_common_tray_rules(dbus_proxy).await;
            }
            return Vec::new();
        }
        _ => {
            if at_ok.is_ok() {
                let _ = conn
                    .object_server()
                    .remove::<StatusNotifierWatcherServer, _>(SNI_WATCHER_PATH)
                    .await;
            }
        }
    }

    // Another StatusNotifierWatcher already exists (or claiming failed): register as a Host.
    let Some(watcher_proxy) = build_dynamic_proxy(
        conn,
        SNI_WATCHER_BUS_NAME,
        SNI_WATCHER_PATH,
        SNI_WATCHER_IFACE,
    )
    .await
    else {
        warn_session_bus(
            "failed to connect to existing StatusNotifierWatcher; system tray disabled",
        );
        return Vec::new();
    };

    let host_bus_name = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    let claimed_host = conn
        .request_name_with_flags(host_bus_name.as_str(), RequestNameFlags::DO_NOT_QUEUE)
        .await
        .is_ok_and(|r| {
            matches!(
                r,
                RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner
            )
        });
    let reg_name = if claimed_host {
        host_bus_name.as_str()
    } else {
        conn.unique_name()
            .map_or(host_bus_name.as_str(), |u| u.as_str())
    };

    if let Err(err) = watcher_proxy
        .call_noreply("RegisterStatusNotifierHost", &(reg_name,))
        .await
    {
        if claimed_host {
            let _ = conn.release_name(host_bus_name.as_str()).await;
        }
        warn_session_bus(&format!(
            "failed to register as StatusNotifierHost ({err}); system tray disabled"
        ));
        return Vec::new();
    }

    tray.role = TrayRole::Host {
        host_name: claimed_host.then_some(host_bus_name),
    };

    if let Some(dbus_proxy) = dbus {
        install_common_tray_rules(dbus_proxy).await;
        add_signal_rule(
            dbus_proxy,
            SNI_WATCHER_IFACE,
            "StatusNotifierItemRegistered",
        )
        .await;
        add_signal_rule(
            dbus_proxy,
            SNI_WATCHER_IFACE,
            "StatusNotifierItemUnregistered",
        )
        .await;
    }

    let existing: Vec<String> = watcher_proxy
        .get_property("RegisteredStatusNotifierItems")
        .await
        .unwrap_or_default();
    existing
        .into_iter()
        .filter_map(|svc| parse_sni_service(&svc, None))
        .collect()
}

pub(super) async fn install_common_tray_rules(dbus: &DBusProxy<'_>) {
    add_signal_rule(dbus, DBUS_IFACE, "NameOwnerChanged").await;
    for member in ["NewIcon", "NewStatus", "NewTitle", "NewAttentionIcon"] {
        add_signal_rule(dbus, SNI_ITEM_IFACE, member).await;
    }
}

pub(super) async fn add_signal_rule(dbus: &DBusProxy<'_>, iface: &str, member: &str) {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .build()
    else {
        return;
    };
    let _ = dbus.add_match_rule(rule).await;
}

pub(super) async fn handle_session_signal(
    conn: &Connection,
    dbus: Option<&DBusProxy<'_>>,
    tray: &mut TrayRuntime,
    mpris: &mut MprisRuntime,
    msg: &zbus::Message,
) {
    let header = msg.header();
    if header.message_type() != MessageType::Signal {
        return;
    }
    let Some(iface) = header.interface().map(|i| i.as_str()) else {
        return;
    };
    let Some(member) = header.member().map(|m| m.as_str()) else {
        return;
    };

    if iface == DBUS_IFACE && member == "NameOwnerChanged" {
        if let Ok((name, _old, new_owner)) = msg.body().deserialize::<(String, String, String)>() {
            if new_owner.is_empty() && tray.is_active() {
                tray.handle_owner_vanished(conn, &name).await;
            }
            if name.starts_with(MPRIS_BUS_PREFIX) {
                mpris
                    .handle_name_owner_changed(conn, dbus, &name, &new_owner)
                    .await;
            }
        }
        return;
    }

    if let Some(path) = header.path().map(|p| p.as_str())
        && path == MPRIS_OBJECT_PATH
        && let Some(sender) = header.sender().map(|s| s.as_str())
    {
        if iface == DBUS_PROPERTIES_IFACE && member == "PropertiesChanged" {
            mpris
                .handle_properties_changed(conn, dbus, sender, msg)
                .await;
            return;
        }
        if iface == MPRIS_PLAYER_IFACE && member == "Seeked" {
            mpris.handle_seeked(dbus, sender, msg).await;
            return;
        }
    }

    if !tray.is_active() {
        return;
    }

    if iface == SNI_WATCHER_IFACE {
        if member == "StatusNotifierItemRegistered" {
            if let Ok(service) = msg.body().deserialize::<String>()
                && let Some((bus_name, object_path)) = parse_sni_service(&service, None)
            {
                tray.refresh_item(conn, dbus, &bus_name, &object_path).await;
            }
        } else if member == "StatusNotifierItemUnregistered"
            && let Ok(service) = msg.body().deserialize::<String>()
        {
            let key = parse_sni_service(&service, None)
                .map_or(service, |(b, p)| canonical_item_key(&b, &p));
            tray.remove_item(conn, &key).await;
        }
        return;
    }

    if iface == SNI_ITEM_IFACE
        && matches!(
            member,
            "NewIcon" | "NewStatus" | "NewTitle" | "NewAttentionIcon"
        )
        && let Some(sender) = header.sender().map(|s| s.as_str())
        && let Some(path) = header.path().map(|p| p.as_str())
    {
        tray.handle_sni_signal(conn, dbus, sender, path).await;
    }
}

pub(super) async fn emit_watcher_unregistered(conn: &Connection, key: &str) {
    let Ok(iface_ref) = conn
        .object_server()
        .interface::<_, StatusNotifierWatcherServer>(SNI_WATCHER_PATH)
        .await
    else {
        return;
    };
    let _ = StatusNotifierWatcherServer::status_notifier_item_unregistered(
        iface_ref.signal_emitter(),
        key,
    )
    .await;
}

pub(super) async fn resolve_unique_owner(
    dbus: Option<&DBusProxy<'_>>,
    bus_name: &str,
) -> Option<String> {
    if bus_name.starts_with(':') {
        return Some(bus_name.to_owned());
    }
    let dbus = dbus?;
    let parsed = BusName::try_from(bus_name).ok()?;
    dbus.get_name_owner(parsed)
        .await
        .ok()
        .map(|owner| owner.to_string())
}

pub(super) async fn build_dynamic_proxy(
    conn: &Connection,
    dest: &str,
    path: &str,
    iface: &'static str,
) -> Option<Proxy<'static>> {
    let dest_owned: BusName<'static> = BusName::try_from(dest).ok()?.to_owned();
    let path_owned: ObjectPath<'static> = ObjectPath::try_from(path).ok()?.to_owned();
    zbus::proxy::Builder::<Proxy<'static>>::new(conn)
        .destination(dest_owned)
        .path(path_owned)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()
}

/// Returns `true` when a D-Bus error indicates the remote peer timed out or disappeared,
/// so callers abort further property queries to that peer instead of burning consecutive timeouts.
pub(super) fn is_fatal_peer_error(err: &zbus::Error) -> bool {
    match err {
        zbus::Error::InputOutput(io_err) => matches!(
            io_err.kind(),
            io::ErrorKind::TimedOut
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::ConnectionReset
                | io::ErrorKind::UnexpectedEof
        ),
        zbus::Error::FDO(fdo_err) => matches!(
            fdo_err.as_ref(),
            zbus::fdo::Error::NoReply(_)
                | zbus::fdo::Error::TimedOut(_)
                | zbus::fdo::Error::Timeout(_)
                | zbus::fdo::Error::ServiceUnknown(_)
                | zbus::fdo::Error::NameHasNoOwner(_)
                | zbus::fdo::Error::Disconnected(_)
        ),
        _ => false,
    }
}

pub(super) fn unwrap_property_or_bail<T: Default>(res: zbus::Result<T>) -> Option<T> {
    match res {
        Ok(val) => Some(val),
        Err(err) if is_fatal_peer_error(&err) => None,
        Err(_) => Some(T::default()),
    }
}

pub(super) async fn query_sni_item(
    conn: &Connection,
    cache: &mut TrayIconCache,
    bus_name: &str,
    object_path: &str,
) -> Option<TrayItem> {
    let proxy = build_dynamic_proxy(conn, bus_name, object_path, SNI_ITEM_IFACE).await?;

    let raw_id: String = unwrap_property_or_bail(proxy.get_property("Id").await)?;
    let raw_title: String = unwrap_property_or_bail(proxy.get_property("Title").await)?;
    let raw_status: String = unwrap_property_or_bail(proxy.get_property("Status").await)?;
    let status = TrayStatus::from_sni_str(&raw_status);

    let icon_name: String = unwrap_property_or_bail(proxy.get_property("IconName").await)?;
    let attention_icon_name: String = if status.needs_attention() {
        unwrap_property_or_bail(proxy.get_property("AttentionIconName").await)?
    } else {
        String::new()
    };

    let pixmaps: Vec<(i32, i32, Vec<u8>)> =
        unwrap_property_or_bail(proxy.get_property("IconPixmap").await)?;
    let attention_pixmaps: Vec<(i32, i32, Vec<u8>)> = if status.needs_attention() {
        unwrap_property_or_bail(proxy.get_property("AttentionIconPixmap").await)?
    } else {
        Vec::new()
    };

    let chosen_pixmaps = if !attention_pixmaps.is_empty() {
        &attention_pixmaps
    } else {
        &pixmaps
    };
    let chosen_icon_name = if !attention_icon_name.trim().is_empty() {
        attention_icon_name.trim()
    } else {
        icon_name.trim()
    };

    let icon = if !chosen_pixmaps.is_empty() {
        let key = format!("pix:{:016x}", hash_pixmaps(chosen_pixmaps));
        cache.get_or_insert_with(&key, || pixmaps_to_mask(chosen_pixmaps))
    } else if !chosen_icon_name.is_empty() {
        let key = format!("name:{chosen_icon_name}");
        cache.get_or_insert_with(&key, || load_icon_by_name(chosen_icon_name))
    } else {
        None
    };

    let menu_path = proxy
        .get_property::<OwnedObjectPath>("Menu")
        .await
        .ok()
        .map(|p| p.as_str().to_owned())
        .filter(|p| !p.is_empty() && p != "/");

    let item_is_menu = proxy
        .get_property::<bool>("ItemIsMenu")
        .await
        .unwrap_or(false);

    let id = sanitize_tray_text(&raw_id);
    let title = sanitize_tray_text(&raw_title);
    let badge = fallback_badge(&id, &title);

    Some(TrayItem {
        key: canonical_item_key(bus_name, object_path),
        bus_name: bus_name.to_owned(),
        object_path: object_path.to_owned(),
        id,
        title,
        badge,
        status,
        icon,
        menu_path,
        item_is_menu,
    })
}

pub(super) type RawDbusMenuReply = (u32, (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>));

pub(super) async fn fetch_dbusmenu(
    conn: &Connection,
    bus_name: &str,
    menu_path: &str,
) -> Vec<crate::sources::tray::TrayMenuEntry> {
    let Some(proxy) = build_dynamic_proxy(conn, bus_name, menu_path, DBUSMENU_IFACE).await else {
        return Vec::new();
    };
    let prop_names: Vec<&str> = Vec::new();
    let reply: zbus::Result<RawDbusMenuReply> =
        proxy.call("GetLayout", &(0i32, -1i32, prop_names)).await;
    let Ok((_revision, (id, properties, raw_children))) = reply else {
        return Vec::new();
    };
    let mut children = Vec::new();
    for child in raw_children {
        if let Some(parsed) = parse_raw_menu_value(child, 1) {
            children.push(parsed);
        }
    }
    let root = crate::sources::tray::RawMenuNode {
        id,
        properties,
        children,
    };
    flatten_dbusmenu(&root)
}
