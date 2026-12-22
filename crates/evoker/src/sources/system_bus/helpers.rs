//! System D-Bus proxy builders, match rules, command dispatch, and initial state readers.

use super::*;

pub(super) async fn build_uncached_proxy(
    conn: &Connection,
    dest: &'static str,
    path: &'static str,
    iface: &'static str,
) -> Option<Proxy<'static>> {
    zbus::proxy::Builder::<Proxy<'static>>::new(conn)
        .destination(dest)
        .path(path)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .ok()
}

pub(super) async fn add_name_owner_rule(dbus: &DBusProxy<'_>, name: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_IFACE)
        .member("NameOwnerChanged")
        .add_arg(name)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

/// Reads `ActiveProfile` + `Profiles`; emits `Absent` once (single warning) if the daemon is missing.
pub(super) async fn refresh_power_profiles(
    proxy: &Proxy<'_>,
    emitter: &mut EventEmitter<'_>,
    warned: &mut bool,
) {
    let status = match read_power_profiles(proxy).await {
        Ok(status) => status,
        Err(err) => {
            warn_once(
                warned,
                &format!("power-profiles-daemon unavailable ({err}); hiding power profile module"),
            );
            PowerProfilesStatus::Absent
        }
    };
    let _ = emitter.power_profiles(status);
}

pub(super) async fn read_power_profiles(proxy: &Proxy<'_>) -> zbus::Result<PowerProfilesStatus> {
    let active: String = proxy.get_property("ActiveProfile").await?;
    let profiles: Vec<HashMap<String, OwnedVariant>> = proxy.get_property("Profiles").await?;
    let names: Vec<String> = profiles
        .iter()
        .filter_map(|dict| {
            dict.get("Profile")
                .and_then(|v| v.downcast_ref::<&str>().ok())
                .map(str::to_owned)
        })
        .collect();
    let available = ProfileSet::from_names(names.iter().map(String::as_str));
    let Some(active) = parse_profile_name(&active) else {
        return Err(zbus::Error::Failure(format!(
            "unknown ActiveProfile `{active}`"
        )));
    };
    Ok(PowerProfilesStatus::Present { active, available })
}

pub(super) async fn run_command(
    conn: &Connection,
    profiles: Option<&Proxy<'_>>,
    emitter: &mut EventEmitter<'_>,
    profiles_warned: &mut bool,
    tx: &Sender<SystemBusEvent>,
    cmd: SystemBusCommand,
) {
    let cmd_dbg = format!("{cmd:?}");
    let result: Result<(), String> = match cmd {
        SystemBusCommand::SetPowerProfile(kind) => match profiles {
            Some(proxy) => {
                let res = proxy
                    .set_property("ActiveProfile", profile_dbus_name(kind))
                    .await
                    .map_err(|e| e.to_string());
                if res.is_ok() {
                    refresh_power_profiles(proxy, emitter, profiles_warned).await;
                }
                res
            }
            None => Err("power-profiles-daemon proxy unavailable".to_owned()),
        },
        SystemBusCommand::Suspend | SystemBusCommand::Reboot | SystemBusCommand::PowerOff => {
            match cmd.logind_method() {
                Some(method) => call_logind(conn, method).await,
                None => Ok(()),
            }
        }
        SystemBusCommand::WifiSetEnabled(enabled) => {
            match network_manager::set_wifi_enabled(conn, enabled).await {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiScan { device_path } => {
            match network_manager::request_wifi_scan(conn, &device_path).await {
                Ok(()) => Ok(()),
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiConnect {
            conn_path,
            device_path,
            ap_path,
        } => {
            match network_manager::activate_saved_connection(
                conn,
                &conn_path,
                &device_path,
                &ap_path,
            )
            .await
            {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::WifiDisconnect { active_conn_path } => {
            match network_manager::deactivate_connection(conn, &active_conn_path).await {
                Ok(()) => {
                    let _ = emitter.wifi_error(None);
                    let status = network_manager::read_wifi_status(conn).await;
                    let _ = emitter.wifi(status);
                    Ok(())
                }
                Err(err) => {
                    let label = format!("{err:?}");
                    let _ = emitter.wifi_error(Some(err));
                    Err(label)
                }
            }
        }
        SystemBusCommand::BluetoothSetPowered {
            adapter_path,
            powered,
        } => match bluez::set_adapter_powered(conn, &adapter_path, powered).await {
            Ok(()) => {
                let _ = emitter.bluetooth_error(None);
                Ok(())
            }
            Err(err) => {
                let label = format!("{err:?}");
                let _ = emitter.bluetooth_error(Some(err));
                Err(label)
            }
        },
        SystemBusCommand::BluetoothConnect { device_path } => {
            let _ = emitter.bluetooth_error(None);
            let tx_clone = tx.clone();
            bluez::run_device_action_with_timeout(conn.clone(), device_path, true, move |res| {
                if let Err(err) = res {
                    let _ = writeln!(
                        io::stderr(),
                        "{}: warning: Bluetooth connect failed: {err:?}",
                        evoker_core::APP_ID
                    );
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(Some(err)));
                } else {
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(None));
                }
            });
            Ok(())
        }
        SystemBusCommand::BluetoothDisconnect { device_path } => {
            let _ = emitter.bluetooth_error(None);
            let tx_clone = tx.clone();
            bluez::run_device_action_with_timeout(conn.clone(), device_path, false, move |res| {
                if let Err(err) = res {
                    let _ = writeln!(
                        io::stderr(),
                        "{}: warning: Bluetooth disconnect failed: {err:?}",
                        evoker_core::APP_ID
                    );
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(Some(err)));
                } else {
                    let _ = tx_clone.send(SystemBusEvent::BluetoothError(None));
                }
            });
            Ok(())
        }
    };
    if let Err(err) = result {
        let _ = writeln!(
            io::stderr(),
            "{}: warning: system D-Bus command {cmd_dbg} failed: {err}",
            evoker_core::APP_ID
        );
    }
}

pub(super) async fn call_logind(conn: &Connection, method: &str) -> Result<(), String> {
    let manager = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(LOGIND_PATH)
        .interface(LOGIND_MANAGER_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .map_err(|e| e.to_string())?;
    manager
        .call_method(method, &(false,))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(super) async fn add_props_rule(dbus: &DBusProxy<'_>, path: &str, arg0: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_PROPS_IFACE)
        .member("PropertiesChanged")
        .path(path)
        .add_arg(arg0)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

pub(super) async fn add_props_iface_rule(dbus: &DBusProxy<'_>, arg0: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(DBUS_PROPS_IFACE)
        .member("PropertiesChanged")
        .add_arg(arg0)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

pub(super) async fn add_signal_rule(dbus: &DBusProxy<'_>, iface: &str, member: &str) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(iface)
        .member(member)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

pub(super) async fn add_object_manager_rule(
    dbus: &DBusProxy<'_>,
    path: &str,
    member: &str,
) -> bool {
    let Ok(rule) = MatchRule::builder()
        .msg_type(MessageType::Signal)
        .interface(OBJECT_MANAGER_IFACE)
        .member(member)
        .path(path)
        .build()
    else {
        return false;
    };
    dbus.add_match_rule(rule).await.is_ok()
}

pub(super) async fn read_initial_upower(conn: &Connection) -> zbus::Result<UpowerDeviceState> {
    let proxy = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(UPOWER_DEST)
        .path(UPOWER_DISPLAY_PATH)
        .interface(UPOWER_DEVICE_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    let is_present: bool = proxy.get_property("IsPresent").await?;
    let device_type: u32 = proxy.get_property("Type").await?;
    let percentage: f64 = proxy.get_property("Percentage").await.unwrap_or(0.0);
    let state: u32 = proxy.get_property("State").await.unwrap_or(0);
    Ok(UpowerDeviceState {
        is_present,
        device_type,
        percentage,
        state,
    })
}

pub(super) async fn resolve_logind_session(conn: &Connection) -> zbus::Result<String> {
    let manager = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(LOGIND_PATH)
        .interface(LOGIND_MANAGER_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    if let Ok(reply) = manager
        .call_method("GetSessionByPID", &(std::process::id(),))
        .await
        && let Ok(path) = reply.body().deserialize::<OwnedObjectPath>()
    {
        return Ok(path.as_str().to_owned());
    }
    if let Ok(session_id) = std::env::var("XDG_SESSION_ID") {
        let trimmed = session_id.trim();
        if !trimmed.is_empty() {
            let reply = manager.call_method("GetSession", &(trimmed,)).await?;
            let path: OwnedObjectPath = reply.body().deserialize()?;
            return Ok(path.as_str().to_owned());
        }
    }
    let reply = manager.call_method("GetSession", &("auto",)).await?;
    let path: OwnedObjectPath = reply.body().deserialize()?;
    Ok(path.as_str().to_owned())
}

pub(super) async fn read_initial_locked_hint(
    conn: &Connection,
    session_path: &str,
) -> zbus::Result<bool> {
    let proxy = zbus::proxy::Builder::<Proxy<'_>>::new(conn)
        .destination(LOGIND_DEST)
        .path(session_path)
        .interface(LOGIND_SESSION_IFACE)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    proxy.get_property("LockedHint").await
}

pub(super) fn warn_once(warned: &mut bool, message: &str) {
    if !*warned {
        *warned = true;
        let _ = writeln!(io::stderr(), "{}: warning: {message}", evoker_core::APP_ID);
    }
}
