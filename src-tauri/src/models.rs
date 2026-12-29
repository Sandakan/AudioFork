use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub device_type: String, // "render" (Playback) or "capture" (Recording)
    pub state: String,       // "Active", "Disabled", "NotPresent", "Unplugged"
    pub icon: Option<String>,
    pub volume: Option<f32>,
    pub is_muted: Option<bool>,
    pub battery_level: Option<u8>,
    pub is_charging: Option<bool>,
    pub power_state: Option<String>, // "On", "Off", "Unknown" (None for non-wireless/untracked)
    pub is_wireless_dongle: bool,
    pub connection_type: Option<String>, // "2.4 GHz Wireless", "Bluetooth", "USB", "HDMI / DP", "3.5mm / Analog", "Virtual"
}

impl AudioDevice {
    /// Returns true if the Windows endpoint is active and the wireless headset (if tracked) is not powered off.
    pub fn is_available(&self) -> bool {
        self.state == "Active" && self.power_state.as_deref() != Some("Off")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSession {
    pub pid: u32,
    pub app_name: String,
    pub process_name: String,
    pub icon: Option<String>,
    pub volume: f32,
    pub is_muted: bool,
    pub current_device_id: Option<String>,
    pub state: String, // "Active", "Inactive", "Expired"
}
