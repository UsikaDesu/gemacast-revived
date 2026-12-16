use crate::events::{PanelSnapshot, TrayEvent, UiEventSender};
use crate::traits::{ConnectionApprovalRequest, TrayNotifier};
use async_trait::async_trait;
use gemacast_core::domain::types::{DeviceId, TransportType};
use std::net::SocketAddr;

/// Sends [`TrayEvent`]s to the desktop UI/tray loop via [`UiEventSender`].
pub struct EventLoopTrayNotifier {
    sender: UiEventSender,
}

impl EventLoopTrayNotifier {
    pub fn new(sender: UiEventSender) -> Self {
        Self { sender }
    }
}

#[async_trait]
impl TrayNotifier for EventLoopTrayNotifier {
    async fn request_connection_approval(&self, request: ConnectionApprovalRequest) -> bool {
        let ConnectionApprovalRequest {
            request_id,
            device_id: _,
            name,
            addr,
            key_fingerprint,
            pairing_code,
            replaces_existing_identity,
        } = request;
        let (response_tx, response_rx) = tokio::sync::oneshot::channel();
        if self
            .sender
            .send(TrayEvent::ConnectionApproval {
                request_id,
                name,
                addr,
                key_fingerprint,
                pairing_code,
                replaces_existing_identity,
                response_tx,
            })
            .is_err()
        {
            return false;
        }

        tokio::time::timeout(std::time::Duration::from_secs(60), response_rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(false)
    }

    fn notify_device_discovered(
        &self,
        device_id: DeviceId,
        name: String,
        addr: SocketAddr,
        transport: Option<TransportType>,
    ) {
        let _ = self.sender.send(TrayEvent::DiscoveredDevice {
            device_id,
            name,
            addr,
            transport,
        });
    }

    fn notify_device_lost(&self, device_id: DeviceId, addr: SocketAddr) {
        let _ = self.sender.send(TrayEvent::DeviceLost { device_id, addr });
    }

    fn notify_fatal_error(&self, message: String) {
        let _ = self.sender.send(TrayEvent::FatalError(message));
    }

    fn notify_firewall_warning(&self, message: String) {
        let _ = self.sender.send(TrayEvent::FirewallWarning(message));
    }

    fn notify_shutdown_complete(&self) {
        let _ = self.sender.send(TrayEvent::ShutdownComplete);
    }

    fn notify_update_ready(&self, version: String, installer_path: std::path::PathBuf) {
        let _ = self.sender.send(TrayEvent::UpdateReady {
            version,
            installer_path,
        });
    }

    fn notify_update_failed(&self, message: String) {
        let _ = self.sender.send(TrayEvent::UpdateFailed(message));
    }

    fn notify_update_checking(&self) {
        let _ = self.sender.send(TrayEvent::UpdateChecking);
    }

    fn notify_update_up_to_date(&self) {
        let _ = self.sender.send(TrayEvent::UpdateUpToDate);
    }

    fn notify_panel_snapshot(&self, snapshot: PanelSnapshot) {
        let _ = self.sender.send(TrayEvent::PanelSnapshot(snapshot));
    }

    fn notify_pc_volume_changed(&self, level: Option<f32>) {
        let _ = self.sender.send(TrayEvent::PcVolumeChanged(level));
    }

    fn notify_output_routing_changed(&self, status: crate::auto_mute::OutputRoutingStatus) {
        let _ = self.sender.send(TrayEvent::OutputRoutingChanged(status));
    }

    fn notify_phone_settings_updated(
        &self,
        device_id: DeviceId,
        settings: gemacast_core::control::types::SyncedPhoneSettings,
    ) {
        let _ = self.sender.send(TrayEvent::PhoneSettingsUpdated {
            device_id,
            settings,
        });
    }

    fn notify_phone_telemetry(
        &self,
        device_id: DeviceId,
        telemetry: gemacast_core::control::types::PhoneTelemetry,
    ) {
        let _ = self.sender.send(TrayEvent::PhoneTelemetryUpdated {
            device_id,
            telemetry,
        });
    }

    fn notify_pc_config_updated(
        &self,
        mode: crate::auto_mute::PcOutputMode,
        target_device_id: Option<String>,
    ) {
        let _ = self.sender.send(TrayEvent::PcConfigUpdated {
            mode,
            target_device_id,
        });
    }

    fn notify_action_feedback(&self, message: String, is_error: bool) {
        let _ = self
            .sender
            .send(TrayEvent::ActionFeedback { message, is_error });
    }

    fn notify_vbcable_installing(&self, installing: bool) {
        let _ = self.sender.send(TrayEvent::VbCableInstalling(installing));
    }

    fn notify_public_network_blocked(&self, profile: gemacast_core::network::NetworkProfileInfo) {
        let _ = self.sender.send(TrayEvent::PublicNetworkBlocked(profile));
    }
}
