use crate::models::AudioDevice;

#[cfg(windows)]
pub fn list_devices() -> Result<Vec<AudioDevice>, String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eAll, eCapture, eMultimedia, eRender, IMMDevice, IMMDeviceCollection, IMMDeviceEnumerator,
        MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATEMASK_ALL, DEVICE_STATE_ACTIVE,
        DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("Failed to create MMDeviceEnumerator: {:?}", e))?;

        // Retrieve default render (playback) device ID
        let default_render_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()
            .and_then(|dev| {
                dev.GetId().ok().map(|pwstr| {
                    let s = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.as_ptr().cast()));
                    s
                })
            });

        // Retrieve default capture (recording/mic) device ID
        let default_capture_id = enumerator
            .GetDefaultAudioEndpoint(eCapture, eMultimedia)
            .ok()
            .and_then(|dev| {
                dev.GetId().ok().map(|pwstr| {
                    let s = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.as_ptr().cast()));
                    s
                })
            });

        // Enumerate ALL devices (render & capture across Active, Unplugged, Disabled, NotPresent)
        let collection: IMMDeviceCollection = enumerator
            .EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL))
            .map_err(|e| format!("Failed to enumerate audio endpoints: {:?}", e))?;

        let count = collection
            .GetCount()
            .map_err(|e| format!("Failed to get device count: {:?}", e))?;

        let mut devices = Vec::with_capacity(count as usize);

        for i in 0..count {
            let device: IMMDevice = match collection.Item(i) {
                Ok(dev) => dev,
                Err(_) => continue,
            };

            let id_str = match device.GetId() {
                Ok(pwstr) => {
                    let s = pwstr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pwstr.as_ptr().cast()));
                    s
                }
                Err(_) => continue,
            };

            // Retrieve Device State
            let state_val = device.GetState().unwrap_or(DEVICE_STATE_NOTPRESENT);
            let state_str = if state_val == DEVICE_STATE_ACTIVE {
                "Active"
            } else if state_val == DEVICE_STATE_DISABLED {
                "Disabled"
            } else if state_val == DEVICE_STATE_UNPLUGGED {
                "Unplugged"
            } else {
                "NotPresent"
            };

            // Detect if Render (Playback) or Capture (Recording)
            let device_type = if id_str.contains("{0.0.1.") {
                "capture"
            } else {
                "render"
            };

            // Friendly name & ContainerId from PropertyStore
            let mut friendly_name = String::new();
            let mut container_id: Option<String> = None;
            if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                let store: IPropertyStore = store;
                if let Ok(prop_val) = store.GetValue(&PKEY_Device_FriendlyName) {
                    if let Ok(name_pwstr) = prop_val.Anonymous.Anonymous.Anonymous.pwszVal.to_string() {
                        friendly_name = name_pwstr;
                    }
                }
                let cid_key = windows::Win32::Foundation::PROPERTYKEY {
                    fmtid: DEVPKEY_Device_ContainerId.fmtid,
                    pid: DEVPKEY_Device_ContainerId.pid,
                };
                if let Ok(cid_val) = store.GetValue(&cid_key) {
                    let puuid = cid_val.Anonymous.Anonymous.Anonymous.puuid;
                    if !puuid.is_null() {
                        let g = *puuid;
                        container_id = Some(format!(
                            "{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
                            g.data1, g.data2, g.data3,
                            g.data4[0], g.data4[1],
                            g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7],
                        ));
                    }
                }
            }

            if friendly_name.is_empty() {
                friendly_name = if device_type == "capture" {
                    "Unknown Recording Device".to_string()
                } else {
                    "Unknown Playback Device".to_string()
                };
            }

            let is_default = if device_type == "capture" {
                default_capture_id.as_deref() == Some(&id_str)
            } else {
                default_render_id.as_deref() == Some(&id_str)
            };

            // Query device master volume & mute status (for active devices)
            let (volume, is_muted) = if state_val == DEVICE_STATE_ACTIVE {
                if let Ok(endpoint_volume) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let vol = endpoint_volume.GetMasterVolumeLevelScalar().ok();
                    let muted = endpoint_volume.GetMute().ok().map(|m| m.as_bool());
                    (vol, muted)
                } else {
                    (None, None)
                }
            } else {
                (None, None)
            };

            let wireless_snap = crate::wireless::get_snapshot_for_endpoint(
                container_id.as_deref(),
                &friendly_name,
            );
            let (battery_level, is_charging, power_state, is_wireless_dongle) = match wireless_snap {
                Some(snap) => (
                    snap.battery_level,
                    snap.is_charging,
                    Some(snap.power_state.as_str().to_string()),
                    true,
                ),
                None => (None, None, None, false),
            };

            devices.push(AudioDevice {
                id: id_str,
                name: friendly_name,
                is_default,
                device_type: device_type.to_string(),
                state: state_str.to_string(),
                icon: None,
                volume,
                is_muted,
                battery_level,
                is_charging,
                power_state,
                is_wireless_dongle,
            });
        }

        CoUninitialize();

        Ok(devices)
    }
}

#[cfg(not(windows))]
pub fn list_devices() -> Result<Vec<AudioDevice>, String> {
    Err("Audio device detection is only supported on Windows".to_string())
}

#[cfg(windows)]
pub fn set_device_volume(device_id: &str, volume: f32) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("Failed to create MMDeviceEnumerator: {:?}", e))?;

        let hstring = HSTRING::from(device_id);
        let device: IMMDevice = enumerator
            .GetDevice(&hstring)
            .map_err(|e| format!("Failed to get device {}: {:?}", device_id, e))?;

        let endpoint_volume: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Failed to activate IAudioEndpointVolume: {:?}", e))?;

        let clamped = volume.clamp(0.0, 1.0);
        endpoint_volume
            .SetMasterVolumeLevelScalar(clamped, std::ptr::null())
            .map_err(|e| format!("Failed to set master volume: {:?}", e))?;

        CoUninitialize();
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn set_device_volume(_device_id: &str, _volume: f32) -> Result<(), String> {
    Err("Setting device volume is only supported on Windows".to_string())
}

#[cfg(windows)]
pub fn set_device_mute(device_id: &str, mute: bool) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("Failed to create MMDeviceEnumerator: {:?}", e))?;

        let hstring = HSTRING::from(device_id);
        let device: IMMDevice = enumerator
            .GetDevice(&hstring)
            .map_err(|e| format!("Failed to get device {}: {:?}", device_id, e))?;

        let endpoint_volume: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("Failed to activate IAudioEndpointVolume: {:?}", e))?;

        endpoint_volume
            .SetMute(mute, std::ptr::null())
            .map_err(|e| format!("Failed to set mute: {:?}", e))?;

        CoUninitialize();
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn set_device_mute(_device_id: &str, _mute: bool) -> Result<(), String> {
    Err("Setting device mute is only supported on Windows".to_string())
}
