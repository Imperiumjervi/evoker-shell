//! System D-Bus event loop (`UPower`, `logind`, `power-profiles-daemon`, NetworkManager, BlueZ).

use super::*;

pub(super) async fn run_system_bus(tx: Sender<SystemBusEvent>, shutdown: Arc<ShutdownSignal>) {
    run_system_bus_inner(tx, &shutdown).await;
    shutdown.mark_closed();
}

#[allow(clippy::too_many_lines)]
pub(super) async fn run_system_bus_inner(
    tx: Sender<SystemBusEvent>,
    shutdown: &Arc<ShutdownSignal>,
) {
    if shutdown.is_stopped() {
        return;
    }

    let mut emitter = EventEmitter::new(&tx);
    let mut warned = false;
    let mut profiles_warned = false;

    let conn = match zbus::connection::Builder::system()
        .method_timeout(SYSTEM_DBUS_METHOD_TIMEOUT)
        .max_queued(SYSTEM_DBUS_MAX_QUEUED)
        .build()
        .await
    {
        Ok(conn) => conn,
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("system D-Bus unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            let _ = emitter.locked(false);
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
            let _ = emitter.wifi(WifiStatus::Absent);
            let _ = emitter.bluetooth(BluetoothStatus::Absent);
            return;
        }
    };

    if shutdown.is_stopped() {
        return;
    }

    let dbus_proxy = DBusProxy::new(&conn).await.ok();

    let mut upower = UpowerDeviceState::default();
    let upower_active = match read_initial_upower(&conn).await {
        Ok(initial) => {
            upower = initial;
            let _ = emitter.battery(upower.reading());
            if let Some(ref dbus) = dbus_proxy {
                add_props_rule(dbus, UPOWER_DISPLAY_PATH, UPOWER_DEVICE_IFACE).await
            } else {
                false
            }
        }
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("UPower unavailable ({err}); using sysfs battery fallback"),
            );
            let _ = emitter.battery(battery::read_system_sysfs_battery());
            false
        }
    };

    let session_path = match resolve_logind_session(&conn).await {
        Ok(path) => {
            let locked = read_initial_locked_hint(&conn, &path)
                .await
                .unwrap_or(false);
            let _ = emitter.locked(locked);
            let subscribed = if let Some(ref dbus) = dbus_proxy {
                add_props_rule(dbus, path.as_str(), LOGIND_SESSION_IFACE).await
            } else {
                false
            };
            subscribed.then_some(path)
        }
        Err(err) => {
            warn_once(
                &mut warned,
                &format!("logind LockedHint unavailable ({err}); assuming unlocked"),
            );
            let _ = emitter.locked(false);
            None
        }
    };

    // `power-profiles-daemon` (optional): same connection, no polling. Rules are installed even
    // when the daemon is absent so a later start is noticed via `NameOwnerChanged`.
    let profiles_proxy = build_uncached_proxy(
        &conn,
        POWER_PROFILES_DEST,
        POWER_PROFILES_PATH,
        POWER_PROFILES_IFACE,
    )
    .await;
    let mut profiles_active = false;
    if let Some(ref dbus) = dbus_proxy {
        let props_ok = add_props_rule(dbus, POWER_PROFILES_PATH, POWER_PROFILES_IFACE).await;
        let owner_ok = add_name_owner_rule(dbus, POWER_PROFILES_DEST).await;
        profiles_active = props_ok || owner_ok;
    }
    match profiles_proxy.as_ref() {
        Some(proxy) => {
            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned).await;
        }
        None => {
            let _ = emitter.power_profiles(PowerProfilesStatus::Absent);
        }
    }

    // NetworkManager (optional Wi-Fi): same connection, zero polling (`RequestScan` only on demand).
    let mut nm_active = false;
    if let Some(ref dbus) = dbus_proxy {
        nm_active = add_name_owner_rule(dbus, NM_DEST).await;
        let _ = add_props_rule(dbus, NM_PATH, NM_IFACE).await;
        let _ = add_props_iface_rule(dbus, NM_WIRELESS_IFACE).await;
        let _ = add_props_iface_rule(dbus, NM_DEVICE_IFACE).await;
        let _ = add_signal_rule(dbus, NM_WIRELESS_IFACE, "AccessPointAdded").await;
        let _ = add_signal_rule(dbus, NM_WIRELESS_IFACE, "AccessPointRemoved").await;
    }
    let initial_wifi = network_manager::read_wifi_status(&conn).await;
    let _ = emitter.wifi(initial_wifi);

    // BlueZ (optional Bluetooth): same connection, `ObjectManager` + `PropertiesChanged`, zero polling.
    let mut bt_model = BluetoothModel::default();
    let mut bt_active = false;
    if let Some(ref dbus) = dbus_proxy {
        bt_active = add_name_owner_rule(dbus, BLUEZ_DEST).await;
        let _ = add_object_manager_rule(dbus, BLUEZ_ROOT_PATH, "InterfacesAdded").await;
        let _ = add_object_manager_rule(dbus, BLUEZ_ROOT_PATH, "InterfacesRemoved").await;
        let _ = add_props_iface_rule(dbus, BLUEZ_ADAPTER_IFACE).await;
        let _ = add_props_iface_rule(dbus, BLUEZ_DEVICE_IFACE).await;
    }
    let _ = bluez::load_initial_bluez(&conn, &mut bt_model).await;
    let _ = emitter.bluetooth(bt_model.to_status());

    // Create the single message stream right before entering the poll loop so startup D-Bus
    // replies cannot fill `max_queued` and stall zbus's socket reader.
    let mut stream = MessageStream::from(&conn);
    let mut buffered_signals: VecDeque<zbus::Message> = VecDeque::new();
    let mut last_wifi_refresh: Option<std::time::Instant> = None;
    const WIFI_REFRESH_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(500);

    loop {
        let item = match next_event(&mut stream, &mut buffered_signals, shutdown).await {
            BusItem::Shutdown => break,
            BusItem::Command(cmd) => {
                await_draining(
                    run_command(
                        &conn,
                        profiles_proxy.as_ref(),
                        &mut emitter,
                        &mut profiles_warned,
                        &tx,
                        cmd,
                    ),
                    &mut stream,
                    &mut buffered_signals,
                )
                .await;
                continue;
            }
            BusItem::Message(item) => item,
        };
        let Ok(msg) = item else {
            continue;
        };
        let header = msg.header();
        if header.message_type() != MessageType::Signal {
            continue;
        }
        if header.interface().is_some_and(|i| i.as_str() == DBUS_IFACE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "NameOwnerChanged")
        {
            if let Ok((name, _old, new_owner)) =
                msg.body().deserialize::<(String, String, String)>()
            {
                if profiles_active
                    && name == POWER_PROFILES_DEST
                    && let Some(proxy) = profiles_proxy.as_ref()
                {
                    if new_owner.is_empty() {
                        if !emitter.power_profiles(PowerProfilesStatus::Absent) {
                            break;
                        }
                    } else {
                        await_draining(
                            refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await;
                    }
                } else if nm_active && name == NM_DEST {
                    let status = if new_owner.is_empty() {
                        WifiStatus::Absent
                    } else {
                        await_draining(
                            network_manager::read_wifi_status(&conn),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await
                    };
                    if !emitter.wifi(status) {
                        break;
                    }
                } else if bt_active && name == BLUEZ_DEST {
                    if new_owner.is_empty() {
                        bt_model.clear();
                    } else {
                        let _ = await_draining(
                            bluez::load_initial_bluez(&conn, &mut bt_model),
                            &mut stream,
                            &mut buffered_signals,
                        )
                        .await;
                    }
                    if !emitter.bluetooth(bt_model.to_status()) {
                        break;
                    }
                }
            }
            continue;
        }
        if nm_active
            && header
                .interface()
                .is_some_and(|i| i.as_str() == NM_WIRELESS_IFACE)
            && header.member().is_some_and(|m| {
                m.as_str() == "AccessPointAdded" || m.as_str() == "AccessPointRemoved"
            })
        {
            let now = std::time::Instant::now();
            if last_wifi_refresh.is_none_or(|t| now.duration_since(t) >= WIFI_REFRESH_DEBOUNCE) {
                last_wifi_refresh = Some(now);
                let status = await_draining(
                    network_manager::read_wifi_status(&conn),
                    &mut stream,
                    &mut buffered_signals,
                )
                .await;
                if !emitter.wifi(status) {
                    break;
                }
            }
            continue;
        }
        if bt_active
            && header
                .interface()
                .is_some_and(|i| i.as_str() == OBJECT_MANAGER_IFACE)
        {
            let member = header.member().map(|m| m.as_str().to_owned());
            if member.as_deref() == Some("InterfacesAdded") {
                if let Ok((path, ifaces)) = msg.body().deserialize::<(
                    OwnedObjectPath,
                    HashMap<String, HashMap<String, OwnedVariant>>,
                )>() {
                    bt_model.apply_interfaces_added_map(path.as_str(), &ifaces);
                    if !emitter.bluetooth(bt_model.to_status()) {
                        break;
                    }
                }
            } else if member.as_deref() == Some("InterfacesRemoved")
                && let Ok((path, ifaces)) =
                    msg.body().deserialize::<(OwnedObjectPath, Vec<String>)>()
                && bt_model.apply_interfaces_removed(path.as_str(), &ifaces)
                && !emitter.bluetooth(bt_model.to_status())
            {
                break;
            }
            continue;
        }
        let is_props_changed = header
            .interface()
            .is_some_and(|i| i.as_str() == DBUS_PROPS_IFACE)
            && header
                .member()
                .is_some_and(|m| m.as_str() == "PropertiesChanged");
        if !is_props_changed {
            continue;
        }
        let Some(path) = header.path().map(|p| p.as_str().to_owned()) else {
            continue;
        };
        let Ok((iface, changed, _invalidated)) =
            msg.body()
                .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>()
        else {
            continue;
        };

        if profiles_active
            && path == POWER_PROFILES_PATH
            && iface == POWER_PROFILES_IFACE
            && let Some(proxy) = profiles_proxy.as_ref()
        {
            await_draining(
                refresh_power_profiles(proxy, &mut emitter, &mut profiles_warned),
                &mut stream,
                &mut buffered_signals,
            )
            .await;
        } else if nm_active
            && ((path == NM_PATH && iface == NM_IFACE)
                || iface == NM_WIRELESS_IFACE
                || iface == NM_DEVICE_IFACE)
        {
            let relevant = changed.keys().any(|k| {
                matches!(
                    k.as_str(),
                    "WirelessEnabled"
                        | "ActiveAccessPoint"
                        | "State"
                        | "ActiveConnections"
                        | "Connectivity"
                )
            });
            let now = std::time::Instant::now();
            if relevant
                && last_wifi_refresh.is_none_or(|t| now.duration_since(t) >= WIFI_REFRESH_DEBOUNCE)
            {
                last_wifi_refresh = Some(now);
                let status = await_draining(
                    network_manager::read_wifi_status(&conn),
                    &mut stream,
                    &mut buffered_signals,
                )
                .await;
                if !emitter.wifi(status) {
                    break;
                }
            }
        } else if bt_active && (iface == BLUEZ_ADAPTER_IFACE || iface == BLUEZ_DEVICE_IFACE) {
            if bt_model.apply_properties_changed(&path, &iface, &changed)
                && !emitter.bluetooth(bt_model.to_status())
            {
                break;
            }
        } else if upower_active && path == UPOWER_DISPLAY_PATH && iface == UPOWER_DEVICE_IFACE {
            if upower.apply_changes(&changed) && !emitter.battery(upower.reading()) {
                break;
            }
        } else if session_path.as_deref() == Some(path.as_str())
            && iface == LOGIND_SESSION_IFACE
            && let Some(val) = changed.get("LockedHint")
            && let Ok(locked) = bool::try_from(val)
            && !emitter.locked(locked)
        {
            break;
        }
    }
}

pub(super) enum BusItem {
    Message(zbus::Result<zbus::Message>),
    Command(SystemBusCommand),
    Shutdown,
}

pub(super) async fn next_event(
    stream: &mut MessageStream,
    buffered: &mut VecDeque<zbus::Message>,
    control: &ShutdownSignal,
) -> BusItem {
    poll_fn(|cx| {
        match control.poll_pop(cx.waker()) {
            Poll::Ready(Some(cmd)) => return Poll::Ready(BusItem::Command(cmd)),
            Poll::Ready(None) => return Poll::Ready(BusItem::Shutdown),
            Poll::Pending => {}
        }
        if let Some(msg) = buffered.pop_front() {
            return Poll::Ready(BusItem::Message(Ok(msg)));
        }
        match Pin::new(&mut *stream).poll_next(cx) {
            Poll::Ready(Some(item)) => Poll::Ready(BusItem::Message(item)),
            Poll::Ready(None) => Poll::Ready(BusItem::Shutdown),
            Poll::Pending => Poll::Pending,
        }
    })
    .await
}

/// Polls `fut` to completion while continuously draining `stream` so D-Bus method replies
/// and incoming signals can never fill `max_queued` and deadlock `zbus`'s socket reader.
pub(super) async fn await_draining<F, T>(
    fut: F,
    stream: &mut MessageStream,
    buffered: &mut VecDeque<zbus::Message>,
) -> T
where
    F: std::future::Future<Output = T>,
{
    let mut fut = std::pin::pin!(fut);
    poll_fn(|cx| {
        loop {
            match Pin::new(&mut *stream).poll_next(cx) {
                Poll::Ready(Some(Ok(msg))) => {
                    if msg.header().message_type() == MessageType::Signal {
                        if buffered.len() >= BUFFERED_SIGNAL_CAP {
                            buffered.pop_front();
                        }
                        buffered.push_back(msg);
                    }
                }
                Poll::Ready(Some(Err(_))) => {}
                Poll::Ready(None) | Poll::Pending => break,
            }
        }
        fut.as_mut().poll(cx)
    })
    .await
}
