//! Desktop GUI & system tray application loop.
//!
//! Runs `eframe`/`egui` on the main thread alongside [`TrayManager`]. Background
//! tasks and tray click listeners push [`TrayEvent`]s through [`UiEventSender`],
//! which triggers immediate `egui` repaints even while the window is hidden in
//! the system tray.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui;
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

use crate::dialog as rfd;
use crate::events::{AppCommand, TrayEvent, UiEventSender};
use crate::tray::TrayManager;
use crate::ui::{UiAction, UiState, UpdateUiState};

/// Display a native error dialog to the user.
fn display_error_dialog(message: String) {
    tracing::error!("FATAL ERROR: {}", message);
    rfd::MessageDialog::new()
        .set_title("Gemacast Error!")
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
}

/// Wait for any termination signal (Ctrl+C, stdin "quit", or OS-specific signals).
async fn wait_for_termination(ui_sender: UiEventSender) {
    let (shutdown_tx, mut shutdown_rx) = tokio::sync::mpsc::channel::<()>(1);

    // Ctrl+C
    let tx = shutdown_tx.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        let _ = tx.send(()).await;
    });

    #[cfg(windows)]
    {
        let tx = shutdown_tx.clone();
        tokio::spawn(async move {
            if let Ok(mut signal) = tokio::signal::windows::ctrl_close() {
                signal.recv().await;
                let _ = tx.send(()).await;
            }
        });

        let tx = shutdown_tx.clone();
        tokio::spawn(async move {
            if let Ok(mut signal) = tokio::signal::windows::ctrl_break() {
                signal.recv().await;
                let _ = tx.send(()).await;
            }
        });
    }

    #[cfg(unix)]
    {
        let tx = shutdown_tx.clone();
        tokio::spawn(async move {
            if let Ok(mut sigterm) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                sigterm.recv().await;
                let _ = tx.send(()).await;
            }
        });
    }

    // Stdin "quit" command
    let tx = shutdown_tx.clone();
    tokio::task::spawn_blocking(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        while let Ok(bytes) = stdin.read_line(&mut line) {
            if bytes == 0 {
                break;
            }
            if line.trim().eq_ignore_ascii_case("quit") {
                let _ = tx.blocking_send(());
                break;
            }
            line.clear();
        }
    });

    let _ = shutdown_rx.recv().await;
    let _ = ui_sender.send(TrayEvent::ShutdownRequested);
}

const TRAY_DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(450);

/// Detects a quick left double-click on the system tray icon, supporting both
/// native OS `DoubleClick` events and rapid `Click(Down)` pairs (for shells
/// like the Windows 11 tray overflow flyout that may emit consecutive clicks).
#[derive(Default)]
struct TrayDoubleClickDetector {
    last_left_down: Option<Instant>,
    last_triggered_at: Option<Instant>,
}

impl TrayDoubleClickDetector {
    fn on_event(&mut self, event: &TrayIconEvent, now: Instant) -> bool {
        match event {
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                self.last_left_down = None;
                if self
                    .last_triggered_at
                    .is_some_and(|t| now.saturating_duration_since(t) < TRAY_DOUBLE_CLICK_WINDOW)
                {
                    return false;
                }
                self.last_triggered_at = Some(now);
                true
            }
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Down,
                ..
            } => {
                if let Some(prev) = self.last_left_down
                    && now.saturating_duration_since(prev) <= TRAY_DOUBLE_CLICK_WINDOW
                {
                    self.last_left_down = None;
                    self.last_triggered_at = Some(now);
                    return true;
                }
                self.last_left_down = Some(now);
                false
            }
            _ => false,
        }
    }
}

/// Spawn blocking bridge threads that forward tray menu & icon clicks into [`UiEventSender`].
fn spawn_tray_event_bridges(ui_sender: UiEventSender) {
    let menu_sender = ui_sender.clone();
    std::thread::spawn(move || {
        let receiver = MenuEvent::receiver();
        while let Ok(event) = receiver.recv() {
            if menu_sender.send(TrayEvent::MenuClicked(event.id)).is_err() {
                break;
            }
        }
    });

    std::thread::spawn(move || {
        let receiver = TrayIconEvent::receiver();
        let mut detector = TrayDoubleClickDetector::default();
        while let Ok(event) = receiver.recv() {
            if detector.on_event(&event, Instant::now())
                && ui_sender.send(TrayEvent::ShowWindow).is_err()
            {
                break;
            }
        }
    });
}

/// Run the desktop GUI and system tray application (blocks the main thread).
pub fn run() {
    let user_config = crate::config::load_config();
    let (ui_tx, ui_rx) = mpsc::channel::<TrayEvent>();
    let ui_sender = UiEventSender::new(ui_tx);
    let (command_tx, command_rx) = tokio::sync::mpsc::channel::<AppCommand>(32);

    let initial_network_profile = gemacast_core::network::detect_network_profile();
    let initial_public_blocked = initial_network_profile.is_public();

    crate::background::spawn_background_engine(
        ui_sender.clone(),
        command_tx.clone(),
        command_rx,
        initial_public_blocked,
    );

    let term_sender = ui_sender.clone();
    std::thread::spawn(|| {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                tracing::error!(
                    "Fatal error: Failed to build Tokio runtime for termination listener: {}",
                    e
                );
                std::process::exit(1);
            }
        };

        rt.block_on(async {
            wait_for_termination(term_sender).await;
        });
    });

    if initial_public_blocked {
        let _ = command_tx.try_send(AppCommand::RefreshDiagnostics);
    } else {
        let _ = command_tx.try_send(AppCommand::StartBroadcasting);
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Gemacast PC")
        .with_inner_size([960.0, 660.0])
        .with_min_inner_size([780.0, 540.0])
        .with_visible(!user_config.start_minimized);

    if let Some(icon) = crate::tray::load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let run_result = eframe::run_native(
        "Gemacast PC",
        native_options,
        Box::new(move |cc| {
            ui_sender.set_context(cc.egui_ctx.clone());
            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(handle) = cc.window_handle()
                    && let RawWindowHandle::Win32(win32) = handle.as_raw()
                {
                    ui_sender.set_window_handle(win32.hwnd.get());
                }
            }
            crate::theme::configure_fonts(&cc.egui_ctx);
            crate::theme::apply_theme(&cc.egui_ctx, user_config.dark_mode);

            let tray_manager = match TrayManager::new() {
                Ok(t) => t,
                Err(e) => {
                    display_error_dialog(format!("Failed to initialize tray icon: {e}"));
                    std::process::exit(1);
                }
            };
            if initial_public_blocked {
                tray_manager.broadcast_toggle_item.set_text("Start Stream");
            }
            spawn_tray_event_bridges(ui_sender.clone());

            let mut ui_state = UiState::new(
                user_config.dark_mode,
                crate::autostart::is_autostart_enabled(),
                user_config.start_minimized,
                user_config.effective_output_mode(),
                user_config.streaming_output_device_id.clone(),
            );
            ui_state.snapshot.network_profile = initial_network_profile.clone();
            if initial_public_blocked {
                ui_state.is_broadcasting = false;
                ui_state.snapshot.is_broadcasting = false;
                let net_name = initial_network_profile
                    .name
                    .as_deref()
                    .unwrap_or("Wi-Fi Publik");
                ui_state.set_banner(
                    format!(
                        "Jaringan Publik terdeteksi ({net_name}). Siaran Wi-Fi LAN dijeda otomatis demi keamanan (USB ADB tetap aktif)."
                    ),
                    true,
                );
            }

            Ok(Box::new(GemacastDesktopApp {
                tray: tray_manager,
                ui_rx,
                ui_sender,
                command_tx,
                ui_state,
                pending_installer: None,
                approved_public_network: None,
                public_approval_pending: false,
                quitting: false,
                shutdown_started_at: None,
                last_diagnostics_refresh: Instant::now(),
            }))
        }),
    );

    if let Err(err) = run_result {
        display_error_dialog(format!("Failed to start Gemacast PC window: {err}"));
        std::process::exit(1);
    }
}

struct GemacastDesktopApp {
    tray: TrayManager,
    ui_rx: mpsc::Receiver<TrayEvent>,
    ui_sender: UiEventSender,
    command_tx: tokio::sync::mpsc::Sender<AppCommand>,
    ui_state: UiState,
    pending_installer: Option<PathBuf>,
    approved_public_network: Option<String>,
    public_approval_pending: bool,
    quitting: bool,
    shutdown_started_at: Option<Instant>,
    last_diagnostics_refresh: Instant,
}

impl GemacastDesktopApp {
    fn show_window(&self, ctx: &egui::Context) {
        self.ui_sender.show_native_window();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide_window(ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    fn begin_shutdown(&mut self) {
        if self.quitting {
            return;
        }
        tracing::info!("Shutdown requested. Tearing down gracefully...");
        self.quitting = true;
        self.shutdown_started_at = Some(Instant::now());
        let _ = self.command_tx.try_send(AppCommand::ExitApp);
    }

    fn current_public_network_key(&self) -> Option<String> {
        if self.ui_state.snapshot.network_profile.is_public() {
            Some(
                self.ui_state
                    .snapshot
                    .network_profile
                    .name
                    .clone()
                    .unwrap_or_else(|| "Jaringan Publik".to_string()),
            )
        } else {
            None
        }
    }

    fn request_public_network_approval(&mut self, network_key: String) {
        if self.public_approval_pending {
            return;
        }
        self.public_approval_pending = true;
        let sender = self.ui_sender.clone();
        std::thread::spawn(move || {
            let description = format!(
                "PC ini sedang terhubung ke jaringan Publik ({network_key}).\n\n\
                 Audio UDP lewat Wi-Fi tidak terenkripsi sehingga berisiko disadap di jaringan umum. \
                 Koneksi USB ADB tetap aktif dan aman tanpa perlu menyalakan siaran Wi-Fi.\n\n\
                 Apakah kamu yakin ingin tetap menyalakan siaran Wi-Fi LAN di jaringan ini?"
            );
            let approved = rfd::MessageDialog::new()
                .set_title("Peringatan Jaringan Publik")
                .set_description(description)
                .set_level(rfd::MessageLevel::Warning)
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes;
            let _ = sender.send(TrayEvent::PublicNetworkApprovalResult {
                network_key,
                approved,
            });
        });
    }

    fn toggle_broadcast(&mut self) {
        let currently_broadcasting = self.ui_state.is_broadcasting;
        if !currently_broadcasting
            && let Some(net_key) = self.current_public_network_key()
            && self.approved_public_network.as_deref() != Some(net_key.as_str())
        {
            self.request_public_network_approval(net_key);
            return;
        }

        let command = if currently_broadcasting {
            AppCommand::StopBroadcasting
        } else {
            AppCommand::StartBroadcasting
        };

        if let Err(e) = self.command_tx.try_send(command) {
            display_error_dialog(format!("Gagal mengubah status siaran: {e}"));
            return;
        }

        self.ui_state.is_broadcasting = !currently_broadcasting;
        if self.ui_state.is_broadcasting {
            self.tray.broadcast_toggle_item.set_text("Hentikan Siaran");
            self.ui_state
                .set_banner("Siaran Gemacast PC diaktifkan.", false);
        } else {
            self.tray.broadcast_toggle_item.set_text("Mulai Siaran");
            self.ui_state
                .set_banner("Siaran Gemacast PC dihentikan.", false);
        }
    }

    fn set_launch_on_startup(&mut self, enabled: bool) {
        self.ui_state.launch_on_startup = enabled;
        self.tray.launch_on_startup_item.set_checked(enabled);

        if let Err(e) = crate::autostart::set_autostart(enabled) {
            tracing::warn!("Failed to update autostart: {}", e);
            self.ui_state.set_banner(
                format!("Gagal mengubah pengaturan Jalankan saat Login: {e}"),
                true,
            );
            return;
        }

        if let Err(e) = crate::config::update_config(|cfg| {
            cfg.launch_on_startup = enabled;
        }) {
            tracing::warn!("Failed to save config: {}", e);
            self.ui_state
                .set_banner(format!("Gagal menyimpan config.json: {e}"), true);
            return;
        }

        self.ui_state.set_banner(
            if enabled {
                "Jalankan otomatis saat login Windows diaktifkan."
            } else {
                "Jalankan otomatis saat login Windows dinonaktifkan."
            },
            false,
        );
    }

    fn set_start_minimized(&mut self, enabled: bool) {
        self.ui_state.start_minimized = enabled;
        if let Err(e) = crate::config::update_config(|cfg| {
            cfg.start_minimized = enabled;
        }) {
            tracing::warn!("Failed to save config: {}", e);
            self.ui_state
                .set_banner(format!("Gagal menyimpan config.json: {e}"), true);
        } else {
            self.ui_state.set_banner(
                if enabled {
                    "Gemacast akan dimulai tersembunyi di system tray."
                } else {
                    "Gemacast akan membuka jendela kontrol saat dijalankan."
                },
                false,
            );
        }
    }

    fn configure_output_routing(
        &mut self,
        mode: crate::auto_mute::PcOutputMode,
        target_device_id: Option<String>,
    ) {
        self.ui_state.pc_output_mode = mode;
        self.ui_state.streaming_output_device_id = target_device_id.clone();

        let target_for_cfg = target_device_id.clone();
        if let Err(e) = crate::config::update_config(|cfg| {
            cfg.pc_output_mode = mode;
            cfg.mute_pc_while_streaming = mode == crate::auto_mute::PcOutputMode::MuteHardware;
            cfg.streaming_output_device_id = target_for_cfg;
            cfg.pc_output_mode_user_configured = true;
        }) {
            tracing::warn!("Failed to save config: {}", e);
            self.ui_state
                .set_banner(format!("Gagal menyimpan config.json: {e}"), true);
            return;
        }
        let _ = self
            .command_tx
            .try_send(AppCommand::ConfigureOutputRouting {
                mode,
                target_device_id,
            });
    }

    fn confirm_and_install_update(&mut self) {
        let Some(installer_path) = self.pending_installer.as_ref() else {
            return;
        };

        let confirmed = rfd::MessageDialog::new()
            .set_title("Pembaruan Gemacast")
            .set_description(
                "Versi terbaru Gemacast sudah selesai diunduh.\n\n\
                 Klik OK untuk memasang pembaruan sekarang.",
            )
            .set_level(rfd::MessageLevel::Info)
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();

        if confirmed == rfd::MessageDialogResult::Ok {
            match crate::updater::install_update(installer_path) {
                Ok(must_exit_now) => {
                    // Gracefully stop background streams & restore PC audio output/mute
                    // BEFORE calling `std::process::exit(0)` (which skips `Drop`).
                    self.ui_sender.clear_window_handle();
                    let _ = self.command_tx.try_send(AppCommand::ExitApp);
                    let wait_budget = if must_exit_now {
                        Duration::from_millis(800)
                    } else {
                        Duration::from_secs(2)
                    };
                    let deadline = Instant::now() + wait_budget;
                    while Instant::now() < deadline {
                        match self.ui_rx.recv_timeout(Duration::from_millis(50)) {
                            Ok(TrayEvent::ShutdownComplete) => break,
                            Ok(_) => continue,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    std::process::exit(0);
                }
                Err(e) => {
                    rfd::MessageDialog::new()
                        .set_title("Pembaruan Gagal")
                        .set_description(format!("Gagal menjalankan installer: {e}"))
                        .set_level(rfd::MessageLevel::Error)
                        .show();
                }
            }
        } else {
            crate::updater::cleanup_update(installer_path);
            self.pending_installer = None;
            self.tray.remove_update_item();
            self.ui_state.update_state = UpdateUiState::Idle;
        }
    }

    fn handle_tray_event(&mut self, event: TrayEvent, ctx: &egui::Context) {
        match event {
            TrayEvent::ConnectionApproval {
                request_id,
                name,
                addr,
                key_fingerprint,
                pairing_code,
                replaces_existing_identity,
                response_tx,
            } => {
                let title = if replaces_existing_identity {
                    "Identitas Perangkat Gemacast Berubah"
                } else {
                    "Permintaan Koneksi Gemacast"
                };
                let identity_warning = if replaces_existing_identity {
                    "\n\nKunci keamanan yang tersimpan untuk perangkat ini berubah (biasanya setelah install ulang atau reset HP). Menyetujui akan mengganti kunci lama."
                } else {
                    ""
                };
                let description = format!(
                    "Izinkan {name} ({}) menerima dan mengontrol audio PC ini?{identity_warning}\n\nPastikan kode 6 digit di layar HP sama persis:\n\n{pairing_code}\n\nKunci perangkat: {}\nPermintaan: {request_id}",
                    addr.ip(),
                    &key_fingerprint[..key_fingerprint.len().min(16)]
                );
                let sender = self.ui_sender.clone();
                std::thread::spawn(move || {
                    let approved = rfd::MessageDialog::new()
                        .set_title(title)
                        .set_description(description)
                        .set_level(rfd::MessageLevel::Info)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        == rfd::MessageDialogResult::Yes;
                    let _ = sender.send(TrayEvent::ConnectionApprovalResult {
                        response_tx,
                        approved,
                    });
                });
            }
            TrayEvent::ConnectionApprovalResult {
                response_tx,
                approved,
            } => {
                let _ = response_tx.send(approved);
                let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
            }
            TrayEvent::PublicNetworkBlocked(profile) => {
                let net_name = profile
                    .name
                    .clone()
                    .unwrap_or_else(|| "Jaringan Publik".to_string());
                self.approved_public_network = None;
                self.ui_state.public_network_approved = false;
                self.ui_state.is_broadcasting = false;
                self.ui_state.snapshot.is_broadcasting = false;
                self.ui_state.snapshot.network_profile = profile;
                self.tray.broadcast_toggle_item.set_text("Mulai Siaran");
                self.ui_state.set_banner(
                    format!(
                        "Jaringan Publik terdeteksi ({net_name}). Siaran Wi-Fi LAN dijeda otomatis demi keamanan (USB ADB tetap aktif)."
                    ),
                    true,
                );
            }
            TrayEvent::PublicNetworkApprovalResult {
                network_key,
                approved,
            } => {
                self.public_approval_pending = false;
                if approved {
                    self.approved_public_network = Some(network_key.clone());
                    self.ui_state.public_network_approved = true;
                    if let Err(e) = self
                        .command_tx
                        .try_send(AppCommand::ApprovePublicNetwork(network_key.clone()))
                    {
                        display_error_dialog(format!("Gagal memulai siaran: {e}"));
                        return;
                    }
                    self.ui_state.is_broadcasting = true;
                    self.tray.broadcast_toggle_item.set_text("Hentikan Siaran");
                    self.ui_state.set_banner(
                        format!(
                            "Siaran Wi-Fi LAN diizinkan manual di jaringan publik ({network_key})."
                        ),
                        false,
                    );
                } else {
                    self.ui_state.set_banner(
                        "Siaran Wi-Fi LAN tetap dijeda demi keamanan di jaringan publik (USB ADB tetap aktif).",
                        false,
                    );
                }
            }
            TrayEvent::UpdateReady {
                version,
                installer_path,
            } => {
                tracing::info!(
                    "Update v{} downloaded to {}",
                    version,
                    installer_path.display()
                );
                self.tray.show_update_ready(&version);
                self.ui_state.update_state = UpdateUiState::Ready {
                    version,
                    path: installer_path.clone(),
                };
                self.pending_installer = Some(installer_path);
            }
            TrayEvent::UpdateFailed(msg) => {
                tracing::warn!("Update failed: {}", msg);
                self.tray.show_update_failed();
                self.ui_state.update_state = UpdateUiState::Failed(msg);
            }
            TrayEvent::UpdateChecking => {
                self.tray.show_update_checking();
                self.ui_state.update_state = UpdateUiState::Checking;
            }
            TrayEvent::UpdateUpToDate => {
                self.tray.show_update_up_to_date();
                self.ui_state.update_state = UpdateUiState::UpToDate;
                let sender = self.ui_sender.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(5));
                    let _ = sender.send(TrayEvent::ClearUpdateStatus);
                });
            }
            TrayEvent::ClearUpdateStatus => {
                self.tray.remove_update_up_to_date_item();
                self.tray.remove_update_checking_item();
            }
            TrayEvent::DiscoveredDevice {
                device_id,
                name,
                addr,
                transport,
            } => {
                self.tray
                    .add_device(device_id.clone(), &name, addr, transport);
                self.tray.set_device_connected(&device_id, true);
                self.ui_state
                    .upsert_device(device_id, name, addr, transport);
                let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
            }
            TrayEvent::DeviceLost { device_id, .. } => {
                self.tray.set_device_connected(&device_id, false);
                self.tray.remove_device(&device_id);
                self.ui_state.remove_device(&device_id);
            }
            TrayEvent::PanelSnapshot(snapshot) => {
                let mut effective_broadcasting = snapshot.is_broadcasting;
                if snapshot.network_profile.is_public() {
                    let net_key = snapshot
                        .network_profile
                        .name
                        .clone()
                        .unwrap_or_else(|| "Jaringan Publik".to_string());
                    let is_approved =
                        self.approved_public_network.as_deref() == Some(net_key.as_str());
                    self.ui_state.public_network_approved = is_approved;
                    if !is_approved && snapshot.is_broadcasting {
                        let _ = self.command_tx.try_send(AppCommand::PauseForPublicNetwork(
                            snapshot.network_profile.clone(),
                        ));
                        effective_broadcasting = false;
                        self.ui_state.set_banner(
                            format!(
                                "Jaringan Publik terdeteksi ({net_key}). Siaran Wi-Fi LAN dijeda otomatis demi keamanan (USB ADB tetap aktif)."
                            ),
                            true,
                        );
                    }
                } else {
                    self.approved_public_network = None;
                    self.ui_state.public_network_approved = false;
                }

                self.ui_state.is_broadcasting = effective_broadcasting;
                self.tray
                    .broadcast_toggle_item
                    .set_text(if effective_broadcasting {
                        "Hentikan Siaran"
                    } else {
                        "Mulai Siaran"
                    });
                self.ui_state.snapshot = snapshot;
                self.ui_state.snapshot.is_broadcasting = effective_broadcasting;
            }
            TrayEvent::PcVolumeChanged(level) => {
                self.ui_state.snapshot.pc_output_volume = level;
            }
            TrayEvent::OutputRoutingChanged(status) => {
                self.ui_state.snapshot.output_routing_status = status;
            }
            TrayEvent::PhoneSettingsUpdated {
                device_id,
                settings,
            } => {
                self.ui_state.apply_phone_settings(&device_id, settings);
            }
            TrayEvent::PhoneTelemetryUpdated {
                device_id,
                telemetry,
            } => {
                self.ui_state.apply_phone_telemetry(&device_id, telemetry);
            }
            TrayEvent::PcConfigUpdated {
                mode,
                target_device_id,
            } => {
                self.ui_state.pc_output_mode = mode;
                self.ui_state.streaming_output_device_id = target_device_id;
            }
            TrayEvent::ActionFeedback { message, is_error } => {
                self.ui_state.set_banner(message, is_error);
            }
            TrayEvent::VbCableInstalling(installing) => {
                self.ui_state.installing_vbcable = installing;
            }
            TrayEvent::ShowWindow => {
                self.show_window(ctx);
                let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
            }
            TrayEvent::MenuClicked(menu_id) => {
                self.handle_menu_event(&menu_id, ctx);
            }
            TrayEvent::FatalError(message) => {
                display_error_dialog(message);
            }
            TrayEvent::FirewallWarning(message) => {
                std::thread::spawn(move || {
                    crate::dialog::MessageDialog::new()
                        .set_title("Peringatan Firewall Gemacast")
                        .set_description(message)
                        .set_level(crate::dialog::MessageLevel::Warning)
                        .set_buttons(crate::dialog::MessageButtons::Ok)
                        .show();
                });
            }
            TrayEvent::ShutdownRequested => {
                self.begin_shutdown();
            }
            TrayEvent::ShutdownComplete => {
                tracing::info!("Shutdown complete. Exiting.");
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn handle_menu_event(&mut self, menu_id: &tray_icon::menu::MenuId, ctx: &egui::Context) {
        if *menu_id == self.tray.open_panel_item.id() {
            self.show_window(ctx);
            let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
            return;
        }

        if let Some(ref update_item) = self.tray.update_menu_item
            && *menu_id == update_item.id()
        {
            self.confirm_and_install_update();
            return;
        }

        if let Some(ref failed_item) = self.tray.update_failed_menu_item
            && *menu_id == failed_item.id()
        {
            self.tray.remove_update_failed_item();
            let _ = self.command_tx.try_send(AppCommand::CheckForUpdates);
            return;
        }

        if *menu_id == self.tray.check_update_menu_item.id() {
            let _ = self.command_tx.try_send(AppCommand::CheckForUpdates);
            return;
        }

        if let Some(device_id) = self.tray.find_device_by_menu_id(menu_id) {
            if let Err(e) = self
                .command_tx
                .try_send(AppCommand::KickDevice(device_id.clone()))
            {
                display_error_dialog(e.to_string());
            }
            self.tray.set_device_connected(&device_id, false);
            self.tray.remove_device(&device_id);
            self.ui_state.remove_device(&device_id);
            return;
        }

        if *menu_id == self.tray.broadcast_toggle_item.id() {
            self.toggle_broadcast();
            return;
        }

        if *menu_id == self.tray.launch_on_startup_item.id() {
            let new_state = self.tray.launch_on_startup_item.is_checked();
            self.set_launch_on_startup(new_state);
            return;
        }

        if *menu_id == self.tray.quit_menu_item.id() {
            self.begin_shutdown();
        }
    }

    fn handle_ui_action(&mut self, action: UiAction, ctx: &egui::Context) {
        match action {
            UiAction::ToggleBroadcast => self.toggle_broadcast(),
            UiAction::KickDevice(device_id) => {
                if let Err(e) = self
                    .command_tx
                    .try_send(AppCommand::KickDevice(device_id.clone()))
                {
                    self.ui_state
                        .set_banner(format!("Gagal memutus perangkat: {e}"), true);
                } else {
                    self.tray.set_device_connected(&device_id, false);
                    self.tray.remove_device(&device_id);
                    self.ui_state.remove_device(&device_id);
                }
            }
            UiAction::ChangeDeviceSource { device_id, source } => {
                let _ = self
                    .command_tx
                    .try_send(AppCommand::ChangeDeviceSource { device_id, source });
            }
            UiAction::ChangeDeviceBitrate { device_id, bitrate } => {
                let _ = self
                    .command_tx
                    .try_send(AppCommand::ChangeDeviceBitrate { device_id, bitrate });
            }
            UiAction::SyncPhoneSettings {
                device_id,
                settings,
            } => {
                let _ = self
                    .command_tx
                    .try_send(AppCommand::SyncPhoneSettingsToDevice {
                        device_id,
                        settings,
                    });
            }
            UiAction::ForgetTrustedDevice(device_id) => {
                let _ = self
                    .command_tx
                    .try_send(AppCommand::ForgetTrustedDevice(device_id));
            }
            UiAction::ForgetInactiveTrustedDevices => {
                let _ = self
                    .command_tx
                    .try_send(AppCommand::ForgetInactiveTrustedDevices);
            }
            UiAction::RefreshDiagnostics => {
                let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
                self.last_diagnostics_refresh = Instant::now();
            }
            UiAction::SetLaunchOnStartup(enabled) => self.set_launch_on_startup(enabled),
            UiAction::SetStartMinimized(enabled) => self.set_start_minimized(enabled),
            UiAction::ConfigureOutputRouting {
                mode,
                target_device_id,
            } => self.configure_output_routing(mode, target_device_id),
            UiAction::InstallVbCable => {
                self.ui_state.installing_vbcable = true;
                let _ = self.command_tx.try_send(AppCommand::InstallVbCable);
            }
            UiAction::OpenVbCableDownload => {
                if let Err(e) = open::that("https://vb-audio.com/Cable/") {
                    self.ui_state
                        .set_banner(format!("Gagal membuka halaman VB-CABLE: {e}"), true);
                }
            }
            UiAction::ToggleTheme => {
                self.ui_state.dark_mode = !self.ui_state.dark_mode;
                crate::ui::apply_theme(ctx, self.ui_state.dark_mode);
                let dark_mode = self.ui_state.dark_mode;
                let _ = crate::config::update_config(|cfg| {
                    cfg.dark_mode = dark_mode;
                });
            }
            UiAction::CheckForUpdates => {
                let _ = self.command_tx.try_send(AppCommand::CheckForUpdates);
            }
            UiAction::InstallUpdate => self.confirm_and_install_update(),
            UiAction::OpenConfigFolder => {
                let path = crate::config::config_path();
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                    if let Err(e) = open::that(dir) {
                        self.ui_state
                            .set_banner(format!("Gagal membuka folder konfigurasi: {e}"), true);
                    }
                }
            }
            UiAction::HideToTray => Self::hide_window(ctx),
            UiAction::QuitApp => self.begin_shutdown(),
            UiAction::DismissBanner => self.ui_state.banner = None,
        }
    }
}

impl eframe::App for GemacastDesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.ui_rx.try_recv() {
            self.handle_tray_event(event, ctx);
        }

        if let Some(started) = self.shutdown_started_at
            && started.elapsed() > Duration::from_secs(3)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            Self::hide_window(ctx);
            return;
        }

        // Refresh audio sessions & network info every 3s while the window is open.
        if !self.quitting && self.last_diagnostics_refresh.elapsed() >= Duration::from_secs(3) {
            self.last_diagnostics_refresh = Instant::now();
            let _ = self.command_tx.try_send(AppCommand::RefreshDiagnostics);
        }

        let actions = crate::ui::render(ctx, &mut self.ui_state);
        for action in actions {
            self.handle_ui_action(action, ctx);
        }

        ctx.request_repaint_after(Duration::from_secs(3));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ui_sender.clear_window_handle();
        let _ = self.command_tx.try_send(AppCommand::StopAllStreams);
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tray_icon::dpi::PhysicalPosition;
    use tray_icon::{Rect, TrayIconId};

    fn dummy_rect() -> Rect {
        Rect {
            position: PhysicalPosition::new(0.0, 0.0),
            size: tray_icon::dpi::PhysicalSize::new(16, 16),
        }
    }

    fn left_click(state: MouseButtonState) -> TrayIconEvent {
        TrayIconEvent::Click {
            id: TrayIconId::new("test"),
            position: PhysicalPosition::new(1.0, 1.0),
            rect: dummy_rect(),
            button: MouseButton::Left,
            button_state: state,
        }
    }

    fn left_double_click() -> TrayIconEvent {
        TrayIconEvent::DoubleClick {
            id: TrayIconId::new("test"),
            position: PhysicalPosition::new(1.0, 1.0),
            rect: dummy_rect(),
            button: MouseButton::Left,
        }
    }

    #[test]
    fn single_left_click_does_not_open_window() {
        let mut detector = TrayDoubleClickDetector::default();
        let t0 = Instant::now();
        assert!(!detector.on_event(&left_click(MouseButtonState::Down), t0));
        assert!(!detector.on_event(
            &left_click(MouseButtonState::Up),
            t0 + Duration::from_millis(40)
        ));
    }

    #[test]
    fn slow_two_left_clicks_do_not_open_window() {
        let mut detector = TrayDoubleClickDetector::default();
        let t0 = Instant::now();
        assert!(!detector.on_event(&left_click(MouseButtonState::Down), t0));
        assert!(!detector.on_event(
            &left_click(MouseButtonState::Down),
            t0 + Duration::from_millis(800),
        ));
    }

    #[test]
    fn native_double_click_opens_window_once() {
        let mut detector = TrayDoubleClickDetector::default();
        let t0 = Instant::now();
        assert!(!detector.on_event(&left_click(MouseButtonState::Down), t0));
        assert!(detector.on_event(&left_double_click(), t0 + Duration::from_millis(180)));
        assert!(!detector.on_event(
            &left_click(MouseButtonState::Up),
            t0 + Duration::from_millis(210)
        ));
    }

    #[test]
    fn rapid_consecutive_left_clicks_open_window_and_deduplicate_double_click() {
        let mut detector = TrayDoubleClickDetector::default();
        let t0 = Instant::now();
        assert!(!detector.on_event(&left_click(MouseButtonState::Down), t0));
        assert!(detector.on_event(
            &left_click(MouseButtonState::Down),
            t0 + Duration::from_millis(160),
        ));
        assert!(!detector.on_event(&left_double_click(), t0 + Duration::from_millis(165)));
    }

    #[test]
    fn right_click_never_opens_window() {
        let mut detector = TrayDoubleClickDetector::default();
        let t0 = Instant::now();
        let right_down = TrayIconEvent::Click {
            id: TrayIconId::new("test"),
            position: PhysicalPosition::new(1.0, 1.0),
            rect: dummy_rect(),
            button: MouseButton::Right,
            button_state: MouseButtonState::Down,
        };
        assert!(!detector.on_event(&right_down, t0));
        assert!(!detector.on_event(&right_down, t0 + Duration::from_millis(100)));
    }
}
