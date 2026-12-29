//! Native Win32 HID enumeration and overlapped interrupt transport.
//!
//! Opens vendor-defined HID collections with `FILE_SHARE_READ | FILE_SHARE_WRITE`
//! so AudioFork can coexist alongside Ungenuity, HyperX NGENUITY, or other tools.

#[cfg(not(windows))]
use crate::wireless::provider::HidMatchCriteria;

#[derive(Debug, Clone)]
pub struct DiscoveredHidDevice {
    pub device_path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub input_report_len: usize,
    pub output_report_len: usize,
    pub container_id: Option<String>,
}

#[derive(Debug)]
pub enum HidReadOutcome {
    Report(Vec<u8>),
    Timeout,
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use windows::core::{GUID, HSTRING, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
        SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE};
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

    use super::{DiscoveredHidDevice, HidReadOutcome};
    use crate::wireless::provider::{HidMatchCriteria, HidTransportKind};

    const WRITE_TIMEOUT_MS: u32 = 1500;

    fn format_guid(guid: &GUID) -> String {
        format!(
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
        )
    }

    unsafe fn read_container_id(dev_info: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO, dev_data: &SP_DEVINFO_DATA) -> Option<String> {
        let mut prop_type = DEVPROPTYPE::default();
        let mut guid_buf = [0u8; size_of::<GUID>()];
        let mut required_size = 0u32;

        let ok = unsafe {
            SetupDiGetDevicePropertyW(
                dev_info,
                dev_data,
                &DEVPKEY_Device_ContainerId,
                &mut prop_type,
                Some(&mut guid_buf),
                Some(&mut required_size),
                0,
            )
        };
        if ok.is_err() || (required_size as usize) < size_of::<GUID>() {
            return None;
        }

        let guid = unsafe { ptr::read_unaligned(guid_buf.as_ptr() as *const GUID) };
        if guid == GUID::zeroed() {
            return None;
        }
        Some(format_guid(&guid))
    }

    fn open_device_handle(path: &str, access: u32) -> Result<HANDLE, String> {
        let wide = HSTRING::from(path);
        unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .map_err(|e| format!("CreateFileW failed for {}: {:?}", path, e))
        }
    }

    /// Enumerates all currently present HID interfaces matching the given criteria.
    pub fn enumerate_matching(criteria: &HidMatchCriteria) -> Vec<DiscoveredHidDevice> {
        if criteria.transport != HidTransportKind::Interrupt {
            return Vec::new();
        }

        let mut results = Vec::new();
        unsafe {
            let hid_guid = HidD_GetHidGuid();
            let Ok(dev_info) = SetupDiGetClassDevsW(
                Some(&hid_guid),
                None,
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            ) else {
                return results;
            };

            let mut index = 0u32;
            loop {
                let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                    cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    ..Default::default()
                };

                if SetupDiEnumDeviceInterfaces(
                    dev_info,
                    None,
                    &hid_guid,
                    index,
                    &mut iface_data,
                )
                .is_err()
                {
                    break;
                }
                index += 1;

                let mut required_size = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    None,
                    0,
                    Some(&mut required_size),
                    None,
                );
                if required_size == 0 {
                    continue;
                }

                let mut detail_buf = vec![0u8; required_size as usize];
                let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

                let mut dev_data = SP_DEVINFO_DATA {
                    cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };

                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    Some(detail_ptr),
                    required_size,
                    None,
                    Some(&mut dev_data),
                )
                .is_err()
                {
                    continue;
                }

                let path_ptr = &(*detail_ptr).DevicePath as *const u16;
                let mut len = 0usize;
                while *path_ptr.add(len) != 0 {
                    len += 1;
                }
                let device_path = String::from_utf16_lossy(std::slice::from_raw_parts(path_ptr, len));

                // Fast path filter on VID substring before opening handle.
                let vid_tag = format!("vid_{:04x}", criteria.vendor_id);
                if !device_path.to_lowercase().contains(&vid_tag) {
                    continue;
                }

                let Ok(probe_handle) = open_device_handle(&device_path, 0) else {
                    continue;
                };
                if probe_handle == INVALID_HANDLE_VALUE {
                    continue;
                }

                let mut attrs = HIDD_ATTRIBUTES {
                    Size: size_of::<HIDD_ATTRIBUTES>() as u32,
                    ..Default::default()
                };
                let attrs_ok = HidD_GetAttributes(probe_handle, &mut attrs);
                if !attrs_ok
                    || attrs.VendorID != criteria.vendor_id
                    || !criteria.product_ids.contains(&attrs.ProductID)
                {
                    let _ = CloseHandle(probe_handle);
                    continue;
                }

                let mut preparsed = PHIDP_PREPARSED_DATA::default();
                let mut matched_caps: Option<HIDP_CAPS> = None;
                if HidD_GetPreparsedData(probe_handle, &mut preparsed) {
                    let mut caps = HIDP_CAPS::default();
                    if HidP_GetCaps(preparsed, &mut caps) == HIDP_STATUS_SUCCESS {
                        let in_len = caps.InputReportByteLength as usize;
                        let out_len = caps.OutputReportByteLength as usize;
                        let feat_len = caps.FeatureReportByteLength as usize;

                        let exact_in_ok = criteria
                            .exact_input_len
                            .map_or(true, |expected| in_len == expected);
                        let exact_out_ok = criteria
                            .exact_output_len
                            .map_or(true, |expected| out_len == expected);
                        let exact_feat_ok = criteria
                            .exact_feature_len
                            .map_or(true, |expected| feat_len == expected);

                        if caps.UsagePage == criteria.usage_page
                            && caps.Usage == criteria.usage
                            && in_len >= criteria.min_input_len
                            && out_len >= criteria.min_output_len
                            && exact_in_ok
                            && exact_out_ok
                            && exact_feat_ok
                        {
                            matched_caps = Some(caps);
                        }
                    }
                    let _ = HidD_FreePreparsedData(preparsed);
                }
                let _ = CloseHandle(probe_handle);

                if let Some(caps) = matched_caps {
                    let container_id = read_container_id(dev_info, &dev_data);
                    results.push(DiscoveredHidDevice {
                        device_path,
                        vendor_id: attrs.VendorID,
                        product_id: attrs.ProductID,
                        input_report_len: caps.InputReportByteLength as usize,
                        output_report_len: caps.OutputReportByteLength as usize,
                        container_id,
                    });
                }
            }

            let _ = SetupDiDestroyDeviceInfoList(dev_info);
        }
        results
    }

    pub struct HidHandle {
        handle: HANDLE,
        read_event: HANDLE,
        write_event: HANDLE,
        pub input_len: usize,
        pub output_len: usize,
    }

    // Win32 HANDLEs used with dedicated OVERLAPPED events per handle can safely be moved to a worker thread.
    unsafe impl Send for HidHandle {}

    impl HidHandle {
        pub fn open(device: &DiscoveredHidDevice) -> Result<Self, String> {
            let handle = open_device_handle(
                &device.device_path,
                GENERIC_READ.0 | GENERIC_WRITE.0,
            )?;

            let read_event = unsafe {
                CreateEventW(None, true, false, None)
                    .map_err(|e| format!("CreateEventW(read) failed: {:?}", e))?
            };
            let write_event = match unsafe { CreateEventW(None, true, false, None) } {
                Ok(ev) => ev,
                Err(e) => {
                    unsafe {
                        let _ = CloseHandle(read_event);
                        let _ = CloseHandle(handle);
                    }
                    return Err(format!("CreateEventW(write) failed: {:?}", e));
                }
            };

            Ok(Self {
                handle,
                read_event,
                write_event,
                input_len: device.input_report_len,
                output_len: device.output_report_len,
            })
        }

        pub fn write_report(&self, data: &[u8]) -> Result<(), String> {
            let mut buf = vec![0u8; self.output_len];
            let copy_len = data.len().min(buf.len());
            buf[..copy_len].copy_from_slice(&data[..copy_len]);

            unsafe {
                let _ = ResetEvent(self.write_event);
                let mut overlapped = OVERLAPPED {
                    hEvent: self.write_event,
                    ..Default::default()
                };
                let mut bytes_written = 0u32;
                let res = WriteFile(
                    self.handle,
                    Some(&buf),
                    Some(&mut bytes_written),
                    Some(&mut overlapped),
                );
                if res.is_ok() {
                    return Ok(());
                }

                let err = GetLastError();
                if err != ERROR_IO_PENDING {
                    return Err(format!("HID WriteFile failed: {:?}", err));
                }

                let wait = WaitForSingleObject(self.write_event, WRITE_TIMEOUT_MS);
                if wait == WAIT_OBJECT_0 {
                    GetOverlappedResult(self.handle, &overlapped, &mut bytes_written, false)
                        .map_err(|e| format!("HID write overlapped result failed: {:?}", e))?;
                    Ok(())
                } else {
                    let _ = CancelIoEx(self.handle, Some(&overlapped));
                    Err(format!("HID WriteFile timed out (wait={:?})", wait))
                }
            }
        }

        pub fn read_report_timeout(&self, timeout_ms: u32) -> Result<HidReadOutcome, String> {
            let mut buf = vec![0u8; self.input_len];

            unsafe {
                let _ = ResetEvent(self.read_event);
                let mut overlapped = OVERLAPPED {
                    hEvent: self.read_event,
                    ..Default::default()
                };
                let mut bytes_read = 0u32;
                let res = ReadFile(
                    self.handle,
                    Some(&mut buf),
                    Some(&mut bytes_read),
                    Some(&mut overlapped),
                );
                if res.is_ok() {
                    buf.truncate(bytes_read as usize);
                    return Ok(HidReadOutcome::Report(buf));
                }

                let err = GetLastError();
                if err != ERROR_IO_PENDING {
                    return Err(format!("HID ReadFile failed: {:?}", err));
                }

                let wait = WaitForSingleObject(self.read_event, timeout_ms);
                if wait == WAIT_OBJECT_0 {
                    GetOverlappedResult(self.handle, &overlapped, &mut bytes_read, false)
                        .map_err(|e| format!("HID read overlapped result failed: {:?}", e))?;
                    buf.truncate(bytes_read as usize);
                    Ok(HidReadOutcome::Report(buf))
                } else if wait == WAIT_TIMEOUT {
                    let _ = CancelIoEx(self.handle, Some(&overlapped));
                    let mut ignored = 0u32;
                    let _ = GetOverlappedResult(self.handle, &overlapped, &mut ignored, true);
                    Ok(HidReadOutcome::Timeout)
                } else {
                    let _ = CancelIoEx(self.handle, Some(&overlapped));
                    let mut ignored = 0u32;
                    let _ = GetOverlappedResult(self.handle, &overlapped, &mut ignored, true);
                    Err(format!("HID ReadFile wait failed: {:?}", wait))
                }
            }
        }
    }

    impl Drop for HidHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = CancelIoEx(self.handle, None);
                let _ = CloseHandle(self.read_event);
                let _ = CloseHandle(self.write_event);
                let _ = CloseHandle(self.handle);
            }
        }
    }

    // Keep unused warning suppressed for c_void if needed.
    #[allow(dead_code)]
    type _Unused = c_void;
}

#[cfg(windows)]
pub use platform::{enumerate_matching, HidHandle};

#[cfg(not(windows))]
pub fn enumerate_matching(_criteria: &HidMatchCriteria) -> Vec<DiscoveredHidDevice> {
    Vec::new()
}

#[cfg(not(windows))]
pub struct HidHandle {
    pub input_len: usize,
    pub output_len: usize,
}

#[cfg(not(windows))]
impl HidHandle {
    pub fn open(_device: &DiscoveredHidDevice) -> Result<Self, String> {
        Err("HID transport is only supported on Windows".to_string())
    }

    pub fn write_report(&self, _data: &[u8]) -> Result<(), String> {
        Err("HID transport is only supported on Windows".to_string())
    }

    pub fn read_report_timeout(&self, _timeout_ms: u32) -> Result<HidReadOutcome, String> {
        Err("HID transport is only supported on Windows".to_string())
    }
}
