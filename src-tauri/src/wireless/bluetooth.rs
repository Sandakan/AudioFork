//! Background Bluetooth PnP battery monitor and connection transition watcher.
//!
//! Reads Windows' native `DEVPKEY_Bluetooth_Battery` (`{104EA319-6EE2-4701-BD47-8DDBF425BBE5}`, pid 2)
//! on a 30s background loop and caches battery percentage by `ContainerId` GUID so
//! `audio::devices::list_devices()` stays fast and non-blocking.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use crate::audio::devices;

use super::auto_router;

const BLUETOOTH_POLL_INTERVAL: Duration = Duration::from_secs(30);

type BluetoothBatteryCache = Arc<RwLock<HashMap<String, u8>>>;

static BT_CACHE: OnceLock<BluetoothBatteryCache> = OnceLock::new();

fn battery_cache() -> &'static BluetoothBatteryCache {
    BT_CACHE.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// Validates a raw `DEVPKEY_Bluetooth_Battery` byte value (`0..=100`).
pub fn parse_battery_byte(raw: u8) -> Option<u8> {
    if raw <= 100 {
        Some(raw)
    } else {
        None
    }
}

/// Returns the cached Bluetooth battery percentage for the given canonical `ContainerId` GUID.
pub fn get_battery_for_container(container_id: &str) -> Option<u8> {
    let key = container_id.to_lowercase();
    battery_cache().read().ok()?.get(&key).copied()
}

#[cfg(windows)]
fn scan_bluetooth_batteries() -> HashMap<String, u8> {
    use std::mem::size_of;
    use std::ptr;

    use windows::core::GUID;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_ContainerId, DEVPROPTYPE, DEVPROP_TYPE_BYTE,
    };
    use windows::Win32::Foundation::DEVPROPKEY;

    const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };

    let mut result = HashMap::new();

    unsafe {
        let Ok(dev_info) =
            SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
        else {
            return result;
        };

        let mut index = 0u32;
        loop {
            let mut dev_data = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };

            if SetupDiEnumDeviceInfo(dev_info, index, &mut dev_data).is_err() {
                break;
            }
            index += 1;

            let mut prop_type = DEVPROPTYPE::default();
            let mut bat_buf = [0u8; 4];
            let mut required_size = 0u32;

            let bat_ok = SetupDiGetDevicePropertyW(
                dev_info,
                &dev_data,
                &DEVPKEY_BLUETOOTH_BATTERY,
                &mut prop_type,
                Some(&mut bat_buf),
                Some(&mut required_size),
                0,
            );
            if bat_ok.is_err() || required_size == 0 || prop_type != DEVPROP_TYPE_BYTE {
                continue;
            }

            let Some(percent) = parse_battery_byte(bat_buf[0]) else {
                continue;
            };

            let mut cid_type = DEVPROPTYPE::default();
            let mut guid_buf = [0u8; size_of::<GUID>()];
            let mut cid_size = 0u32;

            let cid_ok = SetupDiGetDevicePropertyW(
                dev_info,
                &dev_data,
                &DEVPKEY_Device_ContainerId,
                &mut cid_type,
                Some(&mut guid_buf),
                Some(&mut cid_size),
                0,
            );
            if cid_ok.is_err() || (cid_size as usize) < size_of::<GUID>() {
                continue;
            }

            let guid = ptr::read_unaligned(guid_buf.as_ptr() as *const GUID);
            if guid == GUID::zeroed() {
                continue;
            }

            let key = format!(
                "{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
                guid.data1,
                guid.data2,
                guid.data3,
                guid.data4[0],
                guid.data4[1],
                guid.data4[2],
                guid.data4[3],
                guid.data4[4],
                guid.data4[5],
                guid.data4[6],
                guid.data4[7],
            );
            result.insert(key, percent);
        }

        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }

    result
}

#[cfg(not(windows))]
fn scan_bluetooth_batteries() -> HashMap<String, u8> {
    HashMap::new()
}

/// Starts the background Bluetooth battery and disconnect/reconnect watcher thread.
pub fn spawn_bluetooth_monitor(app: AppHandle) {
    thread::Builder::new()
        .name("audiofork-bluetooth-monitor".to_string())
        .spawn(move || {
            let mut prev_active: HashMap<String, (String, bool)> = HashMap::new();
            let mut initialized = false;

            loop {
                let scanned = scan_bluetooth_batteries();
                let mut cache_changed = false;

                if let Ok(mut cache) = battery_cache().write() {
                    if *cache != scanned {
                        *cache = scanned;
                        cache_changed = true;
                    }
                }

                if cache_changed {
                    let _ = app.emit("wireless-state-changed", ());
                }

                if let Ok(all_devices) = devices::list_devices() {
                    let mut current_active: HashMap<String, (String, bool)> = HashMap::new();

                    for dev in &all_devices {
                        if dev.device_type == "render"
                            && dev.connection_type.as_deref() == Some("Bluetooth")
                            && dev.state == "Active"
                        {
                            current_active
                                .insert(dev.id.clone(), (dev.name.clone(), dev.is_default));
                        }
                    }

                    if initialized {
                        for (id, (name, was_default)) in &prev_active {
                            if !current_active.contains_key(id) {
                                let restore_key = format!("bt:{}", id);
                                auto_router::handle_endpoint_power_off(
                                    &app,
                                    &restore_key,
                                    id,
                                    name,
                                    *was_default,
                                );
                            }
                        }

                        for (id, (name, _)) in &current_active {
                            if !prev_active.contains_key(id) {
                                let restore_key = format!("bt:{}", id);
                                auto_router::handle_endpoint_power_on(
                                    &app,
                                    &restore_key,
                                    Some(id.as_str()),
                                    name,
                                );
                            }
                        }
                    } else {
                        initialized = true;
                    }

                    prev_active = current_active;
                }

                thread::sleep(BLUETOOTH_POLL_INTERVAL);
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::parse_battery_byte;

    #[test]
    fn validates_bluetooth_battery_percentage_range() {
        assert_eq!(parse_battery_byte(0), Some(0));
        assert_eq!(parse_battery_byte(75), Some(75));
        assert_eq!(parse_battery_byte(100), Some(100));
        assert_eq!(parse_battery_byte(101), None);
        assert_eq!(parse_battery_byte(0xFF), None);
    }
}
