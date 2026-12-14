use serde::{Deserialize, Serialize};

/// An active host OS audio playback output device (e.g., Speakers, Headphones, VB-Cable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub trait OutputVolumeReader: Send + Sync + 'static {
    fn read(&self) -> Option<f32>;

    /// Read the scalar output volume ignoring endpoint mute state.
    ///
    /// Used when Gemacast itself muted the PC speaker to prevent double playback
    /// while still forwarding the user's volume level to connected phones.
    fn read_ignoring_mute(&self) -> Option<f32> {
        self.read()
    }
}

/// Controls the host OS default audio output endpoint mute state.
pub trait OutputMuteController: Send + Sync + 'static {
    fn is_muted(&self) -> Option<bool>;
    fn set_muted(&self, muted: bool) -> Result<(), String>;
}

/// Enumerates and switches the host OS default audio output device.
pub trait OutputDeviceController: Send + Sync + 'static {
    fn list_output_devices(&self) -> Vec<OutputDeviceInfo>;
    fn default_output_device_id(&self) -> Option<String>;
    fn set_default_output_device(&self, device_id: &str) -> Result<(), String>;
}

#[cfg(feature = "dynamic-dispatch")]
impl OutputVolumeReader for Box<dyn OutputVolumeReader> {
    fn read(&self) -> Option<f32> {
        (**self).read()
    }

    fn read_ignoring_mute(&self) -> Option<f32> {
        (**self).read_ignoring_mute()
    }
}
