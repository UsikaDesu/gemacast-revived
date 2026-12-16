use async_trait::async_trait;
use gemacast_core::domain::types::{DeviceId, TransportType};
use std::net::SocketAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionApprovalRequest {
    pub request_id: String,
    pub device_id: DeviceId,
    pub name: String,
    pub addr: SocketAddr,
    pub key_fingerprint: String,
    pub pairing_code: String,
    pub replaces_existing_identity: bool,
}

/// Sends UI events to the tray event loop.
///
/// **Production**: [`crate::adapters::EventLoopTrayNotifier`] wrapping `EventLoopProxy<TrayEvent>`.
/// **Tests**: [`crate::testing::mocks::MockTrayNotifier`] that records calls.
#[async_trait]
pub trait TrayNotifier: Send + Sync {
    /// Ask the PC user to approve a first-time LAN player.
    async fn request_connection_approval(&self, request: ConnectionApprovalRequest) -> bool;

    /// A new device connected (or reconnected at a new address).
    fn notify_device_discovered(
        &self,
        device_id: DeviceId,
        name: String,
        addr: SocketAddr,
        transport: Option<TransportType>,
    );

    /// A device disconnected or was evicted.
    fn notify_device_lost(&self, device_id: DeviceId, addr: SocketAddr);

    /// An unrecoverable background error occurred.
    fn notify_fatal_error(&self, message: String);

    /// A firewall looks like it is blocking discovery and streaming (Linux only).
    fn notify_firewall_warning(&self, message: String);

    /// The background engine has finished shutting down.
    fn notify_shutdown_complete(&self);

    /// An update is ready to be installed.
    fn notify_update_ready(&self, version: String, installer_path: std::path::PathBuf);

    /// An update check or download failed.
    fn notify_update_failed(&self, message: String);

    /// A manual update check has started.
    fn notify_update_checking(&self);

    /// The app is already up to date (manual check result).
    fn notify_update_up_to_date(&self);

    /// Send an updated diagnostics and state snapshot to the desktop control panel.
    fn notify_panel_snapshot(&self, _snapshot: crate::events::PanelSnapshot) {}

    /// Push a real-time PC output volume change to the desktop control panel.
    fn notify_pc_volume_changed(&self, _level: Option<f32>) {}

    /// Notify the desktop control panel of the current automatic PC output routing status.
    fn notify_output_routing_changed(&self, _status: crate::auto_mute::OutputRoutingStatus) {}

    /// Notify the desktop control panel that a phone's playback settings changed.
    fn notify_phone_settings_updated(
        &self,
        _device_id: DeviceId,
        _settings: gemacast_core::control::types::SyncedPhoneSettings,
    ) {
    }

    /// Push live playback buffer latency, jitter, and network RTT reported by a connected phone.
    fn notify_phone_telemetry(
        &self,
        _device_id: DeviceId,
        _telemetry: gemacast_core::control::types::PhoneTelemetry,
    ) {
    }

    /// Notify the desktop control panel that PC output mode/target was changed remotely.
    fn notify_pc_config_updated(
        &self,
        _mode: crate::auto_mute::PcOutputMode,
        _target_device_id: Option<String>,
    ) {
    }

    /// Display a non-fatal action feedback message in the desktop control panel.
    fn notify_action_feedback(&self, _message: String, _is_error: bool) {}

    /// Update the 1-click VB-CABLE installation progress state in the desktop UI.
    fn notify_vbcable_installing(&self, _installing: bool) {}

    /// Notify the desktop UI/tray that LAN broadcasting was paused due to an unapproved Public network.
    fn notify_public_network_blocked(&self, _profile: gemacast_core::network::NetworkProfileInfo) {}
}
