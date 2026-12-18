//! Processes [`AppCommand`]s from the tray UI.
//!
//! Handles start/stop broadcasting, kicking individual devices,
//! and graceful shutdown of all streams. The [`CommandHandler`] struct
//! holds trait-based dependencies for full unit testability.

use std::net::{IpAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gemacast_core::adapters::output_volume::PlatformOutputVolumeReader;
use gemacast_core::adapters::process_lister::DefaultProcessLister;
use gemacast_core::control::messages::ControlMessage;
use gemacast_core::control::types::{SyncedPhoneSettings, WsEvent};
use gemacast_core::control::{ControlEventBus, SessionAuthorizer};
use gemacast_core::discovery::PresenceBroadcaster;
use gemacast_core::domain::types::{AudioSource, DeviceId};
use gemacast_core::ports::output_volume::OutputVolumeReader;
use gemacast_core::ports::process_lister::ProcessLister;
use gemacast_core::updater::{UpdateChecker, UpdateDownloader};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::adapters::device::WsConnectionMap;
use crate::auto_mute::{
    AutoMuteManager, OutputRoutingStatus, PcOutputMode, find_preferred_virtual_output,
};
use crate::device_auth::DeviceAuthManager;
use crate::events::{AppCommand, NetworkInterfaceInfo, PanelSnapshot};
use crate::traits::{AudioController, DeviceNotifier, DeviceRegistry, TrayNotifier};
use crate::trusted_devices::TrustedDeviceStore;

/// Holds the shutdown handle for an active presence broadcaster.
#[derive(Default)]
pub(crate) struct BroadcasterState {
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

fn online_presence(streamer_id: &DeviceId, streamer_name: &str) -> ControlMessage {
    ControlMessage::Presence {
        device_id: streamer_id.clone(),
        streamer_name: streamer_name.to_string(),
        is_offline: false,
        transport: None,
    }
}

/// Handles [`AppCommand`]s from the tray UI.
///
/// Dependencies are injected as trait objects, making every command handler
/// independently unit-testable with mock implementations.
pub struct CommandHandler {
    pub is_broadcasting: Arc<AtomicBool>,
    pub allow_loopback_while_offline: Arc<AtomicBool>,
    pub approved_public_network: Arc<Mutex<Option<String>>>,
    pub streamer_id: DeviceId,
    pub streamer_name: String,
    pub pc_certificate_fingerprint: String,
    pub registry: Arc<dyn DeviceRegistry>,
    pub tray: Arc<dyn TrayNotifier>,
    pub audio: Arc<dyn AudioController>,
    pub notifier: Arc<dyn DeviceNotifier>,
    pub authorizer: SessionAuthorizer,
    pub trusted_devices: TrustedDeviceStore,
    pub device_auth: DeviceAuthManager,
    pub auto_mute: Arc<AutoMuteManager>,
    pub ws_connections: WsConnectionMap,
}

fn collect_panel_snapshot(
    streamer_name: String,
    streamer_id: String,
    pc_certificate_fingerprint: String,
    is_broadcasting: bool,
    auto_mute: &AutoMuteManager,
    trusted_devices: &TrustedDeviceStore,
) -> PanelSnapshot {
    let processes = DefaultProcessLister.list_processes();
    let reader = PlatformOutputVolumeReader::new();
    let routing_status = auto_mute.status();
    let pc_output_volume = if routing_status.muted_by_app {
        reader.read_ignoring_mute()
    } else {
        reader.read()
    };
    PanelSnapshot {
        streamer_name,
        streamer_id,
        pc_certificate_fingerprint,
        is_broadcasting,
        pc_output_volume,
        output_routing_status: routing_status,
        output_devices: auto_mute.list_output_devices(),
        processes,
        trusted_devices: trusted_devices.list(),
        network_interfaces: collect_local_ipv4_interfaces(),
        network_profile: gemacast_core::network::detect_network_profile(),
    }
}

impl CommandHandler {
    /// Collect current PC diagnostics on a blocking thread pool so Tokio workers never stall.
    pub async fn publish_snapshot_async(&self) {
        let streamer_name = self.streamer_name.clone();
        let streamer_id = self.streamer_id.0.clone();
        let pc_certificate_fingerprint = self.pc_certificate_fingerprint.clone();
        let is_broadcasting = self.is_broadcasting.load(Ordering::Relaxed);
        let auto_mute = self.auto_mute.clone();
        let trusted_devices = self.trusted_devices.clone();

        if let Ok(snapshot) = tokio::task::spawn_blocking(move || {
            collect_panel_snapshot(
                streamer_name,
                streamer_id,
                pc_certificate_fingerprint,
                is_broadcasting,
                &auto_mute,
                &trusted_devices,
            )
        })
        .await
        {
            self.tray.notify_panel_snapshot(snapshot);
        }
    }

    /// Handle a single [`AppCommand`].
    ///
    /// Extracted from the receive loop for unit testing. The `broadcaster` state
    /// is passed mutably so the handler can start/stop the presence broadcaster.
    pub(crate) async fn handle(&self, command: AppCommand, broadcaster: &mut BroadcasterState) {
        match command {
            AppCommand::StartBroadcasting => {
                self.handle_start_broadcasting(broadcaster).await;
                self.publish_snapshot_async().await;
            }
            AppCommand::ApprovePublicNetwork(network_key) => {
                if let Ok(mut guard) = self.approved_public_network.lock() {
                    *guard = Some(network_key);
                }
                self.handle_start_broadcasting(broadcaster).await;
                self.publish_snapshot_async().await;
            }
            AppCommand::PauseForPublicNetwork(profile) => {
                self.handle_pause_for_public_network(profile, broadcaster)
                    .await;
                self.publish_snapshot_async().await;
            }
            AppCommand::StopBroadcasting => {
                self.handle_stop_broadcasting(broadcaster).await;
                self.publish_snapshot_async().await;
            }
            AppCommand::KickDevice(device_id) => {
                self.handle_kick_device(device_id).await;
                self.publish_snapshot_async().await;
            }
            AppCommand::ChangeDeviceSource { device_id, source } => {
                self.handle_change_device_source(device_id, source).await;
            }
            AppCommand::ChangeDeviceBitrate { device_id, bitrate } => {
                self.handle_change_device_bitrate(device_id, bitrate).await;
            }
            AppCommand::SyncPhoneSettingsToDevice {
                device_id,
                settings,
            } => {
                self.handle_sync_phone_settings_to_device(device_id, settings)
                    .await;
            }
            AppCommand::ForgetTrustedDevice(device_id) => {
                self.handle_forget_trusted_device(device_id).await;
                self.publish_snapshot_async().await;
            }
            AppCommand::ForgetInactiveTrustedDevices => {
                self.handle_forget_inactive_trusted_devices();
                self.publish_snapshot_async().await;
            }
            AppCommand::RefreshDiagnostics => {
                self.publish_snapshot_async().await;
            }
            AppCommand::ConfigureOutputRouting {
                mode,
                target_device_id,
            } => {
                self.handle_configure_output_routing(mode, target_device_id)
                    .await;
                self.publish_snapshot_async().await;
            }
            AppCommand::InstallVbCable => {
                self.handle_install_vbcable();
            }
            AppCommand::StopAllStreams => {
                self.handle_stop_all_streams(broadcaster).await;
            }
            AppCommand::ExitApp => {
                self.handle_stop_all_streams(broadcaster).await;
            }
            AppCommand::CheckForUpdates => {
                self.handle_check_for_updates();
            }
        }
    }

    async fn handle_start_broadcasting(&self, broadcaster: &mut BroadcasterState) {
        tracing::info!("Executing StartBroadcasting command");
        self.allow_loopback_while_offline
            .store(false, Ordering::Relaxed);
        if broadcaster.shutdown_tx.is_some() {
            self.is_broadcasting.store(true, Ordering::Relaxed);
            return;
        }

        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();

        let Ok(presence_broadcaster) = PresenceBroadcaster::new(stop_rx).await else {
            return;
        };

        self.is_broadcasting.store(true, Ordering::Relaxed);
        broadcaster.shutdown_tx = Some(stop_tx);

        let registry = self.registry.clone();
        let streamer_id = self.streamer_id.clone();
        let streamer_name = self.streamer_name.clone();

        tokio::spawn(async move {
            let sid = streamer_id;
            let sname = streamer_name;
            let factory = move || online_presence(&sid, &sname);
            let registry_ref = registry;
            let target_ips = move || {
                registry_ref
                    .all_devices()
                    .into_iter()
                    .filter_map(|(_, d)| {
                        if let std::net::SocketAddr::V4(v4) = d.addr {
                            Some(SocketAddrV4::new(
                                *v4.ip(),
                                gemacast_core::network::Ports::DISCOVERY,
                            ))
                        } else {
                            None
                        }
                    })
                    .collect()
            };
            let _ = presence_broadcaster
                .run_broadcast_loop(factory, target_ips)
                .await;
        });
    }

    async fn handle_pause_for_public_network(
        &self,
        profile: gemacast_core::network::NetworkProfileInfo,
        broadcaster: &mut BroadcasterState,
    ) {
        tracing::warn!(
            "Pausing LAN broadcasting due to unapproved Public network: {:?}",
            profile.name
        );
        self.is_broadcasting.store(false, Ordering::Relaxed);
        self.allow_loopback_while_offline
            .store(true, Ordering::Relaxed);

        if let Some(tx) = broadcaster.shutdown_tx.take() {
            let _ = tx.send(());
        }

        // Disconnect non-loopback (Wi-Fi LAN) devices while keeping USB ADB (127.0.0.1) alive.
        let devices = self.registry.all_devices();
        let mut remaining = 0usize;
        for (device_id, device) in devices {
            if device.addr.ip().is_loopback() {
                remaining += 1;
                continue;
            }
            self.registry.unregister(&device_id);
            self.authorizer.revoke(&device_id, None);
            self.authorizer.cancel_pending_for_device(&device_id);
            self.device_auth.cancel_pending_for_device(&device_id);
            self.notifier
                .notify_disconnect(&device_id, Some(device.addr))
                .await;
            let _ = self.audio.unsubscribe(&device_id).await;
            self.tray.notify_device_lost(device_id, device.addr);
        }

        if let Some(status) = self.auto_mute.sync_active_streams(remaining) {
            self.tray.notify_output_routing_changed(status);
        }
        self.tray.notify_public_network_blocked(profile);
    }

    async fn handle_stop_broadcasting(&self, broadcaster: &mut BroadcasterState) {
        tracing::info!("Executing StopBroadcasting command");
        self.is_broadcasting.store(false, Ordering::Relaxed);
        self.allow_loopback_while_offline
            .store(false, Ordering::Relaxed);

        if let Some(tx) = broadcaster.shutdown_tx.take() {
            let _ = tx.send(());
        }

        let all = self.registry.drain_all();
        self.authorizer.revoke_all();
        self.device_auth.clear_pending();
        for (device_id, device) in all {
            self.notifier
                .notify_disconnect(&device_id, Some(device.addr))
                .await;
            let _ = self.audio.unsubscribe(&device_id).await;
            self.tray.notify_device_lost(device_id, device.addr);
        }
        if self.auto_mute.restore_on_shutdown() {
            self.tray
                .notify_output_routing_changed(OutputRoutingStatus::default());
        }
    }

    async fn handle_kick_device(&self, device_id: DeviceId) {
        tracing::info!("Executing KickDevice command for device: {:?}", device_id);
        let addr = self.registry.get_addr(&device_id);
        self.registry.unregister(&device_id);
        self.authorizer.revoke(&device_id, None);
        self.authorizer.cancel_pending_for_device(&device_id);
        self.device_auth.cancel_pending_for_device(&device_id);
        if let Err(error) = self.trusted_devices.forget(&device_id) {
            tracing::error!("Failed to remove trusted device {:?}: {}", device_id, error);
            self.tray.notify_fatal_error(format!(
                "Could not persist the removal of {}. It remains revoked until restart; retry the kick before restarting: {error}",
                device_id.0
            ));
        }
        let _ = self.audio.unsubscribe(&device_id).await;
        self.notifier.notify_disconnect(&device_id, addr).await;
        self.tray
            .notify_action_feedback(format!("Perangkat {} diputuskan.", device_id.0), false);
    }

    async fn handle_change_device_source(&self, device_id: DeviceId, source: AudioSource) {
        let label = match &source {
            AudioSource::Desktop => "Desktop Audio".to_string(),
            AudioSource::Process { name, pid } => format!("{name} (PID {pid})"),
        };
        match self
            .audio
            .change_source(device_id.clone(), source.clone())
            .await
        {
            Ok(()) => {
                let _ = ControlEventBus::send(
                    &self.ws_connections,
                    &device_id,
                    WsEvent::PhoneSettingsSynced(SyncedPhoneSettings {
                        source: Some(source),
                        ..Default::default()
                    }),
                )
                .await;
                self.tray.notify_action_feedback(
                    format!("Sumber audio untuk {} diubah ke {label}.", device_id.0),
                    false,
                );
            }
            Err(error) => self.tray.notify_action_feedback(
                format!("Gagal mengubah sumber audio {}: {error}", device_id.0),
                true,
            ),
        }
    }

    async fn handle_change_device_bitrate(&self, device_id: DeviceId, bitrate: Option<i32>) {
        let label = match bitrate {
            None => "PCM (Lossless)".to_string(),
            Some(bps) => format!("Opus {} kbps", bps / 1000),
        };
        match self.audio.change_bitrate(device_id.clone(), bitrate).await {
            Ok(()) => {
                let _ = ControlEventBus::send(
                    &self.ws_connections,
                    &device_id,
                    WsEvent::PhoneSettingsSynced(SyncedPhoneSettings {
                        bitrate: Some(bitrate),
                        ..Default::default()
                    }),
                )
                .await;
                self.tray.notify_action_feedback(
                    format!("Bitrate untuk {} diubah ke {label}.", device_id.0),
                    false,
                );
            }
            Err(error) => self.tray.notify_action_feedback(
                format!("Gagal mengubah bitrate {}: {error}", device_id.0),
                true,
            ),
        }
    }

    async fn handle_sync_phone_settings_to_device(
        &self,
        device_id: DeviceId,
        settings: SyncedPhoneSettings,
    ) {
        if let Err(error) = ControlEventBus::send(
            &self.ws_connections,
            &device_id,
            WsEvent::PhoneSettingsSynced(settings),
        )
        .await
        {
            tracing::debug!("WS settings sync to {} skipped: {error}", device_id.0);
        }
    }

    async fn handle_forget_trusted_device(&self, device_id: DeviceId) {
        if self.registry.get_addr(&device_id).is_some() {
            self.handle_kick_device(device_id).await;
            return;
        }
        self.authorizer.revoke(&device_id, None);
        self.authorizer.cancel_pending_for_device(&device_id);
        self.device_auth.cancel_pending_for_device(&device_id);
        match self.trusted_devices.forget(&device_id) {
            Ok(true) => self.tray.notify_action_feedback(
                format!("Perangkat {} dihapus dari daftar dipercaya.", device_id.0),
                false,
            ),
            Ok(false) => self.tray.notify_action_feedback(
                format!(
                    "Perangkat {} sudah tidak ada di daftar dipercaya.",
                    device_id.0
                ),
                false,
            ),
            Err(error) => self.tray.notify_action_feedback(
                format!("Gagal menghapus perangkat {}: {error}", device_id.0),
                true,
            ),
        }
    }

    fn handle_forget_inactive_trusted_devices(&self) {
        let active_ids: std::collections::HashSet<DeviceId> = self
            .registry
            .all_devices()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        match self.trusted_devices.forget_inactive(&active_ids) {
            Ok(removed) if removed.is_empty() => self.tray.notify_action_feedback(
                "Tidak ada perangkat tidak aktif untuk dibersihkan.".to_string(),
                false,
            ),
            Ok(removed) => {
                for id in &removed {
                    self.authorizer.revoke(id, None);
                    self.authorizer.cancel_pending_for_device(id);
                    self.device_auth.cancel_pending_for_device(id);
                }
                self.tray.notify_action_feedback(
                    format!(
                        "{} perangkat lama yang tidak aktif telah dihapus.",
                        removed.len()
                    ),
                    false,
                );
            }
            Err(error) => self.tray.notify_action_feedback(
                format!("Gagal membersihkan perangkat tidak aktif: {error}"),
                true,
            ),
        }
    }

    async fn handle_stop_all_streams(&self, broadcaster: &mut BroadcasterState) {
        tracing::info!("Executing StopAllStreams command");
        self.notifier.signal_adb_shutdown();

        if let Some(tx) = broadcaster.shutdown_tx.take() {
            let _ = tx.send(());
        }

        let all = self.registry.drain_all();
        self.authorizer.revoke_all();
        self.device_auth.clear_pending();
        for (device_id, device) in all {
            self.tray.notify_device_lost(device_id.clone(), device.addr);
            self.notifier
                .notify_disconnect(&device_id, Some(device.addr))
                .await;
        }
        let _ = self.audio.shutdown().await;
        if self.auto_mute.restore_on_shutdown() {
            self.tray
                .notify_output_routing_changed(OutputRoutingStatus::default());
        }
    }

    async fn handle_configure_output_routing(
        &self,
        mode: PcOutputMode,
        target_device_id: Option<String>,
    ) {
        let _ = self
            .auto_mute
            .sync_active_streams(self.registry.all_devices().len());
        match self.auto_mute.configure(mode, target_device_id) {
            Ok(status) => {
                self.tray.notify_output_routing_changed(status.clone());
                ControlEventBus::broadcast(
                    &self.ws_connections,
                    WsEvent::PcSettingsSynced(self.auto_mute.to_synced_pc_settings()),
                )
                .await;
                let msg = match mode {
                    PcOutputMode::Normal => {
                        "Mode output PC: Normal (speaker PC tetap menyala).".to_string()
                    }
                    PcOutputMode::MuteHardware if status.muted_by_app => {
                        "Mode output PC: Mute Hardware aktif (speaker PC sedang di-mute)."
                            .to_string()
                    }
                    PcOutputMode::MuteHardware => {
                        "Mode output PC: Mute Hardware (akan aktif saat HP terhubung).".to_string()
                    }
                    PcOutputMode::SwitchOutputDevice => {
                        if let Some(name) = status.switched_to_device_name {
                            format!("Output Windows dialihkan otomatis ke {name}.")
                        } else {
                            "Mode output PC: Pindah ke Output Virtual (akan aktif saat HP terhubung)."
                                .to_string()
                        }
                    }
                };
                self.tray.notify_action_feedback(msg, false);
            }
            Err(error) => {
                self.tray.notify_action_feedback(
                    format!("Gagal mengatur mode output PC: {error}"),
                    true,
                );
            }
        }
    }

    fn handle_install_vbcable(&self) {
        static INSTALLING: AtomicBool = AtomicBool::new(false);
        if INSTALLING.swap(true, Ordering::SeqCst) {
            return;
        }

        let tray = self.tray.clone();
        let auto_mute = self.auto_mute.clone();
        let registry = self.registry.clone();
        let ws_connections = self.ws_connections.clone();
        let streamer_name = self.streamer_name.clone();
        let streamer_id = self.streamer_id.0.clone();
        let pc_certificate_fingerprint = self.pc_certificate_fingerprint.clone();
        let is_broadcasting = self.is_broadcasting.clone();
        let trusted_devices = self.trusted_devices.clone();

        tokio::spawn(async move {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    INSTALLING.store(false, Ordering::SeqCst);
                }
            }
            let _guard = Guard;

            tray.notify_vbcable_installing(true);
            tray.notify_action_feedback(
                "Mengunduh & memasang VB-CABLE... Klik Yes pada dialog izin Administrator Windows."
                    .to_string(),
                false,
            );

            match crate::vbcable::install_vbcable().await {
                Ok(()) => {
                    let mut detected = None;
                    for _ in 0..16 {
                        let devices = auto_mute.list_output_devices();
                        if let Some(dev) = find_preferred_virtual_output(&devices) {
                            detected = Some(dev.clone());
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    }

                    if let Some(virtual_dev) = detected {
                        let _ = auto_mute.sync_active_streams(registry.all_devices().len());
                        match auto_mute.configure(
                            PcOutputMode::SwitchOutputDevice,
                            Some(virtual_dev.id.clone()),
                        ) {
                            Ok(status) => {
                                let target_id = virtual_dev.id.clone();
                                let _ = crate::config::update_config(|cfg| {
                                    cfg.pc_output_mode = PcOutputMode::SwitchOutputDevice;
                                    cfg.mute_pc_while_streaming = false;
                                    cfg.streaming_output_device_id = Some(target_id);
                                    cfg.pc_output_mode_user_configured = true;
                                });

                                tray.notify_pc_config_updated(
                                    PcOutputMode::SwitchOutputDevice,
                                    Some(virtual_dev.id),
                                );
                                tray.notify_output_routing_changed(status);
                                ControlEventBus::broadcast(
                                    &ws_connections,
                                    WsEvent::PcSettingsSynced(auto_mute.to_synced_pc_settings()),
                                )
                                .await;
                                tray.notify_action_feedback(
                                    format!(
                                        "VB-CABLE terpasang! Output virtual '{}' otomatis diaktifkan saat HP tersambung.",
                                        virtual_dev.name
                                    ),
                                    false,
                                );
                            }
                            Err(err) => {
                                tray.notify_action_feedback(
                                    format!(
                                        "VB-CABLE terpasang, tetapi gagal mengaktifkan otomatis: {err}"
                                    ),
                                    true,
                                );
                            }
                        }
                    } else {
                        tray.notify_action_feedback(
                            "Installer VB-CABLE selesai. Jika 'CABLE Input' belum muncul di daftar output, restart PC terlebih dahulu lalu klik Segarkan."
                                .to_string(),
                            false,
                        );
                    }
                }
                Err(error) => {
                    tray.notify_action_feedback(format!("Gagal memasang VB-CABLE: {error}"), true);
                }
            }

            // Publish fresh diagnostics snapshot on blocking pool so the new output device appears immediately.
            let broadcasting_now = is_broadcasting.load(Ordering::Relaxed);
            if let Ok(snapshot) = tokio::task::spawn_blocking(move || {
                collect_panel_snapshot(
                    streamer_name,
                    streamer_id,
                    pc_certificate_fingerprint,
                    broadcasting_now,
                    &auto_mute,
                    &trusted_devices,
                )
            })
            .await
            {
                tray.notify_panel_snapshot(snapshot);
            }
            tray.notify_vbcable_installing(false);
        });
    }

    fn handle_check_for_updates(&self) {
        tracing::info!("Executing manual CheckForUpdates command");
        let tray = self.tray.clone();
        tokio::spawn(async move {
            tray.notify_update_checking();

            let current_version = env!("CARGO_PKG_VERSION");
            let key = match crate::updater::platform_key() {
                Some(k) => k,
                None => {
                    tray.notify_update_failed(
                        "Auto-updates are not supported on this platform".to_string(),
                    );
                    return;
                }
            };

            let info = match UpdateChecker::latest_release()
                .find_available_update(current_version, key)
                .await
            {
                Ok(Some(info)) => info,
                Ok(None) => {
                    tracing::info!("Manual update check: already up to date.");
                    tray.notify_update_up_to_date();
                    return;
                }
                Err(error) => {
                    tracing::warn!("Manual update check failed: {}", error);
                    tray.notify_update_failed(error.to_string());
                    return;
                }
            };

            let filename = info
                .download_url
                .rsplit('/')
                .next()
                .unwrap_or("gemacast-update");

            let dir = std::env::temp_dir().join("gemacast-update");
            if let Err(e) = std::fs::create_dir_all(&dir) {
                tray.notify_update_failed(format!("Failed to create update directory: {e}"));
                return;
            }
            let file_path = dir.join(filename);

            if file_path.exists() {
                tray.notify_update_ready(info.version, file_path);
                return;
            }

            let artifact = info.artifact();
            match UpdateDownloader::default()
                .download(&artifact, &file_path, None)
                .await
            {
                Ok(()) => {
                    tray.notify_update_ready(info.version, file_path);
                }
                Err(error) => {
                    tracing::warn!("Manual update download failed: {}", error);
                    tray.notify_update_failed(error.to_string());
                }
            }
        });
    }
}

/// Collect non-loopback local IPv4 addresses sorted with LAN/Wi-Fi interfaces first.
pub fn collect_local_ipv4_interfaces() -> Vec<NetworkInterfaceInfo> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        let IpAddr::V4(v4) = iface.ip() else {
            continue;
        };
        if v4.is_link_local() {
            continue;
        }
        let address = v4.to_string();
        let lower = iface.name.to_lowercase();
        let (kind, priority) =
            if lower.contains("wi-fi") || lower.contains("wifi") || lower.contains("wlan") {
                ("Wi-Fi", 1)
            } else if lower.contains("rndis") || lower.contains("usb") || lower.contains("tether") {
                ("USB Tethering", 1)
            } else if address.starts_with("192.168.56.")
                || lower.contains("vethernet")
                || lower.contains("wsl")
                || lower.contains("vmware")
                || lower.contains("virtualbox")
                || lower.contains("tailscale")
                || lower.contains("zerotier")
                || lower.contains("wireguard")
            {
                ("Virtual / VPN", 3)
            } else if lower.contains("ethernet") || lower.contains("eth") {
                ("Ethernet", 2)
            } else {
                ("LAN", 2)
            };

        results.push(NetworkInterfaceInfo {
            name: iface.name,
            address,
            kind: kind.to_string(),
            priority,
        });
    }
    results.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.name.cmp(&b.name))
    });
    results
}

/// Spawn the command handler as a background task.
pub fn spawn_command_handler(
    set: &mut JoinSet<()>,
    mut command_rx: mpsc::Receiver<AppCommand>,
    handler: Arc<CommandHandler>,
    shutdown_tx: tokio::sync::oneshot::Sender<()>,
) {
    set.spawn(async move {
        let mut broadcaster = BroadcasterState::default();
        let mut shutdown_tx = Some(shutdown_tx);
        while let Some(command) = command_rx.recv().await {
            let should_exit = matches!(command, AppCommand::ExitApp);
            handler.handle(command, &mut broadcaster).await;
            if should_exit {
                if let Some(tx) = shutdown_tx.take() {
                    let _ = tx.send(());
                }
                break;
            }
        }
        if let Some(tx) = shutdown_tx.take() {
            let _ = tx.send(());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mocks::*;

    fn make_handler(
        registry: Arc<MockDeviceRegistry>,
        tray: Arc<MockTrayNotifier>,
        audio: Arc<MockAudioController>,
        notifier: Arc<MockDeviceNotifier>,
    ) -> CommandHandler {
        CommandHandler {
            is_broadcasting: Arc::new(AtomicBool::new(true)),
            allow_loopback_while_offline: Arc::new(AtomicBool::new(false)),
            approved_public_network: Arc::new(Mutex::new(None)),
            streamer_id: DeviceId("pc-1".into()),
            streamer_name: "Test PC".into(),
            pc_certificate_fingerprint: "abcdef0123456789".into(),
            registry,
            tray,
            audio,
            notifier,
            authorizer: SessionAuthorizer::default(),
            trusted_devices: TrustedDeviceStore::in_memory(),
            device_auth: DeviceAuthManager::default(),
            auto_mute: Arc::new(AutoMuteManager::with_controllers(
                Arc::new(NoopMuteController),
                Arc::new(NoopDeviceController),
                PcOutputMode::Normal,
                None,
            )),
            ws_connections: Default::default(),
        }
    }

    struct NoopMuteController;

    impl gemacast_core::adapters::output_volume::OutputMuteController for NoopMuteController {
        fn is_muted(&self) -> Option<bool> {
            Some(false)
        }

        fn set_muted(&self, _muted: bool) -> Result<(), String> {
            Ok(())
        }
    }

    struct NoopDeviceController;

    impl gemacast_core::adapters::output_volume::OutputDeviceController for NoopDeviceController {
        fn list_output_devices(
            &self,
        ) -> Vec<gemacast_core::adapters::output_volume::OutputDeviceInfo> {
            Vec::new()
        }

        fn default_output_device_id(&self) -> Option<String> {
            None
        }

        fn set_default_output_device(&self, _device_id: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn stop_broadcasting_should_set_flag_and_unsubscribe_all() {
        let registry = Arc::new(MockDeviceRegistry::with_device(
            "phone-1",
            "192.168.1.5:9000",
        ));
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry, tray, audio.clone(), notifier);

        let mut broadcaster = BroadcasterState::default();
        handler
            .handle(AppCommand::StopBroadcasting, &mut broadcaster)
            .await;

        assert!(!handler.is_broadcasting.load(Ordering::Relaxed));
        assert!(!handler.allow_loopback_while_offline.load(Ordering::Relaxed));
        let calls = audio.take_calls();
        assert_eq!(calls.len(), 1);
        assert!(
            matches!(&calls[0], AudioCall::Unsubscribe { device_id } if device_id.0 == "phone-1")
        );
    }

    #[tokio::test]
    async fn pause_for_public_network_drops_lan_devices_but_preserves_adb_loopback() {
        let registry = Arc::new(MockDeviceRegistry::with_device(
            "lan-phone",
            "192.168.1.20:9000",
        ));
        registry.register(
            gemacast_core::domain::types::DiscoveredDevice::from_presence(
                DeviceId("adb-phone".into()),
                "ADB Phone".into(),
                false,
                "127.0.0.1:23556".parse().unwrap(),
                Some(gemacast_core::domain::types::TransportType::Adb),
            ),
        );
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry.clone(), tray, audio.clone(), notifier);

        let mut broadcaster = BroadcasterState::default();
        let profile = gemacast_core::network::NetworkProfileInfo {
            name: Some("Cafe Free WiFi".into()),
            category: gemacast_core::network::NetworkProfileCategory::Public,
        };
        handler
            .handle(AppCommand::PauseForPublicNetwork(profile), &mut broadcaster)
            .await;

        assert!(!handler.is_broadcasting.load(Ordering::Relaxed));
        assert!(handler.allow_loopback_while_offline.load(Ordering::Relaxed));
        assert!(registry.get_addr(&DeviceId("lan-phone".into())).is_none());
        assert!(registry.get_addr(&DeviceId("adb-phone".into())).is_some());
        let calls = audio.take_calls();
        assert_eq!(calls.len(), 1);
        assert!(
            matches!(&calls[0], AudioCall::Unsubscribe { device_id } if device_id.0 == "lan-phone")
        );
    }

    #[test]
    fn start_broadcasting_should_advertise_the_persistent_pc_identity() {
        let handler = make_handler(
            Arc::new(MockDeviceRegistry::new()),
            Arc::new(MockTrayNotifier::new()),
            Arc::new(MockAudioController::new()),
            Arc::new(MockDeviceNotifier::new()),
        );
        match online_presence(&handler.streamer_id, &handler.streamer_name) {
            ControlMessage::Presence {
                device_id,
                streamer_name,
                is_offline,
                transport,
            } => {
                assert_eq!(device_id, handler.streamer_id);
                assert_eq!(streamer_name, handler.streamer_name);
                assert!(!is_offline);
                assert!(transport.is_none());
            }
            _ => panic!("online presence helper returned the wrong message type"),
        }
    }

    #[tokio::test]
    async fn kick_device_should_unregister_and_notify_disconnect() {
        let registry = Arc::new(MockDeviceRegistry::with_device(
            "phone-1",
            "192.168.1.5:9000",
        ));
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry.clone(), tray, audio.clone(), notifier.clone());
        let device_id = DeviceId("phone-1".into());
        handler
            .trusted_devices
            .trust(device_id.clone(), "Phone 1".into(), "key".into())
            .unwrap();
        let approval_request = handler
            .authorizer
            .create_pending(device_id.clone())
            .unwrap();
        handler
            .device_auth
            .hold_pending_pairing(
                approval_request.clone(),
                device_id.clone(),
                crate::device_auth::VerifiedDeviceIdentity {
                    public_key: "key".into(),
                    fingerprint: "fingerprint".into(),
                    pairing_code: "123456".into(),
                },
            )
            .unwrap();

        let mut broadcaster = BroadcasterState::default();
        handler
            .handle(AppCommand::KickDevice(device_id.clone()), &mut broadcaster)
            .await;

        assert!(!registry.contains("phone-1"));
        assert!(!handler.trusted_devices.is_trusted(&device_id, "key"));
        assert_eq!(
            handler
                .authorizer
                .pending_status(&approval_request, &device_id),
            None
        );
        assert!(
            handler
                .device_auth
                .pending_pairing(&approval_request, &device_id, "key")
                .is_none()
        );

        let audio_calls = audio.take_calls();
        assert_eq!(audio_calls.len(), 1);
        assert!(
            matches!(&audio_calls[0], AudioCall::Unsubscribe { device_id } if device_id.0 == "phone-1")
        );

        let notifier_calls = notifier.take_calls();
        assert_eq!(notifier_calls.len(), 1);
        assert!(
            matches!(&notifier_calls[0], NotifierCall::Disconnect { device_id, addr } if device_id.0 == "phone-1" && addr.is_some())
        );
    }

    #[tokio::test]
    async fn stop_all_streams_should_drain_and_notify_all() {
        let registry = Arc::new(MockDeviceRegistry::new());
        // Add two devices
        {
            let d1 = gemacast_core::domain::types::DiscoveredDevice::from_presence(
                DeviceId("phone-1".into()),
                "Phone 1".into(),
                false,
                "192.168.1.5:9000".parse().unwrap(),
                None,
            );
            let d2 = gemacast_core::domain::types::DiscoveredDevice::from_presence(
                DeviceId("phone-2".into()),
                "Phone 2".into(),
                false,
                "192.168.1.6:9000".parse().unwrap(),
                None,
            );
            registry.register(d1);
            registry.register(d2);
        }

        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(
            registry.clone(),
            tray.clone(),
            audio.clone(),
            notifier.clone(),
        );

        let mut broadcaster = BroadcasterState::default();
        handler
            .handle(AppCommand::StopAllStreams, &mut broadcaster)
            .await;

        // Audio engine was shut down
        let audio_calls = audio.take_calls();
        assert!(audio_calls.iter().any(|c| matches!(c, AudioCall::Shutdown)));

        // All devices were drained and notified
        let tray_calls = tray.take_calls();
        assert_eq!(tray_calls.len(), 2);
        assert!(
            tray_calls
                .iter()
                .all(|c| matches!(c, TrayCall::Lost { .. }))
        );

        let notifier_calls = notifier.take_calls();
        assert_eq!(notifier_calls.len(), 3);
        let disconnects = notifier_calls
            .iter()
            .filter(|c| matches!(c, NotifierCall::Disconnect { .. }))
            .count();
        assert_eq!(disconnects, 2);

        // ADB shutdown was signaled
        // (signaled before drain, so we check the NotifierCall list above includes AdbShutdown...
        //  actually signal_adb_shutdown is called separately)
    }

    #[tokio::test]
    async fn stop_all_streams_should_signal_adb_shutdown() {
        let registry = Arc::new(MockDeviceRegistry::new());
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry, tray, audio, notifier.clone());

        let mut broadcaster = BroadcasterState::default();
        handler
            .handle(AppCommand::StopAllStreams, &mut broadcaster)
            .await;

        let calls = notifier.take_calls();
        assert!(calls.iter().any(|c| matches!(c, NotifierCall::AdbShutdown)));
    }

    #[tokio::test]
    async fn change_device_source_and_bitrate_should_forward_to_audio_controller() {
        let registry = Arc::new(MockDeviceRegistry::new());
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry, tray, audio.clone(), notifier);
        let device_id = DeviceId("phone-1".into());
        let mut broadcaster = BroadcasterState::default();

        handler
            .handle(
                AppCommand::ChangeDeviceSource {
                    device_id: device_id.clone(),
                    source: AudioSource::Process {
                        pid: 4242,
                        name: "spotify.exe".into(),
                    },
                },
                &mut broadcaster,
            )
            .await;
        handler
            .handle(
                AppCommand::ChangeDeviceBitrate {
                    device_id: device_id.clone(),
                    bitrate: Some(192_000),
                },
                &mut broadcaster,
            )
            .await;

        let calls = audio.take_calls();
        assert_eq!(calls.len(), 2);
        assert!(matches!(
            &calls[0],
            AudioCall::ChangeSource {
                device_id: id,
                source: AudioSource::Process { pid: 4242, .. }
            } if *id == device_id
        ));
        assert!(matches!(
            &calls[1],
            AudioCall::ChangeBitrate {
                device_id: id,
                bitrate: Some(192_000)
            } if *id == device_id
        ));
    }

    #[tokio::test]
    async fn forget_trusted_device_should_remove_offline_device() {
        let registry = Arc::new(MockDeviceRegistry::new());
        let tray = Arc::new(MockTrayNotifier::new());
        let audio = Arc::new(MockAudioController::new());
        let notifier = Arc::new(MockDeviceNotifier::new());
        let handler = make_handler(registry, tray, audio, notifier);
        let device_id = DeviceId("phone-offline".into());
        handler
            .trusted_devices
            .trust(device_id.clone(), "Phone Offline".into(), "pub-key".into())
            .unwrap();

        let mut broadcaster = BroadcasterState::default();
        handler
            .handle(
                AppCommand::ForgetTrustedDevice(device_id.clone()),
                &mut broadcaster,
            )
            .await;

        assert!(!handler.trusted_devices.is_trusted(&device_id, "pub-key"));
        assert!(handler.trusted_devices.list().is_empty());
    }
}
