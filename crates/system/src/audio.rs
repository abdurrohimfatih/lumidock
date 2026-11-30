//! Volume of the default output device. Needs COM initialized on the calling thread.

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{PCWSTR, Result};
use windows_core::implement;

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
