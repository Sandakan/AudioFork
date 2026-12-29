use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};

use super::auto_router;
use super::hid_win32::{enumerate_matching, DiscoveredHidDevice, HidHandle, HidReadOutcome};
use super::provider::{WirelessEvent, WirelessHeadsetProvider};
use super::{PowerState, WirelessDeviceSnapshot, WirelessRegistry, WirelessStateMap};

const DISCOVERY_INTERVAL: Duration = Duration::from_secs(3);
const READ_POLL_TIMEOUT_MS: u32 = 250;

pub fn spawn_monitor(app: AppHandle, registry: WirelessRegistry, state_map: WirelessStateMap) {
    let active_paths: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let providers: Vec<Arc<dyn WirelessHeadsetProvider>> = registry.providers().to_vec();

    thread::Builder::new()
        .name("audiofork-wireless-discovery".to_string())
        .spawn(move || loop {
            for provider in &providers {
                let criteria = provider.match_criteria();
                let found = enumerate_matching(&criteria);

                for dev in found {
                    let already_active = active_paths
                        .lock()
                        .map(|mut set| !set.insert(dev.device_path.clone()))
                        .unwrap_or(true);

                    if already_active {
                        continue;
                    }

                    let app_clone = app.clone();
                    let provider_clone = provider.clone();
                    let state_clone = state_map.clone();
                    let active_clone = active_paths.clone();
                    let path_for_cleanup = dev.device_path.clone();

                    let _ = thread::Builder::new()
                        .name(format!("audiofork-hid-{}", provider.id()))
                        .spawn(move || {
                            run_device_worker(app_clone, provider_clone, dev, state_clone);
                            if let Ok(mut set) = active_clone.lock() {
                                set.remove(&path_for_cleanup);
                            }
                        });
                }
            }

            thread::sleep(DISCOVERY_INTERVAL);
        })
        .ok();
}

fn query_with_matcher<T, F>(
    handle: &HidHandle,
    request: &[u8],
    timeout_ms: u32,
    mut matcher: F,
) -> Result<Option<T>, String>
where
    F: FnMut(&[u8]) -> Option<T>,
{
    handle.write_report(request)?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);

    while Instant::now() < deadline {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(1, READ_POLL_TIMEOUT_MS as u128) as u32;

        match handle.read_report_timeout(remaining)? {
            HidReadOutcome::Report(report) => {
                if let Some(parsed) = matcher(&report) {
                    return Ok(Some(parsed));
                }
            }
            HidReadOutcome::Timeout => continue,
        }
    }

    Ok(None)
}

fn query_telemetry_best_effort(
    handle: &HidHandle,
    provider: &dyn WirelessHeadsetProvider,
    state_map: &WirelessStateMap,
    device_path: &str,
) -> bool {
    let mut battery: Option<u8> = None;
    let mut charging: Option<bool> = None;
    let mut saw_standby_sentinel = false;

    if let Some(req) = provider.build_battery_query(handle.output_len) {
        if let Ok(Some(parsed)) = query_with_matcher(
            handle,
            &req,
            provider.query_timeout_ms(),
            |r| provider.parse_battery_reply(r),
        ) {
            match parsed {
                Some(pct) => battery = Some(pct),
                None => saw_standby_sentinel = true,
            }
        }
    }

    if !saw_standby_sentinel {
        if let Some(req) = provider.build_charging_query(handle.output_len) {
            if let Ok(Some(parsed)) = query_with_matcher(
                handle,
                &req,
                provider.query_timeout_ms(),
                |r| provider.parse_charging_reply(r),
            ) {
                match parsed {
                    Some(chg) => charging = Some(chg),
                    None => saw_standby_sentinel = true,
                }
            }
        }
    }

    if let Ok(mut map) = state_map.write() {
        if let Some(snap) = map.get_mut(device_path) {
            if saw_standby_sentinel {
                snap.power_state = PowerState::Off;
                snap.battery_level = None;
                snap.is_charging = None;
            } else {
                if battery.is_some() {
                    snap.battery_level = battery;
                }
                if charging.is_some() {
                    snap.is_charging = charging;
                }
            }
        }
    }

    saw_standby_sentinel
}

fn emit_state_changed(app: &AppHandle) {
    let _ = app.emit("wireless-state-changed", ());
}

fn update_power_state(
    app: &AppHandle,
    state_map: &WirelessStateMap,
    device_path: &str,
    new_state: PowerState,
    notify_transitions: bool,
) -> Option<(PowerState, WirelessDeviceSnapshot)> {
    let mut transition = None;
    if let Ok(mut map) = state_map.write() {
        if let Some(snap) = map.get_mut(device_path) {
            let old = snap.power_state;
            if old != new_state {
                snap.power_state = new_state;
                if new_state == PowerState::Off {
                    snap.battery_level = None;
                    snap.is_charging = None;
                }
                transition = Some((old, snap.clone()));
            }
        }
    }

    if let Some((old, snap)) = transition {
        emit_state_changed(app);
        if notify_transitions {
            match (old, snap.power_state) {
                (PowerState::On, PowerState::Off) => {
                    auto_router::handle_power_off(app, &snap);
                }
                (PowerState::Off, PowerState::On) => {
                    auto_router::handle_power_on(app, &snap);
                }
                _ => {}
            }
        }
        return Some((old, snap));
    }

    None
}

fn run_device_worker(
    app: AppHandle,
    provider: Arc<dyn WirelessHeadsetProvider>,
    device: DiscoveredHidDevice,
    state_map: WirelessStateMap,
) {
    let Ok(handle) = HidHandle::open(&device) else {
        return;
    };

    let device_path = device.device_path.clone();
    let snapshot = WirelessDeviceSnapshot {
        provider_id: provider.id(),
        model_name: provider.model_name(),
        vid: device.vendor_id,
        pid: device.product_id,
        device_path: device_path.clone(),
        container_id: device.container_id.clone(),
        name_patterns: provider.endpoint_name_patterns(),
        power_state: PowerState::Unknown,
        battery_level: None,
        is_charging: None,
    };

    if let Ok(mut map) = state_map.write() {
        map.insert(device_path.clone(), snapshot);
    }

    // Initial link probe.
    let link_req = provider.build_link_query(handle.output_len);
    let initial_on = match query_with_matcher(
        &handle,
        &link_req,
        provider.query_timeout_ms(),
        |r| provider.parse_link_reply(r),
    ) {
        Ok(Some(Some(true))) => true,
        Ok(Some(Some(false))) | Ok(Some(None)) | Ok(None) => false,
        Err(_) => {
            if let Ok(mut map) = state_map.write() {
                map.remove(&device_path);
            }
            emit_state_changed(&app);
            return;
        }
    };

    let initial_state = if initial_on {
        PowerState::On
    } else {
        PowerState::Off
    };
    update_power_state(&app, &state_map, &device_path, initial_state, false);

    if initial_on {
        let _ = query_telemetry_best_effort(&handle, provider.as_ref(), &state_map, &device_path);
        emit_state_changed(&app);
    }

    let poll_interval = Duration::from_secs(provider.fallback_poll_interval_secs().max(10));
    let wake_delay = Duration::from_millis(provider.wake_refresh_delay_ms());
    let mut last_poll = Instant::now();
    let mut pending_wake_refresh: Option<Instant> = None;

    loop {
        match handle.read_report_timeout(READ_POLL_TIMEOUT_MS) {
            Ok(HidReadOutcome::Report(report)) => {
                if let Some(event) = provider.parse_notification(&report) {
                    match event {
                        WirelessEvent::LinkChanged(linked) => {
                            let target = if linked {
                                PowerState::On
                            } else {
                                PowerState::Off
                            };
                            let changed = update_power_state(
                                &app,
                                &state_map,
                                &device_path,
                                target,
                                true,
                            );
                            if linked && changed.is_some() {
                                pending_wake_refresh = Some(Instant::now() + wake_delay);
                                last_poll = Instant::now();
                            } else if !linked {
                                pending_wake_refresh = None;
                            }
                        }
                        WirelessEvent::BatteryChanged(pct) => {
                            let woke = update_power_state(
                                &app,
                                &state_map,
                                &device_path,
                                PowerState::On,
                                true,
                            )
                            .is_some();
                            if let Ok(mut map) = state_map.write() {
                                if let Some(snap) = map.get_mut(&device_path) {
                                    snap.battery_level = Some(pct);
                                }
                            }
                            if woke {
                                pending_wake_refresh = Some(Instant::now() + wake_delay);
                            }
                            emit_state_changed(&app);
                        }
                        WirelessEvent::ChargingChanged(chg) => {
                            let woke = update_power_state(
                                &app,
                                &state_map,
                                &device_path,
                                PowerState::On,
                                true,
                            )
                            .is_some();
                            if let Ok(mut map) = state_map.write() {
                                if let Some(snap) = map.get_mut(&device_path) {
                                    snap.is_charging = Some(chg);
                                }
                            }
                            if woke {
                                pending_wake_refresh = Some(Instant::now() + wake_delay);
                            }
                            emit_state_changed(&app);
                        }
                    }
                }
            }
            Ok(HidReadOutcome::Timeout) => {}
            Err(_) => {
                // Dongle unplugged or stream faulted.
                break;
            }
        }

        // Run debounced wake refresh if scheduled.
        if let Some(due) = pending_wake_refresh {
            if Instant::now() >= due {
                pending_wake_refresh = None;
                let standby = query_telemetry_best_effort(
                    &handle,
                    provider.as_ref(),
                    &state_map,
                    &device_path,
                );
                if standby {
                    update_power_state(&app, &state_map, &device_path, PowerState::Off, true);
                } else {
                    emit_state_changed(&app);
                }
            }
        }

        // Periodic fallback poll while connected to catch silent disconnects.
        let is_on = state_map
            .read()
            .ok()
            .and_then(|m| m.get(&device_path).map(|s| s.power_state == PowerState::On))
            .unwrap_or(false);

        if is_on && pending_wake_refresh.is_none() && last_poll.elapsed() >= poll_interval {
            last_poll = Instant::now();
            if let Some(req) = provider.build_battery_query(handle.output_len) {
                match query_with_matcher(
                    &handle,
                    &req,
                    provider.query_timeout_ms(),
                    |r| provider.parse_battery_reply(r),
                ) {
                    Ok(Some(Some(pct))) => {
                        if let Ok(mut map) = state_map.write() {
                            if let Some(snap) = map.get_mut(&device_path) {
                                snap.battery_level = Some(pct);
                            }
                        }
                        emit_state_changed(&app);
                    }
                    Ok(Some(None)) | Ok(None) => {
                        update_power_state(&app, &state_map, &device_path, PowerState::Off, true);
                    }
                    Err(_) => {
                        break;
                    }
                }
            }
        }
    }

    if let Ok(mut map) = state_map.write() {
        map.remove(&device_path);
    }
    emit_state_changed(&app);
}
