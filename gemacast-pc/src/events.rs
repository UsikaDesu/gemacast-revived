//! Events and commands exchanged between the desktop UI/tray and the background engine.
//!
//! - [`TrayEvent`]: Sent *from* background tasks (and tray watchers) *to* the main UI loop.
//! - [`AppCommand`]: Sent *from* the desktop UI/tray *to* the background engine.

use std::net::SocketAddr;
#[cfg(windows)]
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use eframe::egui;
use gemacast_core::adapters::output_volume::OutputDeviceInfo;
use gemacast_core::control::types::{PhoneTelemetry, SyncedPhoneSettings};
use gemacast_core::domain::types::{AudioSource, DeviceId, ProcessInfo, TransportType};
use gemacast_core::network::NetworkProfileInfo;

use crate::auto_mute::{OutputRoutingStatus, PcOutputMode};
use crate::trusted_devices::TrustedDevice;

/// Local IPv4 interface information displayed in the PC control panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub address: String,
    pub kind: String,
    pub priority: u8,
}

/// Snapshot of PC diagnostics and state sent from the background engine to the UI.
#[derive(Debug, Clone, Default)]
pub struct PanelSnapshot {
    pub streamer_name: String,
    pub streamer_id: String,
    pub pc_certificate_fingerprint: String,
    pub is_broadcasting: bool,
    pub pc_output_volume: Option<f32>,
    pub output_routing_status: OutputRoutingStatus,
    pub output_devices: Vec<OutputDeviceInfo>,
    pub processes: Vec<ProcessInfo>,
    pub trusted_devices: Vec<TrustedDevice>,
    pub network_interfaces: Vec<NetworkInterfaceInfo>,
    pub network_profile: NetworkProfileInfo,
}

/// Thread-safe sender that pushes [`TrayEvent`]s to the `eframe` UI and triggers a repaint.
#[derive(Clone)]
pub struct UiEventSender {
    tx: mpsc::Sender<TrayEvent>,
    ctx: Arc<Mutex<Option<egui::Context>>>,
    #[cfg(windows)]
    hwnd: Arc<AtomicIsize>,
}

impl UiEventSender {
    pub fn new(tx: mpsc::Sender<TrayEvent>) -> Self {
        Self {
            tx,
            ctx: Arc::new(Mutex::new(None)),
            #[cfg(windows)]
            hwnd: Arc::new(AtomicIsize::new(0)),
        }
    }

    /// Attach the `egui::Context` once `eframe` creates the window so future events wake the UI.
    pub fn set_context(&self, ctx: egui::Context) {
        if let Ok(mut slot) = self.ctx.lock() {
            *slot = Some(ctx);
        }
    }

    /// Store the native Win32 `HWND` so tray events can wake or restore a hidden window.
    #[cfg(windows)]
    pub fn set_window_handle(&self, hwnd: isize) {
        self.hwnd.store(hwnd, Ordering::Relaxed);
    }

    /// Clear the stored Win32 `HWND` when the window is closing so background threads
    /// never post messages to a destroyed handle.
    #[cfg(windows)]
    pub fn clear_window_handle(&self) {
        self.hwnd.store(0, Ordering::Relaxed);
    }

    #[cfg(not(windows))]
    pub fn clear_window_handle(&self) {}

    /// Restore and focus the native Win32 window (works even when hidden in the system tray).
    #[cfg(windows)]
    pub fn show_native_window(&self) {
        let raw = self.hwnd.load(Ordering::Relaxed);
        if raw == 0 {
            return;
        }
        let hwnd = raw as windows_sys::Win32::Foundation::HWND;
        // SAFETY: `hwnd` is the application's root window handle stored on creation.
        // `ShowWindowAsync` is safe to call from any thread without deadlocking the UI loop.
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                IsIconic, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
            };
            let cmd = if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            ShowWindowAsync(hwnd, cmd);
            SetForegroundWindow(hwnd);
        }
    }

    #[cfg(not(windows))]
    pub fn show_native_window(&self) {}

    /// On Windows, hidden (`SW_HIDE`) windows do not receive OS-synthesized `WM_PAINT`
    /// from `RedrawWindow`, so posting `WM_PAINT` directly wakes `winit`'s redraw handler
    /// to process tray menu clicks, pairing dialogs, and shutdown events while in the tray.
    #[cfg(windows)]
    fn wake_if_hidden(&self) {
        let raw = self.hwnd.load(Ordering::Relaxed);
        if raw == 0 {
            return;
        }
        let hwnd = raw as windows_sys::Win32::Foundation::HWND;
        // SAFETY: `hwnd` is our root window handle; `PostMessageW` is thread-safe.
        unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                IsWindowVisible, PostMessageW, WM_PAINT,
            };
            if IsWindowVisible(hwnd) == 0 {
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        }
    }

    #[cfg(not(windows))]
    fn wake_if_hidden(&self) {}

    pub fn send(&self, event: TrayEvent) -> Result<(), ()> {
        let is_show_window = matches!(event, TrayEvent::ShowWindow);
        let needs_hidden_wake = matches!(
            event,
            TrayEvent::ShowWindow
                | TrayEvent::MenuClicked(_)
                | TrayEvent::ConnectionApproval { .. }
                | TrayEvent::ConnectionApprovalResult { .. }
                | TrayEvent::PublicNetworkBlocked(_)
                | TrayEvent::PublicNetworkApprovalResult { .. }
                | TrayEvent::DiscoveredDevice { .. }
                | TrayEvent::DeviceLost { .. }
                | TrayEvent::UpdateReady { .. }
                | TrayEvent::UpdateFailed(_)
                | TrayEvent::UpdateChecking
                | TrayEvent::UpdateUpToDate
                | TrayEvent::ClearUpdateStatus
                | TrayEvent::FatalError(_)
                | TrayEvent::FirewallWarning(_)
                | TrayEvent::ShutdownRequested
                | TrayEvent::ShutdownComplete
        );

        self.tx.send(event).map_err(|_| ())?;

        if is_show_window {
            self.show_native_window();
        }
        if needs_hidden_wake {
            self.wake_if_hidden();
        }
        if let Ok(slot) = self.ctx.lock()
            && let Some(ctx) = slot.as_ref()
        {
            ctx.request_repaint();
        }
        Ok(())
    }
}

/// Events sent to the UI/tray event loop from background tasks and tray listeners.
pub enum TrayEvent {
    /// A first-time LAN player is waiting for local approval.
    ConnectionApproval {
        request_id: String,
        name: String,
        addr: SocketAddr,
        key_fingerprint: String,
        pairing_code: String,
        replaces_existing_identity: bool,
        response_tx: tokio::sync::oneshot::Sender<bool>,
    },
    /// A native approval dialog completed without blocking the UI loop.
    ConnectionApprovalResult {
        response_tx: tokio::sync::oneshot::Sender<bool>,
        approved: bool,
    },
    /// Background engine paused LAN broadcasting because an unapproved Public network was detected.
    PublicNetworkBlocked(NetworkProfileInfo),
    /// User answered the explicit Public Wi-Fi safety confirmation dialog.
    PublicNetworkApprovalResult { network_key: String, approved: bool },
    /// A new version has been downloaded and is ready to install.
    UpdateReady {
        version: String,
        installer_path: std::path::PathBuf,
    },
    /// An update check or download failed.
    UpdateFailed(String),
    /// A manual update check is in progress.
    UpdateChecking,
    /// The app is already up to date (response to a manual check).
    UpdateUpToDate,
    /// Timer-driven: remove any temporary update status item from the tray.
    ClearUpdateStatus,
    /// A new device connected or an existing device changed its IP.
    DiscoveredDevice {
        device_id: DeviceId,
        name: String,
        addr: SocketAddr,
        transport: Option<TransportType>,
    },
    /// A device disconnected or was evicted by the watchdog.
    DeviceLost {
        device_id: DeviceId,
        #[allow(dead_code)]
        addr: SocketAddr,
    },
    /// Updated snapshot of PC identity, audio processes, trusted devices, and network info.
    PanelSnapshot(PanelSnapshot),
    /// Real-time PC master output volume update from the volume watcher.
    PcVolumeChanged(Option<f32>),
    /// Updated status of Gemacast's automatic PC output routing (mute / virtual device switch).
    OutputRoutingChanged(OutputRoutingStatus),
    /// A connected phone reported or changed its playback settings.
    PhoneSettingsUpdated {
        device_id: DeviceId,
        settings: SyncedPhoneSettings,
    },
    /// Live buffer latency, jitter, and RTT reported by a connected phone.
    PhoneTelemetryUpdated {
        device_id: DeviceId,
        telemetry: PhoneTelemetry,
    },
    /// PC output configuration was updated remotely (e.g. from a connected phone).
    PcConfigUpdated {
        mode: PcOutputMode,
        target_device_id: Option<String>,
    },
    /// Non-fatal feedback message displayed in the control panel banner.
    ActionFeedback { message: String, is_error: bool },
    /// Progress indicator for the 1-click VB-CABLE virtual output installer.
    VbCableInstalling(bool),
    /// Tray icon click or menu requested showing/focusing the control window.
    ShowWindow,
    /// A tray context menu item was clicked.
    MenuClicked(tray_icon::menu::MenuId),
    /// An unrecoverable error occurred in the background engine.
    FatalError(String),
    /// A Linux firewall looks like it is blocking discovery and streaming.
    FirewallWarning(String),
    /// The OS or user requested a process shutdown (e.g. Ctrl+C).
    ShutdownRequested,
    /// The background engine has finished tearing down resources.
    ShutdownComplete,
}

/// Commands sent from the desktop UI/tray to the background engine.
///
/// Processed by the [`CommandHandler`](crate::tasks::command_handler::CommandHandler).
#[derive(Debug, Clone)]
pub enum AppCommand {
    /// Disconnect a specific device and stop streaming to it.
    KickDevice(DeviceId),
    /// Switch the captured audio source for a connected device from the PC UI.
    ChangeDeviceSource {
        device_id: DeviceId,
        source: AudioSource,
    },
    /// Switch the encoding bitrate for a connected device from the PC UI (`None` = PCM).
    ChangeDeviceBitrate {
        device_id: DeviceId,
        bitrate: Option<i32>,
    },
    /// Push updated playback settings (buffer preset, gain, match volume, exclusive) to a phone.
    SyncPhoneSettingsToDevice {
        device_id: DeviceId,
        settings: SyncedPhoneSettings,
    },
    /// Remove a device from the persistent trusted list (and disconnect it if active).
    ForgetTrustedDevice(DeviceId),
    /// Remove all currently offline devices from the persistent trusted list.
    ForgetInactiveTrustedDevices,
    /// Request a fresh [`PanelSnapshot`] (processes, trusted devices, IPs, volume).
    RefreshDiagnostics,
    /// Configure PC output routing mode and optional target virtual output device.
    ConfigureOutputRouting {
        mode: PcOutputMode,
        target_device_id: Option<String>,
    },
    /// Download and install VB-CABLE virtual audio driver automatically (Windows).
    InstallVbCable,
    /// Gracefully shut down all streams and disconnect all devices.
    StopAllStreams,
    /// Begin broadcasting presence and accepting connections.
    StartBroadcasting,
    /// Explicitly approve LAN broadcasting on a specific Public network name and start streaming.
    ApprovePublicNetwork(String),
    /// Background safety guard paused LAN broadcasting due to an unapproved Public network
    /// while keeping USB ADB loopback connections operational.
    PauseForPublicNetwork(NetworkProfileInfo),
    /// Stop broadcasting and unsubscribe all devices from audio.
    StopBroadcasting,
    /// Trigger a complete shutdown of the background engine.
    ExitApp,
    /// Manually trigger an update check from the tray menu or UI.
    CheckForUpdates,
}
