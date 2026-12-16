use std::net::SocketAddr;

use tokio::sync::oneshot;

use crate::control::auth::SessionGeneration;
use crate::control::types::{
    DeviceAuthRequest, PhoneTelemetry, PresenceResponse, SourcesResponse, SyncedPhoneSettings,
};
use crate::domain::types::{AudioSource, DeviceId};

/// Commands sent from the control HTTP surface to the application dispatcher.
#[derive(Debug)]
pub enum ControlCommand {
    Connect {
        device_id: DeviceId,
        device_name: String,
        source: Option<AudioSource>,
        remote_addr: SocketAddr,
        bitrate: Option<i32>,
        response_tx: oneshot::Sender<Result<PresenceResponse, String>>,
        authorized: bool,
        pending_request_id: Option<String>,
        device_auth: Option<DeviceAuthRequest>,
    },
    Disconnect {
        device_id: DeviceId,
        remote_addr: SocketAddr,
        generation: Option<SessionGeneration>,
        response_tx: oneshot::Sender<Result<(), String>>,
    },
    GetSources {
        response_tx: oneshot::Sender<SourcesResponse>,
    },
    ChangeSource {
        device_id: DeviceId,
        source: AudioSource,
        response_tx: oneshot::Sender<Result<(), String>>,
    },
    ChangeBitrate {
        device_id: DeviceId,
        bitrate: Option<i32>,
        response_tx: oneshot::Sender<Result<(), String>>,
    },
    SessionHeartbeat {
        device_id: DeviceId,
        generation: SessionGeneration,
    },
    Probe {
        device_id: Option<DeviceId>,
        response_tx: oneshot::Sender<PresenceResponse>,
    },
    /// Phone sent its latest playback settings over WebSocket for PC UI sync.
    SyncPhoneSettings {
        device_id: DeviceId,
        generation: SessionGeneration,
        settings: SyncedPhoneSettings,
    },
    /// Phone requested updating the PC's output routing mode/device over WebSocket.
    UpdatePcSettings {
        device_id: DeviceId,
        generation: SessionGeneration,
        output_mode: String,
        target_device_id: Option<String>,
    },
    /// A phone's WebSocket connected and should receive the current PC settings snapshot.
    RequestSettingsSync {
        device_id: DeviceId,
        generation: SessionGeneration,
    },
    /// Phone reported live playback buffer latency, jitter, and RTT over WebSocket.
    ReportPhoneTelemetry {
        device_id: DeviceId,
        generation: SessionGeneration,
        telemetry: PhoneTelemetry,
    },
}
