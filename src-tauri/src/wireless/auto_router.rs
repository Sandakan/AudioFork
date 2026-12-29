use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::audio::{devices, router, sessions};
use crate::hotkeys::TRAY_ID;
use crate::models::AudioDevice;

use super::WirelessDeviceSnapshot;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirelessRoutingConfig {
    #[serde(default = "default_true")]
    pub auto_reroute_on_power_off: bool,
    #[serde(default = "default_true")]
    pub auto_restore_on_power_on: bool,
    #[serde(default)]
    pub preferred_fallback_device_id: Option<String>,
}

impl Default for WirelessRoutingConfig {
    fn default() -> Self {
        Self {
            auto_reroute_on_power_off: true,
            auto_restore_on_power_on: true,
            preferred_fallback_device_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WirelessRoutingEvent {
    pub kind: String, // "auto-rerouted" | "auto-restored" | "suggestion" | "powered-on" | "powered-off"
    pub message: String,
    pub headset_device_id: Option<String>,
    pub headset_name: String,
    pub fallback_device_id: Option<String>,
    pub fallback_device_name: Option<String>,
    pub was_default: bool,
    pub rerouted_count: usize,
}

#[derive(Debug, Clone)]
struct PendingRestoreSnapshot {
    headset_device_id: String,
    was_default: bool,
    rerouted_pids: Vec<u32>,
}

static PENDING_RESTORES: OnceLock<Mutex<HashMap<String, PendingRestoreSnapshot>>> = OnceLock::new();

fn pending_restores() -> &'static Mutex<HashMap<String, PendingRestoreSnapshot>> {
    PENDING_RESTORES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("Failed to resolve app config dir: {}", e))?;
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create config dir: {}", e))?;
    Ok(dir.join("wireless.json"))
}

pub fn load_config(app: &AppHandle) -> WirelessRoutingConfig {
    let Ok(path) = config_path(app) else {
        return WirelessRoutingConfig::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return WirelessRoutingConfig::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_config(app: &AppHandle, config: &WirelessRoutingConfig) -> Result<(), String> {
    let path = config_path(app)?;
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Failed to serialize wireless config: {}", e))?;
    fs::write(path, json).map_err(|e| format!("Failed to write wireless config: {}", e))
}

fn update_tray_tooltip(app: &AppHandle, tooltip: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

/// Selects the best fallback output device, excluding the headset being powered off
/// and any other unavailable or powered-off wireless devices.
pub fn select_fallback_output<'a>(
    all_devices: &'a [AudioDevice],
    exclude_device_id: &str,
    preferred_id: Option<&str>,
) -> Option<&'a AudioDevice> {
    let candidates = || {
        all_devices.iter().filter(|d| {
            d.device_type == "render" && d.id != exclude_device_id && d.is_available()
        })
    };

    if let Some(pref) = preferred_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = candidates().find(|d| d.id == pref) {
            return Some(found);
        }
    }

    candidates().next()
}

/// Switches the Windows default output (if requested) and reroutes all active apps currently on `from_device_id`
/// to `to_device_id`. Used both by automatic rerouting and the UI's 1-click suggestion / undo toast.
pub fn switch_routed_apps_to_device(
    from_device_id: &str,
    to_device_id: &str,
    switch_default: bool,
) -> Result<usize, String> {
    if switch_default {
        router::set_default_device(to_device_id)?;
    }

    let active_sessions = sessions::list_sessions().unwrap_or_default();
    let mut moved = 0usize;
    for session in active_sessions {
        if session.state != "Expired"
            && session.pid != 0
            && session.current_device_id.as_deref() == Some(from_device_id)
            && router::route_pid_to_device(session.pid, to_device_id).is_ok()
        {
            moved += 1;
        }
    }

    Ok(moved)
}

pub fn handle_power_off(app: &AppHandle, snapshot: &WirelessDeviceSnapshot) {
    let Ok(all_devices) = devices::list_devices() else {
        return;
    };

    let Some(headset_ep) = all_devices.iter().find(|d| {
        d.device_type == "render"
            && d.state == "Active"
            && d.is_wireless_dongle
            && snapshot.matches_endpoint(None, None, &d.name)
    }) else {
        return;
    };

    handle_endpoint_power_off(
        app,
        &snapshot.device_path,
        &headset_ep.id,
        &headset_ep.name,
        headset_ep.is_default,
    );
}

/// Shared power-off / disconnect handler used by both 2.4 GHz HID dongles and Bluetooth devices.
pub fn handle_endpoint_power_off(
    app: &AppHandle,
    restore_key: &str,
    headset_id: &str,
    headset_name: &str,
    was_default: bool,
) {
    let config = load_config(app);
    let Ok(all_devices) = devices::list_devices() else {
        return;
    };

    let affected_pids: Vec<u32> = sessions::list_sessions()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| {
            s.state != "Expired"
                && s.pid != 0
                && s.current_device_id.as_deref() == Some(headset_id)
        })
        .map(|s| s.pid)
        .collect();

    if !was_default && affected_pids.is_empty() {
        let _ = app.emit(
            "wireless-routing-event",
            WirelessRoutingEvent {
                kind: "powered-off".to_string(),
                message: format!("{} powered off", headset_name),
                headset_device_id: Some(headset_id.to_string()),
                headset_name: headset_name.to_string(),
                fallback_device_id: None,
                fallback_device_name: None,
                was_default: false,
                rerouted_count: 0,
            },
        );
        return;
    }

    let Some(fallback) = select_fallback_output(
        &all_devices,
        headset_id,
        config.preferred_fallback_device_id.as_deref(),
    ) else {
        let _ = app.emit(
            "wireless-routing-event",
            WirelessRoutingEvent {
                kind: "powered-off".to_string(),
                message: format!("{} powered off — no other active output available", headset_name),
                headset_device_id: Some(headset_id.to_string()),
                headset_name: headset_name.to_string(),
                fallback_device_id: None,
                fallback_device_name: None,
                was_default,
                rerouted_count: 0,
            },
        );
        return;
    };

    let fallback_id = fallback.id.clone();
    let fallback_name = fallback.name.clone();

    if config.auto_reroute_on_power_off {
        if was_default {
            let _ = router::set_default_device(&fallback_id);
        }
        let mut rerouted_pids = Vec::new();
        for pid in affected_pids {
            if router::route_pid_to_device(pid, &fallback_id).is_ok() {
                rerouted_pids.push(pid);
            }
        }

        if let Ok(mut map) = pending_restores().lock() {
            map.insert(
                restore_key.to_string(),
                PendingRestoreSnapshot {
                    headset_device_id: headset_id.to_string(),
                    was_default,
                    rerouted_pids: rerouted_pids.clone(),
                },
            );
        }

        let msg = format!("{} powered off — switched to {}", headset_name, fallback_name);
        update_tray_tooltip(app, &format!("AudioFork — {}", msg));
        let _ = app.emit(
            "wireless-routing-event",
            WirelessRoutingEvent {
                kind: "auto-rerouted".to_string(),
                message: msg,
                headset_device_id: Some(headset_id.to_string()),
                headset_name: headset_name.to_string(),
                fallback_device_id: Some(fallback_id),
                fallback_device_name: Some(fallback_name),
                was_default,
                rerouted_count: rerouted_pids.len(),
            },
        );
    } else {
        let msg = format!("{} powered off — switch to {}?", headset_name, fallback_name);
        let _ = app.emit(
            "wireless-routing-event",
            WirelessRoutingEvent {
                kind: "suggestion".to_string(),
                message: msg,
                headset_device_id: Some(headset_id.to_string()),
                headset_name: headset_name.to_string(),
                fallback_device_id: Some(fallback_id),
                fallback_device_name: Some(fallback_name),
                was_default,
                rerouted_count: affected_pids.len(),
            },
        );
    }
}

pub fn handle_power_on(app: &AppHandle, snapshot: &WirelessDeviceSnapshot) {
    let all_devices = devices::list_devices().unwrap_or_default();
    let headset_ep = all_devices.iter().find(|d| {
        d.device_type == "render"
            && d.state == "Active"
            && d.is_wireless_dongle
            && snapshot.matches_endpoint(None, None, &d.name)
    });
    let headset_name = headset_ep
        .map(|d| d.name.as_str())
        .unwrap_or(snapshot.model_name);

    handle_endpoint_power_on(
        app,
        &snapshot.device_path,
        headset_ep.map(|d| d.id.as_str()),
        headset_name,
    );
}

/// Shared power-on / reconnect handler used by both 2.4 GHz HID dongles and Bluetooth devices.
pub fn handle_endpoint_power_on(
    app: &AppHandle,
    restore_key: &str,
    headset_id: Option<&str>,
    headset_name: &str,
) {
    let config = load_config(app);
    let pending = pending_restores()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(restore_key));

    if config.auto_restore_on_power_on {
        if let Some(restore) = pending {
            if restore.was_default {
                let _ = router::set_default_device(&restore.headset_device_id);
            }
            let active_pids: Vec<u32> = sessions::list_sessions()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s.state != "Expired")
                .map(|s| s.pid)
                .collect();

            let mut restored_count = 0usize;
            for pid in restore.rerouted_pids {
                if active_pids.contains(&pid)
                    && router::route_pid_to_device(pid, &restore.headset_device_id).is_ok()
                {
                    restored_count += 1;
                }
            }

            let msg = format!("{} powered on — restored audio routing", headset_name);
            update_tray_tooltip(app, &format!("AudioFork — {}", msg));
            let _ = app.emit(
                "wireless-routing-event",
                WirelessRoutingEvent {
                    kind: "auto-restored".to_string(),
                    message: msg,
                    headset_device_id: Some(restore.headset_device_id),
                    headset_name: headset_name.to_string(),
                    fallback_device_id: None,
                    fallback_device_name: None,
                    was_default: restore.was_default,
                    rerouted_count: restored_count,
                },
            );
            return;
        }
    }

    let _ = app.emit(
        "wireless-routing-event",
        WirelessRoutingEvent {
            kind: "powered-on".to_string(),
            message: format!("{} powered on", headset_name),
            headset_device_id: headset_id.map(str::to_string),
            headset_name: headset_name.to_string(),
            fallback_device_id: None,
            fallback_device_name: None,
            was_default: false,
            rerouted_count: 0,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_device(id: &str, name: &str, state: &str, power_state: Option<&str>) -> AudioDevice {
        AudioDevice {
            id: id.to_string(),
            name: name.to_string(),
            is_default: false,
            device_type: "render".to_string(),
            state: state.to_string(),
            icon: None,
            volume: Some(1.0),
            is_muted: Some(false),
            battery_level: None,
            is_charging: None,
            power_state: power_state.map(str::to_string),
            is_wireless_dongle: power_state.is_some(),
            connection_type: power_state.map(|_| "2.4 GHz Wireless".to_string()),
        }
    }

    #[test]
    fn prefers_configured_fallback_when_available() {
        let list = vec![
            mk_device("headset", "HyperX Cloud III S", "Active", Some("Off")),
            mk_device("speakers", "Speakers", "Active", None),
            mk_device("monitor", "Monitor HDMI", "Active", None),
        ];

        let chosen = select_fallback_output(&list, "headset", Some("monitor")).unwrap();
        assert_eq!(chosen.id, "monitor");
    }

    #[test]
    fn skips_unavailable_preferred_and_other_off_wireless_devices() {
        let list = vec![
            mk_device("headset1", "HyperX Cloud III S", "Active", Some("Off")),
            mk_device("headset2", "Other Wireless", "Active", Some("Off")),
            mk_device("unplugged", "Old Speakers", "Unplugged", None),
            mk_device("desk", "Desk Speakers", "Active", None),
        ];

        let chosen = select_fallback_output(&list, "headset1", Some("unplugged")).unwrap();
        assert_eq!(chosen.id, "desk");
    }

    #[test]
    fn returns_none_when_no_other_available_output_exists() {
        let list = vec![
            mk_device("headset", "HyperX Cloud III S", "Active", Some("Off")),
            mk_device("disabled", "Speakers", "Disabled", None),
        ];

        assert!(select_fallback_output(&list, "headset", None).is_none());
    }
}
