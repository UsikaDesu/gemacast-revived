use crate::traits::FrontendNotifier;
use gemacast_core::control::types::{PhoneTelemetry, SyncedPcSettings, SyncedPhoneSettings};
use gemacast_core::domain::types::{DeviceId, DiscoveredDevice};
use std::sync::Mutex;
use tauri::Emitter;

pub struct TauriFrontendNotifier {
    app_handle: tauri::AppHandle,
    latest_telemetry: Mutex<Option<PhoneTelemetry>>,
}

impl TauriFrontendNotifier {
    pub fn new(app_handle: tauri::AppHandle) -> Self {
        Self {
            app_handle,
            latest_telemetry: Mutex::new(None),
        }
    }
}

impl FrontendNotifier for TauriFrontendNotifier {
    fn emit_streamer_discovered(&self, device: DiscoveredDevice) {
        let _ = self.app_handle.emit("streamer-discovered", device);
    }

    fn emit_streamer_timeout(&self, streamer_id: &DeviceId) {
        let _ = self
            .app_handle
            .emit("streamer-timeout", streamer_id.0.clone());
    }

    fn emit_force_disconnect(&self) {
        let _ = self.app_handle.emit("force-disconnect", ());
    }

    fn emit_link_lost(&self) {
        let _ = self.app_handle.emit("link-lost", ());
    }

    fn emit_link_recovered(&self, device_registered: Option<bool>) {
        #[derive(serde::Serialize, Clone)]
        #[serde(rename_all = "camelCase")]
        struct LinkRecovered {
            device_registered: Option<bool>,
        }
        let _ = self
            .app_handle
            .emit("link-recovered", LinkRecovered { device_registered });
    }

    fn emit_link_recovery_gave_up(&self) {
        let _ = self.app_handle.emit("link-recovery-gave-up", ());
    }

    fn emit_streamer_connected(&self, ip: String) {
        let _ = self.app_handle.emit("streamer-connected", ip);
    }

    fn emit_audio_telemetry(&self, latency: f32, is_active: bool, jitter_ms: f32) {
        if latency.is_finite()
            && jitter_ms.is_finite()
            && let Ok(mut slot) = self.latest_telemetry.lock()
        {
            let prev_rtt = slot.and_then(|t| t.rtt_ms);
            *slot = Some(PhoneTelemetry {
                buffer_ms: latency.max(0.0),
                jitter_ms: jitter_ms.max(0.0),
                rtt_ms: prev_rtt,
            });
        }
        #[derive(serde::Serialize, Clone)]
        #[serde(rename_all = "camelCase")]
        struct AudioTelemetry {
            latency: f32,
            is_active: bool,
            jitter: f32,
        }
        let _ = self.app_handle.emit(
            "audio-telemetry",
            AudioTelemetry {
                latency,
                is_active,
                jitter: jitter_ms,
            },
        );
    }

    fn emit_playback_error(&self, error: String) {
        let _ = self.app_handle.emit("playback-error", error);
    }

    fn emit_network_rtt(&self, rtt_ms: f32) {
        if rtt_ms.is_finite()
            && let Ok(mut slot) = self.latest_telemetry.lock()
        {
            let mut next = slot.unwrap_or_default();
            next.rtt_ms = Some(rtt_ms.max(0.0));
            *slot = Some(next);
        }
        let _ = self.app_handle.emit("network-rtt", rtt_ms);
    }

    fn emit_ws_disconnect(&self) {
        let _ = self.app_handle.emit("ws-disconnect", ());
    }

    fn emit_ws_error(&self, message: String) {
        let _ = self.app_handle.emit("ws-error", message);
    }

    fn emit_pc_volume_changed(&self, level: f32) {
        let _ = self.app_handle.emit("pc-volume-changed", level);
    }

    fn emit_phone_settings_synced(&self, settings: SyncedPhoneSettings) {
        let _ = self.app_handle.emit("phone-settings-synced", settings);
    }

    fn emit_pc_settings_synced(&self, settings: SyncedPcSettings) {
        let _ = self.app_handle.emit("pc-settings-synced", settings);
    }

    fn emit_service_command(&self, command: String) {
        let _ = self.app_handle.emit("service-command", command);
    }

    fn latest_phone_telemetry(&self) -> Option<PhoneTelemetry> {
        self.latest_telemetry.lock().ok().and_then(|slot| *slot)
    }

    fn clear_phone_telemetry(&self) {
        if let Ok(mut slot) = self.latest_telemetry.lock() {
            *slot = None;
        }
    }
}
