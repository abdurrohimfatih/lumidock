//! Volume of the default output device. Needs COM initialized on the calling thread.

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, HRESULT, PCWSTR, Result};
use windows_core::{implement, interface};

use crate::Notify;

/// Posted values.
pub const VOLUME_CHANGED: usize = 0;
pub const DEVICE_CHANGED: usize = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Volume {
    /// 0.0 to 1.0.
    pub level: f32,
    pub muted: bool,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeListener(Notify);

impl IAudioEndpointVolumeCallback_Impl for VolumeListener_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.0.post(VOLUME_CHANGED);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceListener(Notify);

impl IMMNotificationClient_Impl for DeviceListener_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _id: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.0.post(DEVICE_CHANGED);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub current: bool,
}

/// The undocumented interface the Sound control panel uses to choose the default device.
/// Only `SetDefaultEndpoint` is called; the others hold its place in the table.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    unsafe fn get_mix_format(&self) -> HRESULT;
    unsafe fn get_device_format(&self) -> HRESULT;
    unsafe fn reset_device_format(&self) -> HRESULT;
    unsafe fn set_device_format(&self) -> HRESULT;
    unsafe fn get_processing_period(&self) -> HRESULT;
    unsafe fn set_processing_period(&self) -> HRESULT;
    unsafe fn get_share_mode(&self) -> HRESULT;
    unsafe fn set_share_mode(&self) -> HRESULT;
    unsafe fn get_property_value(&self) -> HRESULT;
    unsafe fn set_property_value(&self) -> HRESULT;
    unsafe fn set_default_endpoint(&self, device: PCWSTR, role: ERole) -> HRESULT;
}

const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

fn take_string(text: windows::core::PWSTR) -> String {
    // SAFETY: a NUL-terminated string allocated by COM, ours to free.
    unsafe {
        let value = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        value
    }
}

fn friendly_name(device: &IMMDevice) -> Result<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        let value = store.GetValue(&PKEY_Device_FriendlyName)?;
        Ok(take_string(PropVariantToStringAlloc(&value)?))
    }
}

pub struct Speaker {
    devices: IMMDeviceEnumerator,
    device_listener: IMMNotificationClient,
    volume_listener: IAudioEndpointVolumeCallback,
    /// `None` while there is no output device.
    endpoint: Option<IAudioEndpointVolume>,
}

impl Speaker {
    pub fn new(notify: Notify) -> Result<Self> {
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device_listener: IMMNotificationClient = DeviceListener(notify).into();
        unsafe { devices.RegisterEndpointNotificationCallback(&device_listener)? };
        let mut speaker = Self {
            devices,
            device_listener,
            volume_listener: VolumeListener(notify).into(),
            endpoint: None,
        };
        speaker.follow_default();
        Ok(speaker)
    }

    fn release(&mut self) {
        if let Some(endpoint) = self.endpoint.take()
            && let Err(e) = unsafe { endpoint.UnregisterControlChangeNotify(&self.volume_listener) }
        {
            log::warn!("could not stop watching the volume: {e}");
        }
    }

    /// Call after [`DEVICE_CHANGED`].
    pub fn follow_default(&mut self) {
        self.release();
        let found: Result<IAudioEndpointVolume> = unsafe {
            self.devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .and_then(|device| device.Activate(CLSCTX_ALL, None))
        };
        match found {
            Ok(endpoint) => {
                if let Err(e) =
                    unsafe { endpoint.RegisterControlChangeNotify(&self.volume_listener) }
                {
                    log::warn!("volume changes will not be noticed: {e}");
                }
                self.endpoint = Some(endpoint);
            }
            Err(e) => log::info!("no audio output: {e}"),
        }
    }

    pub fn volume(&self) -> Option<Volume> {
        let endpoint = self.endpoint.as_ref()?;
        unsafe {
            Some(Volume {
                level: endpoint.GetMasterVolumeLevelScalar().ok()?,
                muted: endpoint.GetMute().ok()?.as_bool(),
            })
        }
    }

    /// Raises (positive) or lowers the volume by a fraction of full scale.
    pub fn adjust(&self, by: f32) {
        let (Some(endpoint), Some(volume)) = (&self.endpoint, self.volume()) else {
            return;
        };
        let level = (volume.level + by).clamp(0.0, 1.0);
        let result = unsafe {
            endpoint
                .SetMasterVolumeLevelScalar(level, std::ptr::null())
                .and_then(|()| {
                    if by > 0.0 && volume.muted {
                        endpoint.SetMute(false, std::ptr::null())
                    } else {
                        Ok(())
                    }
                })
        };
        if let Err(e) = result {
            log::warn!("could not change the volume: {e}");
        }
    }

    /// 0.0 to 1.0. Raising it from silence also unmutes.
    pub fn set_level(&self, level: f32) {
        let Some(endpoint) = &self.endpoint else {
            return;
        };
        let level = level.clamp(0.0, 1.0);
        let result = unsafe {
            endpoint
                .SetMasterVolumeLevelScalar(level, std::ptr::null())
                .and_then(|()| {
                    if level > 0.0 && endpoint.GetMute()?.as_bool() {
                        endpoint.SetMute(false, std::ptr::null())
                    } else {
                        Ok(())
                    }
                })
        };
        if let Err(e) = result {
            log::warn!("could not set the volume: {e}");
        }
    }

    /// The devices sound can be sent to.
    pub fn outputs(&self) -> Result<Vec<Output>> {
        unsafe {
            let current = self
                .devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .and_then(|d| d.GetId())
                .map(take_string)
                .unwrap_or_default();
            let found = self
                .devices
                .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut outputs = Vec::new();
            for index in 0..found.GetCount()? {
                let device = found.Item(index)?;
                let id = take_string(device.GetId()?);
                outputs.push(Output {
                    current: id == current,
                    name: friendly_name(&device)?,
                    id,
                });
            }
            Ok(outputs)
        }
    }

    /// Makes a device the default for every kind of sound.
    pub fn choose_output(&self, id: &str) -> Result<()> {
        let id: Vec<u16> = id.encode_utf16().chain([0]).collect();
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
            for role in [eConsole, eMultimedia, eCommunications] {
                policy
                    .set_default_endpoint(PCWSTR(id.as_ptr()), role)
                    .ok()?;
            }
        }
        Ok(())
    }

    pub fn toggle_mute(&self) {
        let (Some(endpoint), Some(volume)) = (&self.endpoint, self.volume()) else {
            return;
        };
        if let Err(e) = unsafe { endpoint.SetMute(!volume.muted, std::ptr::null()) } {
            log::warn!("could not mute: {e}");
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.release();
        if let Err(e) = unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.device_listener)
        } {
            log::warn!("could not stop watching audio devices: {e}");
        }
    }
}
