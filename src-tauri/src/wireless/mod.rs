pub mod auto_router;
pub mod bluetooth;
pub mod hid_win32;
pub mod monitor;
pub mod provider;
pub mod providers;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use provider::WirelessHeadsetProvider;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PowerState {
    On,
    Off,
    Unknown,
}

impl PowerState {
    pub fn as_str(&self) -> &'static str {
        match self {
            PowerState::On => "On",
            PowerState::Off => "Off",
            PowerState::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WirelessDeviceSnapshot {
    pub provider_id: &'static str,
    pub model_name: &'static str,
    pub vid: u16,
    pub pid: u16,
    pub device_path: String,
    pub container_id: Option<String>,
    pub name_patterns: &'static [&'static str],
    pub power_state: PowerState,
    pub battery_level: Option<u8>,
    pub is_charging: Option<bool>,
}

impl WirelessDeviceSnapshot {
    /// Checks whether a Windows audio endpoint belongs to this wireless dongle.
    ///
    /// Safeguards for dual-mode (2.4 GHz + Bluetooth) headsets:
    /// 1. Never matches a Bluetooth-enumerated endpoint (`BTH*`) to a USB HID dongle.
    /// 2. When both `ContainerId` GUIDs are present, requires an exact case-insensitive match
    ///    (never falls back to name patterns when the GUIDs differ).
    /// 3. Falls back to model name substrings only when a `ContainerId` is missing/empty.
    pub fn matches_endpoint(
        &self,
        endpoint_container_id: Option<&str>,
        endpoint_enumerator: Option<&str>,
        endpoint_name: &str,
    ) -> bool {
        if let Some(enum_name) = endpoint_enumerator {
            if enum_name.to_uppercase().contains("BTH") {
                return false;
            }
        }

        if let (Some(snap_cid), Some(ep_cid)) = (self.container_id.as_deref(), endpoint_container_id)
        {
            if !snap_cid.is_empty() && !ep_cid.is_empty() {
                return snap_cid.eq_ignore_ascii_case(ep_cid);
            }
        }

        let name_lower = endpoint_name.to_lowercase();
        self.name_patterns
            .iter()
            .any(|pattern| name_lower.contains(pattern))
    }
}

pub struct WirelessRegistry {
    providers: Vec<Arc<dyn WirelessHeadsetProvider>>,
}

impl WirelessRegistry {
    pub fn new(providers: Vec<Arc<dyn WirelessHeadsetProvider>>) -> Self {
        Self { providers }
    }

    pub fn default_registry() -> Self {
        Self::new(providers::default_providers())
    }

    pub fn providers(&self) -> &[Arc<dyn WirelessHeadsetProvider>] {
        &self.providers
    }
}

pub type WirelessStateMap = Arc<RwLock<HashMap<String, WirelessDeviceSnapshot>>>;

static GLOBAL_STATE: OnceLock<WirelessStateMap> = OnceLock::new();

pub fn global_state() -> &'static WirelessStateMap {
    GLOBAL_STATE.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// Returns the matching wireless dongle snapshot for a Windows audio endpoint, if any.
pub fn get_snapshot_for_endpoint(
    endpoint_container_id: Option<&str>,
    endpoint_enumerator: Option<&str>,
    endpoint_name: &str,
) -> Option<WirelessDeviceSnapshot> {
    let map = global_state().read().ok()?;
    map.values()
        .find(|snap| snap.matches_endpoint(endpoint_container_id, endpoint_enumerator, endpoint_name))
        .cloned()
}

/// Starts the background multi-device wireless HID monitor and Bluetooth monitor.
pub fn start_monitor(app: tauri::AppHandle) {
    let registry = WirelessRegistry::default_registry();
    bluetooth::spawn_bluetooth_monitor(app.clone());
    monitor::spawn_monitor(app, registry, global_state().clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(container_id: Option<&str>) -> WirelessDeviceSnapshot {
        WirelessDeviceSnapshot {
            provider_id: "hyperx-cloud3s-wireless",
            model_name: "HyperX Cloud III S Wireless",
            vid: 0x03F0,
            pid: 0x06BE,
            device_path: r"\\?\hid#test".to_string(),
            container_id: container_id.map(str::to_string),
            name_patterns: &["hyperx cloud iii s", "cloud iii s"],
            power_state: PowerState::On,
            battery_level: Some(80),
            is_charging: Some(false),
        }
    }

    #[test]
    fn matches_by_container_id_case_insensitively() {
        let snap = sample_snapshot(Some("{12345678-ABCD-1234-ABCD-1234567890AB}"));
        assert!(snap.matches_endpoint(
            Some("{12345678-abcd-1234-abcd-1234567890ab}"),
            Some("USB"),
            "Headphones (USB Audio)"
        ));
    }

    #[test]
    fn rejects_mismatched_container_id_even_if_name_matches() {
        let snap = sample_snapshot(Some("{AAAA}"));
        assert!(!snap.matches_endpoint(
            Some("{BBBB}"),
            Some("USB"),
            "Headphones (2- HyperX Cloud III S Wireless)"
        ));
    }

    #[test]
    fn rejects_bluetooth_enumerated_endpoint_even_if_name_matches() {
        let snap = sample_snapshot(Some("{AAAA}"));
        assert!(!snap.matches_endpoint(
            None,
            Some("BTHENUM"),
            "Headphones (2- HyperX Cloud III S Wireless)"
        ));
        assert!(!snap.matches_endpoint(
            Some("{AAAA}"),
            Some("BTHHFENUM"),
            "Headset (HyperX Cloud III S Wireless)"
        ));
    }

    #[test]
    fn falls_back_to_name_patterns_only_when_container_id_missing() {
        let snap = sample_snapshot(Some("{AAAA}"));
        assert!(snap.matches_endpoint(
            None,
            Some("USB"),
            "Headset Earphone (HyperX Cloud III S Wireless)"
        ));
        assert!(!snap.matches_endpoint(None, Some("USB"), "Realtek High Definition Audio"));
    }
}
