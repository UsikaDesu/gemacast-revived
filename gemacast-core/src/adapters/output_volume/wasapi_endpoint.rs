use std::ffi::c_void;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::core::{ComInterface, GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR};

use super::normalize_level;
use crate::ports::output_volume::OutputDeviceInfo;

/// CLSID for `CPolicyConfigClient` (`{870af99c-171d-4f9e-af0d-e63df40c2bc9}`).
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// IID for `IPolicyConfig` (`{f8679f50-850a-41cf-9c72-430f290290c8}`).
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

/// Minimal vtable layout for Windows `IPolicyConfig` up through `SetDefaultEndpoint` (slot 13).
#[repr(C)]
struct IPolicyConfigVtbl {
    base: IUnknown_Vtbl,
    get_mix_format: *const c_void,
    get_device_format: *const c_void,
    reset_device_format: *const c_void,
    set_device_format: *const c_void,
    get_processing_period: *const c_void,
    set_processing_period: *const c_void,
    get_share_mode: *const c_void,
    set_share_mode: *const c_void,
    get_property_value: *const c_void,
    set_property_value: *const c_void,
    set_default_endpoint:
        unsafe extern "system" fn(this: *mut c_void, device_id: PCWSTR, role: i32) -> HRESULT,
}

struct PolicyConfigPtr(*mut c_void);

impl Drop for PolicyConfigPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *const *const IPolicyConfigVtbl);
                ((*vtbl).base.Release)(self.0);
            }
        }
    }
}

struct ComGuard(bool);

impl ComGuard {
    unsafe fn init_mta() -> Self {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        Self(initialized)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn with_default_endpoint_volume<T>(
    f: impl FnOnce(&IAudioEndpointVolume) -> Result<T, String>,
) -> Result<T, String> {
    unsafe {
        let _com = ComGuard::init_mta();

        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("IMMDeviceEnumerator failed: {e}"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("GetDefaultAudioEndpoint failed: {e}"))?;
        let endpoint: IAudioEndpointVolume = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioEndpointVolume activate failed: {e}"))?;
        f(&endpoint)
    }
}

unsafe fn read_device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let raw_id = device.GetId().ok()?;
        let id = raw_id.to_string().ok();
        CoTaskMemFree(Some(raw_id.0 as *const c_void));
        id
    }
}

unsafe fn read_device_friendly_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let name = if value.Anonymous.Anonymous.vt == VT_LPWSTR {
            value.Anonymous.Anonymous.Anonymous.pwszVal.to_string().ok()
        } else {
            None
        };
        let _ = PropVariantClear(&mut value);
        name
    }
}

pub fn read_master_volume_scalar() -> Option<f32> {
    with_default_endpoint_volume(|endpoint| unsafe {
        let muted = endpoint.GetMute().map(|m| m.as_bool()).unwrap_or(false);
        if muted {
            return Ok(Some(0.0));
        }

        let scalar = endpoint
            .GetMasterVolumeLevelScalar()
            .map_err(|e| e.to_string())?;
        Ok(normalize_level(scalar))
    })
    .ok()
    .flatten()
}

pub fn read_master_volume_scalar_ignoring_mute() -> Option<f32> {
    with_default_endpoint_volume(|endpoint| unsafe {
        let scalar = endpoint
            .GetMasterVolumeLevelScalar()
            .map_err(|e| e.to_string())?;
        Ok(normalize_level(scalar))
    })
    .ok()
    .flatten()
}

pub fn get_master_mute() -> Option<bool> {
    with_default_endpoint_volume(|endpoint| unsafe {
        endpoint
            .GetMute()
            .map(|m| m.as_bool())
            .map_err(|e| e.to_string())
    })
    .ok()
}

pub fn set_master_mute(muted: bool) -> Result<(), String> {
    with_default_endpoint_volume(|endpoint| unsafe {
        endpoint
            .SetMute(muted, std::ptr::null())
            .map_err(|e| format!("SetMute({muted}) failed: {e}"))
    })
}

pub fn get_default_render_device_id() -> Option<String> {
    unsafe {
        let _com = ComGuard::init_mta();
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        read_device_id(&device)
    }
}

pub fn list_render_output_devices() -> Vec<OutputDeviceInfo> {
    unsafe {
        let _com = ComGuard::init_mta();
        let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };

        let default_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|d| read_device_id(&d));

        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let Ok(count) = collection.GetCount() else {
            return Vec::new();
        };

        let mut devices = Vec::with_capacity(count as usize);
        for index in 0..count {
            let Ok(device) = collection.Item(index) else {
                continue;
            };
            let Some(id) = read_device_id(&device) else {
                continue;
            };
            let name =
                read_device_friendly_name(&device).unwrap_or_else(|| "Audio Output".to_string());
            let is_default = default_id.as_deref() == Some(id.as_str());
            devices.push(OutputDeviceInfo {
                id,
                name,
                is_default,
            });
        }

        devices.sort_by_key(|a| a.name.to_lowercase());
        devices
    }
}

pub fn set_default_render_device(device_id: &str) -> Result<(), String> {
    if device_id.is_empty() {
        return Err("ID perangkat output audio kosong.".to_string());
    }

    let wide_id: Vec<u16> = device_id.encode_utf16().chain(std::iter::once(0)).collect();
    let pcwstr = PCWSTR(wide_id.as_ptr());

    unsafe {
        let _com = ComGuard::init_mta();
        let unknown: IUnknown = CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(CPolicyConfigClient) failed: {e}"))?;

        let mut raw_policy: *mut c_void = std::ptr::null_mut();
        let qi_hr = unknown.query(&IID_IPOLICY_CONFIG, &mut raw_policy);
        if qi_hr.is_err() || raw_policy.is_null() {
            return Err(format!("QueryInterface(IPolicyConfig) failed: {qi_hr:?}"));
        }
        let policy = PolicyConfigPtr(raw_policy);
        let vtbl = *(policy.0 as *const *const IPolicyConfigVtbl);

        for role in [eConsole.0, eMultimedia.0, eCommunications.0] {
            let hr = ((*vtbl).set_default_endpoint)(policy.0, pcwstr, role);
            if hr.is_err() {
                return Err(format!("SetDefaultEndpoint(role={role}) failed: {hr:?}"));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    mod read_master_volume_scalar {
        use super::*;

        #[test]
        fn the_default_render_endpoint_reports_a_unit_range_level_or_nothing() {
            if let Some(level) = read_master_volume_scalar() {
                assert!(level.is_finite(), "got {level}");
                assert!((0.0..=1.0).contains(&level), "got {level}");
            }
        }

        #[test]
        fn re_initializing_com_on_every_call_leaves_later_reads_working() {
            let answers = read_master_volume_scalar().is_some();
            for _ in 0..4 {
                assert_eq!(read_master_volume_scalar().is_some(), answers);
            }
        }

        #[test]
        fn list_render_output_devices_runs_without_panicking() {
            let devices = list_render_output_devices();
            for device in &devices {
                assert!(!device.id.is_empty());
                assert!(!device.name.is_empty());
            }
        }
    }
}
