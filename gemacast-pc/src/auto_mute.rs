//! Automatic PC audio output routing while streaming is active.
//!
//! Supports three modes while at least one Android phone is streaming:
//! - [`PcOutputMode::Normal`]: leave the PC's speaker/output untouched.
//! - [`PcOutputMode::MuteHardware`]: mute the active PC speaker endpoint (only if
//!   not already muted by the user) and restore it when streaming ends.
//! - [`PcOutputMode::SwitchOutputDevice`]: switch Windows' default playback
//!   endpoint to a chosen virtual/silent device (e.g., VB-CABLE) so physical
//!   speakers never play sound even if the user changes PC volume, and restore
//!   the original hardware output when streaming ends or the app closes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gemacast_core::adapters::output_volume::{
    OutputDeviceController, OutputDeviceInfo, OutputMuteController, PlatformOutputDeviceController,
    PlatformOutputMuteController,
};
use gemacast_core::control::types::SyncedPcSettings;
use serde::{Deserialize, Serialize};

/// How Gemacast handles PC hardware audio output while a phone is streaming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcOutputMode {
    /// Keep PC hardware output untouched.
    #[default]
    Normal,
    /// Mute the current default PC speaker endpoint while streaming.
    MuteHardware,
    /// Switch the Windows default output device to a dedicated virtual/silent output while streaming.
    SwitchOutputDevice,
}

impl PcOutputMode {
    pub fn as_wire(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::MuteHardware => "mute_hardware",
            Self::SwitchOutputDevice => "switch_output_device",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "normal" => Some(Self::Normal),
            "mute_hardware" => Some(Self::MuteHardware),
            "switch_output_device" => Some(Self::SwitchOutputDevice),
            _ => None,
        }
    }
}

/// Pick the best available virtual playback output device (e.g. VB-CABLE, AudioRelay,
/// Steam Streaming Speakers, Voicemeeter) if one is installed on the host.
pub fn find_preferred_virtual_output(devices: &[OutputDeviceInfo]) -> Option<&OutputDeviceInfo> {
    let mut best: Option<(u8, &OutputDeviceInfo)> = None;
    for dev in devices {
        let lower = dev.name.to_lowercase();
        if lower.contains("hands-free") || lower.contains("microphone") || lower.contains("mic ") {
            continue;
        }
        let priority = if lower.contains("cable input") || lower.contains("vb-audio") {
            Some(0)
        } else if lower.contains("audiorelay") {
            Some(1)
        } else if lower.contains("steam streaming") {
            Some(2)
        } else if lower.contains("voicemeeter") || lower.contains("virtual") {
            Some(3)
        } else {
            None
        };
        if let Some(prio) = priority
            && best.is_none_or(|(best_prio, _)| prio < best_prio)
        {
            best = Some((prio, dev));
        }
    }
    best.map(|(_, dev)| dev)
}

/// Live status snapshot of what Gemacast is currently doing to PC output.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OutputRoutingStatus {
    pub muted_by_app: bool,
    pub switched_to_device_name: Option<String>,
}

#[derive(Debug, Default)]
struct RoutingState {
    mode: PcOutputMode,
    target_device_id: Option<String>,
    active_streams: usize,
    muted_by_us: bool,
    previous_device_id: Option<String>,
    switched_to_device_id: Option<String>,
    switched_to_device_name: Option<String>,
}

/// Thread-safe manager controlling PC hardware mute and default output switching.
pub struct AutoMuteManager {
    mute_controller: Arc<dyn OutputMuteController>,
    device_controller: Arc<dyn OutputDeviceController>,
    state: Mutex<RoutingState>,
    muted_by_us_flag: Arc<AtomicBool>,
}

impl AutoMuteManager {
    /// Create a production manager backed by the host OS mute and output-device controllers.
    pub fn new(initial_mode: PcOutputMode, initial_target_device_id: Option<String>) -> Self {
        Self::with_controllers(
            Arc::new(PlatformOutputMuteController::new()),
            Arc::new(PlatformOutputDeviceController::new()),
            initial_mode,
            initial_target_device_id,
        )
    }

    /// Create a manager with injected controllers (for unit testing).
    pub fn with_controllers(
        mute_controller: Arc<dyn OutputMuteController>,
        device_controller: Arc<dyn OutputDeviceController>,
        initial_mode: PcOutputMode,
        initial_target_device_id: Option<String>,
    ) -> Self {
        Self {
            mute_controller,
            device_controller,
            state: Mutex::new(RoutingState {
                mode: initial_mode,
                target_device_id: initial_target_device_id,
                active_streams: 0,
                muted_by_us: false,
                previous_device_id: None,
                switched_to_device_id: None,
                switched_to_device_name: None,
            }),
            muted_by_us_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    /// List all active OS playback output devices.
    pub fn list_output_devices(&self) -> Vec<OutputDeviceInfo> {
        self.device_controller.list_output_devices()
    }

    /// Whether Gemacast is currently holding the PC speaker muted.
    pub fn is_muted_by_app(&self) -> bool {
        self.muted_by_us_flag.load(Ordering::Relaxed)
    }

    /// Current live routing status for the desktop UI.
    pub fn status(&self) -> OutputRoutingStatus {
        let Ok(state) = self.state.lock() else {
            return OutputRoutingStatus {
                muted_by_app: self.is_muted_by_app(),
                switched_to_device_name: None,
            };
        };
        OutputRoutingStatus {
            muted_by_app: state.muted_by_us,
            switched_to_device_name: state.switched_to_device_name.clone(),
        }
    }

    /// Build a [`SyncedPcSettings`] snapshot suitable for pushing over WebSocket to phones.
    pub fn to_synced_pc_settings(&self) -> SyncedPcSettings {
        let output_devices = self.list_output_devices();
        let Ok(state) = self.state.lock() else {
            return SyncedPcSettings {
                output_mode: PcOutputMode::Normal.as_wire().to_string(),
                output_devices,
                ..Default::default()
            };
        };
        SyncedPcSettings {
            output_mode: state.mode.as_wire().to_string(),
            target_device_id: state.target_device_id.clone(),
            muted_by_app: state.muted_by_us,
            switched_to_device_name: state.switched_to_device_name.clone(),
            output_devices,
        }
    }

    #[cfg(test)]
    pub fn noop_for_tests() -> Arc<Self> {
        struct NoopMute;
        impl OutputMuteController for NoopMute {
            fn is_muted(&self) -> Option<bool> {
                Some(false)
            }
            fn set_muted(&self, _muted: bool) -> Result<(), String> {
                Ok(())
            }
        }
        struct NoopDev;
        impl OutputDeviceController for NoopDev {
            fn list_output_devices(&self) -> Vec<OutputDeviceInfo> {
                Vec::new()
            }
            fn default_output_device_id(&self) -> Option<String> {
                None
            }
            fn set_default_output_device(&self, _device_id: &str) -> Result<(), String> {
                Ok(())
            }
        }
        Arc::new(Self::with_controllers(
            Arc::new(NoopMute),
            Arc::new(NoopDev),
            PcOutputMode::Normal,
            None,
        ))
    }

    /// Update the configured output mode and optional virtual output device ID.
    ///
    /// Immediately reconciles active streams so changes take effect live.
    pub fn configure(
        &self,
        mode: PcOutputMode,
        target_device_id: Option<String>,
    ) -> Result<OutputRoutingStatus, String> {
        let Ok(mut state) = self.state.lock() else {
            return Ok(self.status());
        };
        state.mode = mode;
        state.target_device_id = target_device_id.filter(|id| !id.trim().is_empty());
        self.reconcile_locked(&mut state)?;
        Ok(OutputRoutingStatus {
            muted_by_app: state.muted_by_us,
            switched_to_device_name: state.switched_to_device_name.clone(),
        })
    }

    /// Reconcile routing state against the current number of active connected phones.
    ///
    /// Returns `Some(status)` if visible routing status changed, or `None` if unchanged.
    pub fn sync_active_streams(&self, count: usize) -> Option<OutputRoutingStatus> {
        let Ok(mut state) = self.state.lock() else {
            return None;
        };
        let prev = OutputRoutingStatus {
            muted_by_app: state.muted_by_us,
            switched_to_device_name: state.switched_to_device_name.clone(),
        };
        state.active_streams = count;
        if let Err(err) = self.reconcile_locked(&mut state) {
            tracing::warn!("PC output routing reconcile failed: {err}");
            return None;
        }
        let next = OutputRoutingStatus {
            muted_by_app: state.muted_by_us,
            switched_to_device_name: state.switched_to_device_name.clone(),
        };
        if next != prev { Some(next) } else { None }
    }

    /// Restore both hardware mute and original default output device on stop/shutdown.
    ///
    /// Returns `true` if any PC output state was restored.
    pub fn restore_on_shutdown(&self) -> bool {
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        state.active_streams = 0;
        let mut changed = false;

        if state.muted_by_us {
            if let Err(err) = self.mute_controller.set_muted(false) {
                tracing::warn!("Failed to restore PC speaker mute on shutdown: {err}");
            } else {
                state.muted_by_us = false;
                self.muted_by_us_flag.store(false, Ordering::Relaxed);
                changed = true;
            }
        }

        if let Some(prev_id) = state.previous_device_id.take() {
            if let Err(err) = self.device_controller.set_default_output_device(&prev_id) {
                tracing::warn!("Failed to restore previous output device on shutdown: {err}");
                state.previous_device_id = Some(prev_id);
            } else {
                state.switched_to_device_id = None;
                state.switched_to_device_name = None;
                changed = true;
            }
        }

        changed
    }

    fn reconcile_locked(&self, state: &mut RoutingState) -> Result<(), String> {
        let streaming = state.active_streams > 0;
        let want_mute = streaming && state.mode == PcOutputMode::MuteHardware;
        let want_switch = streaming && state.mode == PcOutputMode::SwitchOutputDevice;

        // 1. Release mute if no longer desired.
        if !want_mute && state.muted_by_us {
            self.mute_controller.set_muted(false)?;
            state.muted_by_us = false;
            self.muted_by_us_flag.store(false, Ordering::Relaxed);
        }

        // 2. Release switched output device if no longer desired (or no target selected).
        let desired_target = if want_switch {
            state.target_device_id.clone()
        } else {
            None
        };

        if desired_target.is_none()
            && let Some(prev_id) = state.previous_device_id.take()
        {
            if let Err(err) = self.device_controller.set_default_output_device(&prev_id) {
                state.previous_device_id = Some(prev_id);
                return Err(err);
            }
            state.switched_to_device_id = None;
            state.switched_to_device_name = None;
        }

        // 3. Apply hardware mute if desired.
        if want_mute && !state.muted_by_us {
            if self.mute_controller.is_muted() == Some(true) {
                return Ok(());
            }
            self.mute_controller.set_muted(true)?;
            state.muted_by_us = true;
            self.muted_by_us_flag.store(true, Ordering::Relaxed);
        }

        // 4. Apply output device switch if desired.
        if let Some(target_id) = desired_target {
            if state.switched_to_device_id.as_deref() == Some(target_id.as_str()) {
                return Ok(());
            }

            let devices = self.device_controller.list_output_devices();
            let Some(target_info) = devices.iter().find(|d| d.id == target_id) else {
                return Err("Perangkat output virtual yang dipilih tidak ditemukan lagi.".into());
            };

            let current_default = self.device_controller.default_output_device_id();
            if state.previous_device_id.is_none() {
                if current_default.as_deref() == Some(target_id.as_str()) {
                    // User already manually set Windows to this target device; do not steal ownership.
                    return Ok(());
                }
                state.previous_device_id = current_default;
            }

            self.device_controller
                .set_default_output_device(&target_id)?;
            state.switched_to_device_id = Some(target_id);
            state.switched_to_device_name = Some(target_info.name.clone());
        }

        Ok(())
    }
}

impl Drop for AutoMuteManager {
    fn drop(&mut self) {
        let _ = self.restore_on_shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockMuteController {
        muted: Mutex<bool>,
        calls: Mutex<Vec<bool>>,
    }

    impl MockMuteController {
        fn new(initial_muted: bool) -> Self {
            Self {
                muted: Mutex::new(initial_muted),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn calls(&self) -> Vec<bool> {
            self.calls.lock().unwrap().clone()
        }

        fn current(&self) -> bool {
            *self.muted.lock().unwrap()
        }
    }

    impl OutputMuteController for MockMuteController {
        fn is_muted(&self) -> Option<bool> {
            Some(*self.muted.lock().unwrap())
        }

        fn set_muted(&self, muted: bool) -> Result<(), String> {
            *self.muted.lock().unwrap() = muted;
            self.calls.lock().unwrap().push(muted);
            Ok(())
        }
    }

    struct MockDeviceController {
        devices: Vec<OutputDeviceInfo>,
        default_id: Mutex<String>,
        switch_calls: Mutex<Vec<String>>,
    }

    impl MockDeviceController {
        fn new() -> Self {
            Self {
                devices: vec![
                    OutputDeviceInfo {
                        id: "hw-headphones".into(),
                        name: "Headphones (Realtek)".into(),
                        is_default: true,
                    },
                    OutputDeviceInfo {
                        id: "vb-cable".into(),
                        name: "CABLE Input (VB-Audio Virtual Cable)".into(),
                        is_default: false,
                    },
                    OutputDeviceInfo {
                        id: "hdmi-monitor".into(),
                        name: "L24i-30 (NVIDIA HDMI)".into(),
                        is_default: false,
                    },
                ],
                default_id: Mutex::new("hw-headphones".into()),
                switch_calls: Mutex::new(Vec::new()),
            }
        }

        fn current_default(&self) -> String {
            self.default_id.lock().unwrap().clone()
        }

        fn calls(&self) -> Vec<String> {
            self.switch_calls.lock().unwrap().clone()
        }
    }

    impl OutputDeviceController for MockDeviceController {
        fn list_output_devices(&self) -> Vec<OutputDeviceInfo> {
            let current = self.current_default();
            self.devices
                .iter()
                .cloned()
                .map(|mut d| {
                    d.is_default = d.id == current;
                    d
                })
                .collect()
        }

        fn default_output_device_id(&self) -> Option<String> {
            Some(self.current_default())
        }

        fn set_default_output_device(&self, device_id: &str) -> Result<(), String> {
            *self.default_id.lock().unwrap() = device_id.to_string();
            self.switch_calls
                .lock()
                .unwrap()
                .push(device_id.to_string());
            Ok(())
        }
    }

    #[test]
    fn mute_mode_mutes_on_stream_and_unmutes_on_stop() {
        let mute = Arc::new(MockMuteController::new(false));
        let dev = Arc::new(MockDeviceController::new());
        let mgr =
            AutoMuteManager::with_controllers(mute.clone(), dev, PcOutputMode::MuteHardware, None);

        assert_eq!(mgr.sync_active_streams(0), None);
        assert!(!mute.current());

        let status = mgr.sync_active_streams(1).unwrap();
        assert!(status.muted_by_app);
        assert!(mute.current());

        let status = mgr.sync_active_streams(0).unwrap();
        assert!(!status.muted_by_app);
        assert!(!mute.current());
        assert_eq!(mute.calls(), vec![true, false]);
    }

    #[test]
    fn switch_mode_moves_to_virtual_device_and_restores_original_on_disconnect() {
        let mute = Arc::new(MockMuteController::new(false));
        let dev = Arc::new(MockDeviceController::new());
        let mgr = AutoMuteManager::with_controllers(
            mute,
            dev.clone(),
            PcOutputMode::SwitchOutputDevice,
            Some("vb-cable".into()),
        );

        assert_eq!(dev.current_default(), "hw-headphones");
        assert_eq!(mgr.sync_active_streams(0), None);

        let status = mgr.sync_active_streams(1).unwrap();
        assert_eq!(
            status.switched_to_device_name.as_deref(),
            Some("CABLE Input (VB-Audio Virtual Cable)")
        );
        assert_eq!(dev.current_default(), "vb-cable");

        // Changing target mid-stream preserves the original hardware device to restore later.
        let status2 = mgr
            .configure(
                PcOutputMode::SwitchOutputDevice,
                Some("hdmi-monitor".into()),
            )
            .unwrap();
        assert_eq!(
            status2.switched_to_device_name.as_deref(),
            Some("L24i-30 (NVIDIA HDMI)")
        );
        assert_eq!(dev.current_default(), "hdmi-monitor");

        // All phones disconnect: restores back to original "hw-headphones".
        let restored = mgr.sync_active_streams(0).unwrap();
        assert_eq!(restored.switched_to_device_name, None);
        assert_eq!(dev.current_default(), "hw-headphones");
        assert_eq!(
            dev.calls(),
            vec!["vb-cable", "hdmi-monitor", "hw-headphones"]
        );
    }

    #[test]
    fn switching_between_mute_and_switch_modes_cleans_up_previous_mode() {
        let mute = Arc::new(MockMuteController::new(false));
        let dev = Arc::new(MockDeviceController::new());
        let mgr = AutoMuteManager::with_controllers(
            mute.clone(),
            dev.clone(),
            PcOutputMode::MuteHardware,
            Some("vb-cable".into()),
        );

        mgr.sync_active_streams(1);
        assert!(mute.current());
        assert_eq!(dev.current_default(), "hw-headphones");

        let status = mgr
            .configure(PcOutputMode::SwitchOutputDevice, Some("vb-cable".into()))
            .unwrap();
        assert!(!mute.current());
        assert!(!status.muted_by_app);
        assert_eq!(dev.current_default(), "vb-cable");

        let normal = mgr
            .configure(PcOutputMode::Normal, Some("vb-cable".into()))
            .unwrap();
        assert!(!normal.muted_by_app);
        assert_eq!(normal.switched_to_device_name, None);
        assert_eq!(dev.current_default(), "hw-headphones");
    }

    #[test]
    fn drop_automatically_restores_switched_output_device() {
        let mute = Arc::new(MockMuteController::new(false));
        let dev = Arc::new(MockDeviceController::new());
        {
            let mgr = AutoMuteManager::with_controllers(
                mute,
                dev.clone(),
                PcOutputMode::SwitchOutputDevice,
                Some("vb-cable".into()),
            );
            mgr.sync_active_streams(1);
            assert_eq!(dev.current_default(), "vb-cable");
        }
        assert_eq!(dev.current_default(), "hw-headphones");
    }

    #[test]
    fn find_preferred_virtual_output_prioritizes_vbcable_and_ignores_hardware() {
        let hardware_only = vec![
            OutputDeviceInfo {
                id: "hw-1".into(),
                name: "Headphones (Realtek(R) Audio)".into(),
                is_default: true,
            },
            OutputDeviceInfo {
                id: "hw-2".into(),
                name: "Speakers (Realtek(R) Audio)".into(),
                is_default: false,
            },
        ];
        assert!(find_preferred_virtual_output(&hardware_only).is_none());

        let with_virtuals = vec![
            hardware_only[0].clone(),
            OutputDeviceInfo {
                id: "steam".into(),
                name: "Steam Streaming Speakers".into(),
                is_default: false,
            },
            OutputDeviceInfo {
                id: "vb".into(),
                name: "CABLE Input (VB-Audio Virtual Cable)".into(),
                is_default: false,
            },
        ];
        let picked = find_preferred_virtual_output(&with_virtuals).unwrap();
        assert_eq!(picked.id, "vb");
    }
}
