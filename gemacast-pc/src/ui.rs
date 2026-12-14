//! Native Rust desktop control panel rendered with `egui`.
//!
//! Styled with Gemacast's Gruvbox Light and Dark palette so the desktop panel
//! shares visual identity with the website and Android app without needing a browser.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use gemacast_core::control::types::SyncedPhoneSettings;
use gemacast_core::domain::types::{AudioSource, DeviceId, TransportType};
use gemacast_core::network::Ports;

use crate::auto_mute::{PcOutputMode, find_preferred_virtual_output};
use crate::events::PanelSnapshot;

/// Active tab inside the PC control panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlTab {
    #[default]
    DevicesAndAudio,
    NetworkAndPorts,
    Settings,
}

/// Update checker state displayed in the Settings tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateUiState {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Ready {
        version: String,
        path: PathBuf,
    },
    Failed(String),
}

/// Live connected phone entry tracked on the UI side.
#[derive(Debug, Clone)]
pub struct ConnectedDeviceView {
    pub device_id: DeviceId,
    pub name: String,
    pub addr: SocketAddr,
    pub transport: Option<TransportType>,
    pub selected_source: AudioSource,
    pub selected_bitrate: Option<i32>,
    pub buffer_preset: String,
    pub gain_db: f32,
    pub last_gain_sent: f32,
    pub last_gain_sent_at: Instant,
    pub match_pc_volume: bool,
    pub exclusive_mode: bool,
}

impl ConnectedDeviceView {
    pub fn apply_synced_settings(&mut self, settings: SyncedPhoneSettings) {
        if let Some(source) = settings.source {
            self.selected_source = source;
        }
        if let Some(bitrate) = settings.bitrate {
            self.selected_bitrate = bitrate;
        }
        if let Some(buffer_preset) = settings.buffer_preset {
            self.buffer_preset = buffer_preset;
        }
        if let Some(gain_db) = settings.gain_db {
            let clamped = gain_db.clamp(-24.0, 12.0);
            self.gain_db = clamped;
            self.last_gain_sent = clamped;
        }
        if let Some(match_pc_volume) = settings.match_pc_volume {
            self.match_pc_volume = match_pc_volume;
        }
        if let Some(exclusive_mode) = settings.exclusive_mode {
            self.exclusive_mode = exclusive_mode;
        }
    }

    pub fn transport_label(&self) -> &'static str {
        if self.addr.ip().is_loopback() {
            "ADB"
        } else {
            match self.transport {
                Some(TransportType::Usb) => "USB",
                Some(TransportType::Adb) => "ADB",
                Some(TransportType::Wifi) | None => "WIFI",
            }
        }
    }
}

/// Action emitted by the UI view back to [`crate::app::GemacastDesktopApp`].
pub enum UiAction {
    ToggleBroadcast,
    KickDevice(DeviceId),
    ChangeDeviceSource {
        device_id: DeviceId,
        source: AudioSource,
    },
    ChangeDeviceBitrate {
        device_id: DeviceId,
        bitrate: Option<i32>,
    },
    SyncPhoneSettings {
        device_id: DeviceId,
        settings: SyncedPhoneSettings,
    },
    ForgetTrustedDevice(DeviceId),
    RefreshDiagnostics,
    SetLaunchOnStartup(bool),
    SetStartMinimized(bool),
    ConfigureOutputRouting {
        mode: PcOutputMode,
        target_device_id: Option<String>,
    },
    InstallVbCable,
    OpenVbCableDownload,
    ToggleTheme,
    CheckForUpdates,
    InstallUpdate,
    OpenConfigFolder,
    HideToTray,
    QuitApp,
    DismissBanner,
}

/// All mutable view state needed to draw the control panel.
pub struct UiState {
    pub active_tab: ControlTab,
    pub dark_mode: bool,
    pub is_broadcasting: bool,
    pub launch_on_startup: bool,
    pub start_minimized: bool,
    pub pc_output_mode: PcOutputMode,
    pub streaming_output_device_id: Option<String>,
    pub installing_vbcable: bool,
    pub show_all_processes: bool,
    pub snapshot: PanelSnapshot,
    pub connected_devices: BTreeMap<String, ConnectedDeviceView>,
    pub update_state: UpdateUiState,
    pub banner: Option<(String, bool)>,
    pub logo_texture: Option<egui::TextureHandle>,
}

impl UiState {
    pub fn new(
        dark_mode: bool,
        launch_on_startup: bool,
        start_minimized: bool,
        pc_output_mode: PcOutputMode,
        streaming_output_device_id: Option<String>,
    ) -> Self {
        Self {
            active_tab: ControlTab::DevicesAndAudio,
            dark_mode,
            is_broadcasting: true,
            launch_on_startup,
            start_minimized,
            pc_output_mode,
            streaming_output_device_id,
            installing_vbcable: false,
            show_all_processes: false,
            snapshot: PanelSnapshot {
                streamer_name: whoami::devicename().unwrap_or_else(|_| "Desktop PC".to_string()),
                is_broadcasting: true,
                network_interfaces: crate::tasks::command_handler::collect_local_ipv4_interfaces(),
                ..Default::default()
            },
            connected_devices: BTreeMap::new(),
            update_state: UpdateUiState::Idle,
            banner: None,
            logo_texture: None,
        }
    }

    pub fn set_banner(&mut self, message: impl Into<String>, is_error: bool) {
        self.banner = Some((message.into(), is_error));
    }

    pub fn upsert_device(
        &mut self,
        device_id: DeviceId,
        name: String,
        addr: SocketAddr,
        transport: Option<TransportType>,
    ) {
        let key = device_id.0.clone();
        if let Some(existing) = self.connected_devices.get_mut(&key) {
            existing.name = name;
            existing.addr = addr;
            existing.transport = transport;
            return;
        }
        self.connected_devices.insert(
            key,
            ConnectedDeviceView {
                device_id,
                name,
                addr,
                transport,
                selected_source: AudioSource::Desktop,
                selected_bitrate: Some(128_000),
                buffer_preset: "auto".to_string(),
                gain_db: 0.0,
                last_gain_sent: 0.0,
                last_gain_sent_at: Instant::now(),
                match_pc_volume: false,
                exclusive_mode: false,
            },
        );
    }

    pub fn apply_phone_settings(&mut self, device_id: &DeviceId, settings: SyncedPhoneSettings) {
        if let Some(dev) = self.connected_devices.get_mut(&device_id.0) {
            dev.apply_synced_settings(settings);
        }
    }

    pub fn remove_device(&mut self, device_id: &DeviceId) {
        self.connected_devices.remove(&device_id.0);
    }
}

/// Gruvbox palette tokens (every text/background pair verified >= 4.5:1 WCAG AA).
struct Palette {
    bg: Color32,
    surface: Color32,
    inset: Color32,
    ink: Color32,
    muted: Color32,
    border: Color32,
    border_strong: Color32,
    accent: Color32,
    accent_ink: Color32,
    primary: Color32,
    primary_ink: Color32,
    ok_bg: Color32,
    ok_fg: Color32,
    ok_border: Color32,
    err_bg: Color32,
    err_fg: Color32,
    err_border: Color32,
    info_bg: Color32,
    info_fg: Color32,
    info_border: Color32,
}

impl Palette {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                bg: Color32::from_rgb(0x1d, 0x20, 0x21),
                surface: Color32::from_rgb(0x28, 0x28, 0x28),
                inset: Color32::from_rgb(0x32, 0x30, 0x2f),
                ink: Color32::from_rgb(0xeb, 0xdb, 0xb2),
                muted: Color32::from_rgb(0xbd, 0xae, 0x93),
                border: Color32::from_rgb(0x50, 0x49, 0x45),
                border_strong: Color32::from_rgb(0xeb, 0xdb, 0xb2),
                accent: Color32::from_rgb(0xfb, 0x49, 0x34),
                accent_ink: Color32::from_rgb(0x1d, 0x20, 0x21),
                primary: Color32::from_rgb(0xeb, 0xdb, 0xb2),
                primary_ink: Color32::from_rgb(0x1d, 0x20, 0x21),
                ok_bg: Color32::from_rgb(0x2b, 0x2e, 0x1f),
                ok_fg: Color32::from_rgb(0xb8, 0xbb, 0x26),
                ok_border: Color32::from_rgb(0x79, 0x74, 0x0e),
                err_bg: Color32::from_rgb(0x3b, 0x22, 0x21),
                err_fg: Color32::from_rgb(0xfb, 0x80, 0x72),
                err_border: Color32::from_rgb(0xcc, 0x24, 0x1d),
                info_bg: Color32::from_rgb(0x1f, 0x2d, 0x2c),
                info_fg: Color32::from_rgb(0x83, 0xa5, 0x98),
                info_border: Color32::from_rgb(0x45, 0x85, 0x88),
            }
        } else {
            Self {
                bg: Color32::from_rgb(0xfb, 0xf1, 0xc7),
                surface: Color32::from_rgb(0xeb, 0xdb, 0xb2),
                inset: Color32::from_rgb(0xf5, 0xeb, 0xd0),
                ink: Color32::from_rgb(0x3c, 0x38, 0x36),
                muted: Color32::from_rgb(0x50, 0x49, 0x45),
                border: Color32::from_rgb(0xbd, 0xae, 0x93),
                border_strong: Color32::from_rgb(0x3c, 0x38, 0x36),
                accent: Color32::from_rgb(0x9d, 0x00, 0x06),
                accent_ink: Color32::from_rgb(0xfb, 0xf1, 0xc7),
                primary: Color32::from_rgb(0x3c, 0x38, 0x36),
                primary_ink: Color32::from_rgb(0xfb, 0xf1, 0xc7),
                ok_bg: Color32::from_rgb(0xe5, 0xdf, 0xb8),
                ok_fg: Color32::from_rgb(0x4a, 0x52, 0x0b),
                ok_border: Color32::from_rgb(0x8d, 0x8c, 0x45),
                err_bg: Color32::from_rgb(0xf2, 0xd8, 0xd3),
                err_fg: Color32::from_rgb(0x9d, 0x00, 0x06),
                err_border: Color32::from_rgb(0xcc, 0x24, 0x1d),
                info_bg: Color32::from_rgb(0xd8, 0xe6, 0xe2),
                info_fg: Color32::from_rgb(0x07, 0x5a, 0x6b),
                info_border: Color32::from_rgb(0x42, 0x7b, 0x58),
            }
        }
    }
}

fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke::new(width, color)
}

/// Apply the Gruvbox theme to `egui`'s global visuals.
pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let p = Palette::for_theme(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.faint_bg_color = p.inset;
    visuals.extreme_bg_color = p.inset;
    visuals.override_text_color = Some(p.ink);
    visuals.window_stroke = stroke(1.5, p.border_strong);
    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = stroke(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = stroke(1.0, p.ink);
    visuals.widgets.inactive.bg_fill = p.bg;
    visuals.widgets.inactive.weak_bg_fill = p.bg;
    visuals.widgets.inactive.bg_stroke = stroke(1.2, p.border_strong);
    visuals.widgets.inactive.fg_stroke = stroke(1.2, p.ink);
    visuals.widgets.hovered.bg_fill = p.inset;
    visuals.widgets.hovered.weak_bg_fill = p.inset;
    visuals.widgets.hovered.bg_stroke = stroke(1.5, p.border_strong);
    visuals.widgets.hovered.fg_stroke = stroke(1.5, p.ink);
    visuals.widgets.active.bg_fill = p.surface;
    visuals.widgets.active.bg_stroke = stroke(1.5, p.border_strong);
    visuals.widgets.active.fg_stroke = stroke(1.5, p.ink);
    visuals.selection.bg_fill = p.info_bg;
    visuals.selection.stroke = stroke(1.2, p.info_fg);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.interaction.selectable_labels = false;
    });
}

const BITRATE_PRESETS: &[(Option<i32>, &str)] = &[
    (None, "Raw PCM (Lossless)"),
    (Some(512_000), "Opus 512 kbps"),
    (Some(450_000), "Opus 450 kbps"),
    (Some(256_000), "Opus 256 kbps"),
    (Some(128_000), "Opus 128 kbps"),
    (Some(96_000), "Opus 96 kbps"),
    (Some(64_000), "Opus 64 kbps"),
    (Some(32_000), "Opus 32 kbps"),
    (Some(24_000), "Opus 24 kbps"),
    (Some(10_000), "Opus 10 kbps"),
];

const BUFFER_PRESETS: &[(&str, &str)] = &[
    ("auto", "Auto (Adaptif)"),
    ("wired", "Wired (USB/ADB)"),
    ("fast", "Fast (Low Latency)"),
    ("balanced", "Balanced"),
    ("stable", "Stable"),
    ("resilient", "Resilient"),
    ("nobuffer", "No Buffer"),
];

fn buffer_preset_label(id: &str) -> String {
    for (key, label) in BUFFER_PRESETS {
        if *key == id {
            return (*label).to_string();
        }
    }
    id.to_string()
}

fn bitrate_label(bitrate: Option<i32>) -> String {
    for (val, label) in BITRATE_PRESETS {
        if *val == bitrate {
            return (*label).to_string();
        }
    }
    match bitrate {
        None => "PCM (Lossless)".to_string(),
        Some(bps) => format!("Opus {} kbps", bps / 1000),
    }
}

fn source_label(source: &AudioSource) -> String {
    match source {
        AudioSource::Desktop => "Desktop Audio (Semua Suara PC)".to_string(),
        AudioSource::Process { name, pid } => format!("{name} (PID {pid})"),
    }
}

/// Render the entire control panel and return any user actions triggered this frame.
pub fn render(ctx: &egui::Context, state: &mut UiState) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let p = Palette::for_theme(state.dark_mode);

    if state.logo_texture.is_none()
        && let Some(img) = crate::tray::load_logo_color_image()
    {
        state.logo_texture =
            Some(ctx.load_texture("gemacast_logo", img, egui::TextureOptions::LINEAR));
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && state.banner.is_some() {
        actions.push(UiAction::DismissBanner);
    }

    // ── Header Bar ──────────────────────────────────────────────────────────
    egui::TopBottomPanel::top("header_bar")
        .frame(
            egui::Frame::NONE
                .fill(p.surface)
                .inner_margin(Margin::symmetric(18, 12))
                .stroke(stroke(1.5, p.border_strong)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = &state.logo_texture {
                    ui.image((tex.id(), Vec2::splat(30.0)));
                    ui.add_space(4.0);
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Gemacast PC")
                                .size(18.0)
                                .strong()
                                .color(p.ink),
                        );
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(12.0)
                                .color(p.muted),
                        );
                    });
                    ui.label(
                        RichText::new(format!("Host: {}", state.snapshot.streamer_name))
                            .size(12.0)
                            .color(p.muted),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if secondary_button(ui, "Ke Tray", &p).clicked() {
                        actions.push(UiAction::HideToTray);
                    }
                    let theme_text = if state.dark_mode {
                        "Mode Terang"
                    } else {
                        "Mode Gelap"
                    };
                    if secondary_button(ui, theme_text, &p).clicked() {
                        actions.push(UiAction::ToggleTheme);
                    }
                    if secondary_button(ui, "Segarkan", &p).clicked() {
                        actions.push(UiAction::RefreshDiagnostics);
                    }
                });
            });
        });

    // ── Footer Strip ────────────────────────────────────────────────────────
    egui::TopBottomPanel::bottom("footer_bar")
        .frame(
            egui::Frame::NONE
                .fill(p.surface)
                .inner_margin(Margin::symmetric(18, 7))
                .stroke(stroke(1.0, p.border)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Menutup jendela (X) menyembunyikan Gemacast ke system tray.")
                        .size(11.5)
                        .color(p.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("Terhubung: {} HP", state.connected_devices.len()))
                            .size(11.5)
                            .strong()
                            .color(p.ink),
                    );
                });
            });
        });

    // ── Central Content ─────────────────────────────────────────────────────
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(p.bg)
                .inner_margin(Margin::symmetric(18, 14)),
        )
        .show(ctx, |ui| {
            // Dismissible feedback banner
            if let Some((msg, is_error)) = state.banner.clone() {
                let (bg, fg, border) = if is_error {
                    (p.err_bg, p.err_fg, p.err_border)
                } else {
                    (p.ok_bg, p.ok_fg, p.ok_border)
                };
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(stroke(1.2, border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(msg).color(fg).strong().size(12.5));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("Tutup").clicked() {
                                        actions.push(UiAction::DismissBanner);
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(10.0);
            }

            // Hero Status & Broadcast Control Card
            render_hero_card(ui, ctx, state, &p, &mut actions);
            ui.add_space(12.0);

            // Tab Bar
            render_tab_bar(ui, state, &p);
            ui.add_space(10.0);

            // Active Tab Body (scrollable)
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match state.active_tab {
                    ControlTab::DevicesAndAudio => {
                        render_devices_and_audio_tab(ui, state, &p, &mut actions);
                    }
                    ControlTab::NetworkAndPorts => {
                        render_network_tab(ui, ctx, state, &p);
                    }
                    ControlTab::Settings => {
                        render_settings_tab(ui, state, &p, &mut actions);
                    }
                });
        });

    actions
}

fn output_mode_label(mode: PcOutputMode) -> &'static str {
    match mode {
        PcOutputMode::Normal => "Normal (Speaker PC menyala)",
        PcOutputMode::MuteHardware => "Mute Hardware (Mute speaker PC)",
        PcOutputMode::SwitchOutputDevice => "Pindah ke Output Virtual",
    }
}

fn render_output_routing_controls(
    ui: &mut egui::Ui,
    state: &mut UiState,
    p: &Palette,
    actions: &mut Vec<UiAction>,
    id_prefix: &str,
) {
    let devices = state.snapshot.output_devices.clone();
    let virtual_dev = find_preferred_virtual_output(&devices).cloned();
    let mut next_mode = state.pc_output_mode;
    let mut mode_changed = false;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Output PC saat streaming:")
                .size(12.0)
                .strong()
                .color(p.muted),
        );
        egui::ComboBox::from_id_salt(format!("{id_prefix}_mode"))
            .selected_text(output_mode_label(state.pc_output_mode))
            .width(220.0)
            .show_ui(ui, |ui| {
                for candidate in [
                    PcOutputMode::Normal,
                    PcOutputMode::MuteHardware,
                    PcOutputMode::SwitchOutputDevice,
                ] {
                    if ui
                        .selectable_label(
                            state.pc_output_mode == candidate,
                            output_mode_label(candidate),
                        )
                        .clicked()
                        && state.pc_output_mode != candidate
                    {
                        next_mode = candidate;
                        mode_changed = true;
                    }
                }
            });

        if virtual_dev.is_some() {
            status_chip(ui, "Output Virtual Siap", p.ok_bg, p.ok_fg, p.ok_border);
        } else if cfg!(target_os = "windows") {
            let btn_label = if state.installing_vbcable {
                "Memasang VB-CABLE..."
            } else {
                "Pasang Output Virtual (VB-CABLE)"
            };
            if secondary_button_enabled(ui, !state.installing_vbcable, btn_label, p).clicked() {
                actions.push(UiAction::InstallVbCable);
            }
        }
    });

    let mut next_target = state.streaming_output_device_id.clone();
    let mut target_changed = false;

    if mode_changed
        && next_mode == PcOutputMode::SwitchOutputDevice
        && next_target.is_none()
        && let Some(ref vdev) = virtual_dev
    {
        next_target = Some(vdev.id.clone());
        target_changed = true;
    }

    if next_mode == PcOutputMode::SwitchOutputDevice {
        ui.add_space(6.0);
        let selected_name = next_target
            .as_deref()
            .and_then(|id| devices.iter().find(|d| d.id == id))
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Pilih perangkat output target...".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Output target:").size(12.0).color(p.muted));
            egui::ComboBox::from_id_salt(format!("{id_prefix}_target"))
                .selected_text(selected_name)
                .width(270.0)
                .show_ui(ui, |ui| {
                    for dev in &devices {
                        let label = if dev.is_default {
                            format!("{} [Default]", dev.name)
                        } else {
                            dev.name.clone()
                        };
                        let selected = next_target.as_deref() == Some(dev.id.as_str());
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            next_target = Some(dev.id.clone());
                            target_changed = true;
                        }
                    }
                });

            if virtual_dev.is_none() && secondary_button(ui, "Situs VB-CABLE", p).clicked() {
                actions.push(UiAction::OpenVbCableDownload);
            }
        });
    }

    if mode_changed || target_changed {
        state.pc_output_mode = next_mode;
        state.streaming_output_device_id = next_target.clone();
        actions.push(UiAction::ConfigureOutputRouting {
            mode: next_mode,
            target_device_id: next_target,
        });
    }
}

fn render_hero_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut UiState,
    p: &Palette,
    actions: &mut Vec<UiAction>,
) {
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(stroke(2.0, p.border_strong))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.columns(2, |cols| {
                // Left side: status & telemetry
                cols[0].vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Status Layanan PC")
                                .size(12.0)
                                .strong()
                                .color(p.muted),
                        );
                        if state.is_broadcasting {
                            status_chip(ui, "Siaran Aktif", p.ok_bg, p.ok_fg, p.ok_border);
                        } else {
                            status_chip(ui, "Siaran Berhenti", p.err_bg, p.err_fg, p.err_border);
                        }
                    });

                    ui.add_space(6.0);
                    let headline = if state.is_broadcasting {
                        "Siap menerima koneksi Android (Wi-Fi, USB, ADB)"
                    } else {
                        "Broadcast dihentikan, perangkat tidak dapat terhubung"
                    };
                    ui.label(RichText::new(headline).size(16.0).strong().color(p.ink));

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let vol_text = state
                            .snapshot
                            .pc_output_volume
                            .map(|v| format!("{}%", (v * 100.0).round() as i32))
                            .unwrap_or_else(|| "Tidak terbaca".to_string());
                        meta_pill(ui, "Volume PC", &vol_text, p);

                        if let Some(ref switched_name) =
                            state.snapshot.output_routing_status.switched_to_device_name
                        {
                            status_chip(
                                ui,
                                &format!("Output -> {switched_name}"),
                                p.ok_bg,
                                p.ok_fg,
                                p.ok_border,
                            );
                        } else if state.snapshot.output_routing_status.muted_by_app {
                            status_chip(
                                ui,
                                "Speaker PC Di-mute",
                                p.info_bg,
                                p.info_fg,
                                p.info_border,
                            );
                        }

                        let fp = &state.snapshot.pc_certificate_fingerprint;
                        let short_fp = if fp.is_empty() {
                            "Menyiapkan...".to_string()
                        } else {
                            format!("{}...", &fp[..fp.len().min(12)])
                        };
                        meta_pill(ui, "Fingerprint", &short_fp, p);

                        if !fp.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Salin").size(11.5).color(p.ink),
                                    )
                                    .fill(p.bg)
                                    .stroke(stroke(1.0, p.border_strong)),
                                )
                                .clicked()
                        {
                            ctx.copy_text(fp.clone());
                            state.set_banner("Fingerprint sertifikat PC disalin.", false);
                        }
                    });
                });

                // Right side: main broadcast & quit actions
                cols[1].with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    let toggle_label = if state.is_broadcasting {
                        "Hentikan Siaran (Stop Stream)"
                    } else {
                        "Mulai Siaran (Start Stream)"
                    };
                    let toggle_btn =
                        egui::Button::new(RichText::new(toggle_label).size(13.5).strong().color(
                            if state.is_broadcasting {
                                p.primary_ink
                            } else {
                                p.accent_ink
                            },
                        ))
                        .min_size(Vec2::new(235.0, 38.0))
                        .fill(if state.is_broadcasting {
                            p.primary
                        } else {
                            p.accent
                        })
                        .stroke(stroke(1.5, p.border_strong))
                        .corner_radius(CornerRadius::same(6));

                    if ui.add(toggle_btn).clicked() {
                        actions.push(UiAction::ToggleBroadcast);
                    }

                    ui.add_space(6.0);

                    let quit_btn = egui::Button::new(
                        RichText::new("Keluar Aplikasi (Quit)")
                            .size(12.5)
                            .strong()
                            .color(p.err_fg),
                    )
                    .min_size(Vec2::new(235.0, 32.0))
                    .fill(p.err_bg)
                    .stroke(stroke(1.2, p.err_border))
                    .corner_radius(CornerRadius::same(6));

                    if ui.add(quit_btn).clicked() {
                        actions.push(UiAction::QuitApp);
                    }
                });
            });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            render_output_routing_controls(ui, state, p, actions, "hero_out");
        });
}

fn render_tab_bar(ui: &mut egui::Ui, state: &mut UiState, p: &Palette) {
    ui.horizontal(|ui| {
        let tabs = [
            (
                ControlTab::DevicesAndAudio,
                format!("Perangkat & Audio ({})", state.connected_devices.len()),
            ),
            (ControlTab::NetworkAndPorts, "Jaringan & Port".to_string()),
            (ControlTab::Settings, "Pengaturan".to_string()),
        ];

        for (tab, label) in tabs {
            let active = state.active_tab == tab;
            let btn =
                egui::Button::new(RichText::new(label).size(13.0).strong().color(if active {
                    p.accent_ink
                } else {
                    p.ink
                }))
                .min_size(Vec2::new(0.0, 34.0))
                .fill(if active { p.accent } else { p.surface })
                .stroke(stroke(
                    if active { 1.5 } else { 1.0 },
                    if active { p.border_strong } else { p.border },
                ))
                .corner_radius(CornerRadius::same(6));

            if ui.add(btn).clicked() {
                state.active_tab = tab;
            }
        }
    });
}

fn visible_audio_processes(
    all: &[gemacast_core::domain::types::ProcessInfo],
    show_all: bool,
) -> Vec<gemacast_core::domain::types::ProcessInfo> {
    let self_pid = std::process::id();
    all.iter()
        .filter(|proc_info| {
            if proc_info.pid == self_pid || proc_info.name.eq_ignore_ascii_case("gemacast-pc") {
                return false;
            }
            show_all || proc_info.has_audio_session
        })
        .cloned()
        .collect()
}

fn render_devices_and_audio_tab(
    ui: &mut egui::Ui,
    state: &mut UiState,
    p: &Palette,
    actions: &mut Vec<UiAction>,
) {
    let visible_processes =
        visible_audio_processes(&state.snapshot.processes, state.show_all_processes);

    // ── Section 1: Connected Phones ─────────────────────────────────────────
    section_card(ui, p, |ui| {
        ui.label(
            RichText::new("HP Terhubung (Live)")
                .size(14.5)
                .strong()
                .color(p.ink),
        );
        ui.label(
            RichText::new(
                "Ubah sumber audio (Desktop atau aplikasi tertentu), atur bitrate, atau putuskan koneksi langsung dari PC.",
            )
            .size(12.0)
            .color(p.muted),
        );
        ui.add_space(8.0);

        if state.connected_devices.is_empty() {
            empty_box(
                ui,
                p,
                "Belum ada HP yang terhubung. Buka aplikasi Gemacast di Android (lewat Wi-Fi, USB Tethering, atau USB ADB) lalu pilih PC ini.",
            );
        } else {
            let processes = visible_processes.clone();
            let device_keys: Vec<String> = state.connected_devices.keys().cloned().collect();

            for key in device_keys {
                let Some(dev) = state.connected_devices.get_mut(&key) else {
                    continue;
                };
                egui::Frame::NONE
                    .fill(p.inset)
                    .stroke(stroke(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&dev.name).size(14.0).strong().color(p.ink));
                            status_chip(
                                ui,
                                dev.transport_label(),
                                p.info_bg,
                                p.info_fg,
                                p.info_border,
                            );
                            ui.label(
                                RichText::new(dev.addr.ip().to_string())
                                    .monospace()
                                    .size(12.0)
                                    .color(p.muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let kick = egui::Button::new(
                                        RichText::new("Putuskan")
                                            .size(12.0)
                                            .strong()
                                            .color(p.err_fg),
                                    )
                                    .fill(p.err_bg)
                                    .stroke(stroke(1.0, p.err_border));
                                    if ui.add(kick).clicked() {
                                        actions.push(UiAction::KickDevice(dev.device_id.clone()));
                                    }
                                },
                            );
                        });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Sumber Audio:").size(12.0).color(p.muted));
                            let current_source_label = source_label(&dev.selected_source);
                            let mut next_source: Option<AudioSource> = None;

                            egui::ComboBox::from_id_salt(format!("src_{}", dev.device_id.0))
                                .selected_text(current_source_label)
                                .width(260.0)
                                .show_ui(ui, |ui| {
                                    let is_desktop =
                                        matches!(dev.selected_source, AudioSource::Desktop);
                                    if ui
                                        .selectable_label(
                                            is_desktop,
                                            "Desktop Audio (Semua Suara PC)",
                                        )
                                        .clicked()
                                        && !is_desktop
                                    {
                                        next_source = Some(AudioSource::Desktop);
                                    }
                                    for proc_info in &processes {
                                        let candidate = AudioSource::Process {
                                            pid: proc_info.pid,
                                            name: proc_info.name.clone(),
                                        };
                                        let selected = dev.selected_source == candidate;
                                        let tag = if proc_info.has_audio_session {
                                            format!(
                                                "{} (PID {}, Audio)",
                                                proc_info.name, proc_info.pid
                                            )
                                        } else {
                                            format!("{} (PID {})", proc_info.name, proc_info.pid)
                                        };
                                        if ui.selectable_label(selected, tag).clicked() && !selected
                                        {
                                            next_source = Some(candidate);
                                        }
                                    }
                                });

                            if let Some(new_src) = next_source {
                                dev.selected_source = new_src.clone();
                                actions.push(UiAction::ChangeDeviceSource {
                                    device_id: dev.device_id.clone(),
                                    source: new_src,
                                });
                            }

                            ui.add_space(10.0);
                            ui.label(RichText::new("Bitrate:").size(12.0).color(p.muted));
                            let mut next_bitrate: Option<Option<i32>> = None;

                            egui::ComboBox::from_id_salt(format!("br_{}", dev.device_id.0))
                                .selected_text(bitrate_label(dev.selected_bitrate))
                                .width(155.0)
                                .show_ui(ui, |ui| {
                                    for (preset, label) in BITRATE_PRESETS {
                                        let selected = dev.selected_bitrate == *preset;
                                        if ui.selectable_label(selected, *label).clicked()
                                            && !selected
                                        {
                                            next_bitrate = Some(*preset);
                                        }
                                    }
                                });

                            if let Some(new_br) = next_bitrate {
                                dev.selected_bitrate = new_br;
                                actions.push(UiAction::ChangeDeviceBitrate {
                                    device_id: dev.device_id.clone(),
                                    bitrate: new_br,
                                });
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Buffer Preset:").size(12.0).color(p.muted));
                            let mut next_preset: Option<String> = None;
                            egui::ComboBox::from_id_salt(format!("buf_{}", dev.device_id.0))
                                .selected_text(buffer_preset_label(&dev.buffer_preset))
                                .width(155.0)
                                .show_ui(ui, |ui| {
                                    for (key, label) in BUFFER_PRESETS {
                                        let selected = dev.buffer_preset == *key;
                                        if ui.selectable_label(selected, *label).clicked()
                                            && !selected
                                        {
                                            next_preset = Some((*key).to_string());
                                        }
                                    }
                                });
                            if let Some(preset) = next_preset {
                                dev.buffer_preset = preset.clone();
                                actions.push(UiAction::SyncPhoneSettings {
                                    device_id: dev.device_id.clone(),
                                    settings: SyncedPhoneSettings {
                                        buffer_preset: Some(preset),
                                        ..Default::default()
                                    },
                                });
                            }

                            ui.add_space(10.0);
                            ui.label(RichText::new("Gain:").size(12.0).color(p.muted));
                            let gain_resp = ui.add(
                                egui::Slider::new(&mut dev.gain_db, -24.0..=12.0)
                                    .step_by(0.5)
                                    .suffix(" dB"),
                            );
                            let gain_diff = (dev.gain_db - dev.last_gain_sent).abs() >= 0.05;
                            let should_flush_gain = gain_diff
                                && (gain_resp.drag_stopped()
                                    || !gain_resp.dragged()
                                    || dev.last_gain_sent_at.elapsed()
                                        >= Duration::from_millis(60));
                            if should_flush_gain {
                                dev.last_gain_sent = dev.gain_db;
                                dev.last_gain_sent_at = Instant::now();
                                actions.push(UiAction::SyncPhoneSettings {
                                    device_id: dev.device_id.clone(),
                                    settings: SyncedPhoneSettings {
                                        gain_db: Some(dev.gain_db),
                                        ..Default::default()
                                    },
                                });
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .checkbox(
                                    &mut dev.match_pc_volume,
                                    RichText::new("Match Volume With PC")
                                        .size(12.0)
                                        .color(p.ink),
                                )
                                .changed()
                            {
                                actions.push(UiAction::SyncPhoneSettings {
                                    device_id: dev.device_id.clone(),
                                    settings: SyncedPhoneSettings {
                                        match_pc_volume: Some(dev.match_pc_volume),
                                        ..Default::default()
                                    },
                                });
                            }

                            ui.add_space(12.0);
                            if ui
                                .checkbox(
                                    &mut dev.exclusive_mode,
                                    RichText::new("Exclusive Mode (Android)")
                                        .size(12.0)
                                        .color(p.ink),
                                )
                                .changed()
                            {
                                actions.push(UiAction::SyncPhoneSettings {
                                    device_id: dev.device_id.clone(),
                                    settings: SyncedPhoneSettings {
                                        exclusive_mode: Some(dev.exclusive_mode),
                                        ..Default::default()
                                    },
                                });
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        }
    });

    ui.add_space(10.0);

    // ── Section 2: Capturable PC Audio Processes (Volume Mixer aligned) ─────
    section_card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Aplikasi Audio di Volume Mixer")
                        .size(14.5)
                        .strong()
                        .color(p.ink),
                );
                let subtitle = if state.show_all_processes {
                    "Menampilkan semua proses PC (termasuk yang belum membuka sesi audio)."
                } else {
                    "Selaras dengan Windows Volume Mixer: hanya aplikasi dengan sesi audio aktif."
                };
                ui.label(RichText::new(subtitle).size(12.0).color(p.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "Segarkan Daftar", p).clicked() {
                    actions.push(UiAction::RefreshDiagnostics);
                }
                ui.add_space(6.0);
                ui.checkbox(
                    &mut state.show_all_processes,
                    RichText::new("Semua proses").size(12.0).color(p.muted),
                );
            });
        });

        ui.add_space(8.0);
        if visible_processes.is_empty() {
            empty_box(
                ui,
                p,
                "Belum ada aplikasi dengan sesi audio aktif di Volume Mixer. Putar audio di aplikasi (misal Chrome, Spotify, atau game) agar muncul di sini.",
            );
        } else {
            for proc_info in &visible_processes {
                egui::Frame::NONE
                    .fill(p.inset)
                    .stroke(stroke(1.0, p.border))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&proc_info.name)
                                    .size(13.0)
                                    .strong()
                                    .color(p.ink),
                            );
                            ui.label(
                                RichText::new(format!("PID {}", proc_info.pid))
                                    .monospace()
                                    .size(11.5)
                                    .color(p.muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if proc_info.has_audio_session {
                                        status_chip(
                                            ui,
                                            "Sesi Audio",
                                            p.ok_bg,
                                            p.ok_fg,
                                            p.ok_border,
                                        );
                                    } else {
                                        status_chip(
                                            ui,
                                            "Tanpa Audio",
                                            p.info_bg,
                                            p.info_fg,
                                            p.info_border,
                                        );
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        }
    });
}

fn render_network_tab(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut UiState, p: &Palette) {
    section_card(ui, p, |ui| {
        ui.label(
            RichText::new("Alamat Jaringan Lokal PC")
                .size(14.5)
                .strong()
                .color(p.ink),
        );
        ui.label(
            RichText::new(
                "Gunakan salah satu IP di bawah jika menghubungkan HP Android secara manual lewat Wi-Fi atau USB Tethering.",
            )
            .size(12.0)
            .color(p.muted),
        );
        ui.add_space(8.0);

        if state.snapshot.network_interfaces.is_empty() {
            empty_box(
                ui,
                p,
                "Tidak ada alamat IPv4 non-loopback yang aktif. Sambungkan PC ke Wi-Fi, Ethernet, atau USB Tethering lalu klik Segarkan.",
            );
        } else {
            let mut copied_ip: Option<String> = None;
            for iface in &state.snapshot.network_interfaces {
                egui::Frame::NONE
                    .fill(p.inset)
                    .stroke(stroke(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&iface.address)
                                        .monospace()
                                        .size(14.0)
                                        .strong()
                                        .color(p.ink),
                                );
                                ui.label(
                                    RichText::new(format!("{} ({})", iface.name, iface.kind))
                                        .size(11.5)
                                        .color(p.muted),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if secondary_button(ui, "Salin IP", p).clicked() {
                                        copied_ip = Some(iface.address.clone());
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(5.0);
            }
            if let Some(ip) = copied_ip {
                ctx.copy_text(ip.clone());
                state.set_banner(format!("Alamat IP {ip} disalin ke clipboard."), false);
            }
        }
    });

    ui.add_space(10.0);

    section_card(ui, p, |ui| {
        ui.label(
            RichText::new("Port Layanan Gemacast")
                .size(14.5)
                .strong()
                .color(p.ink),
        );
        ui.label(
            RichText::new(
                "Pastikan firewall mengizinkan port LAN di bawah; mode ADB menggunakan port forwarding lokal otomatis.",
            )
            .size(12.0)
            .color(p.muted),
        );
        ui.add_space(8.0);

        let ports = [
            (Ports::CONTROL, "TCP", "Kontrol HTTPS/WSS (LAN & ADB)"),
            (Ports::DISCOVERY, "UDP", "Discovery & Probe LAN"),
            (Ports::AUDIO_UDP, "UDP", "Streaming Audio LAN ke HP"),
            (
                Ports::ADB_AUDIO_TCP,
                "TCP",
                "Streaming Audio ADB (loopback)",
            ),
            (Ports::ADB_DISCOVERY_TCP, "TCP", "Discovery ADB (loopback)"),
        ];

        for (port, proto, desc) in ports {
            egui::Frame::NONE
                .fill(p.inset)
                .stroke(stroke(1.0, p.border))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{port}/{proto}"))
                                .monospace()
                                .size(13.0)
                                .strong()
                                .color(p.ink),
                        );
                        ui.label(RichText::new(desc).size(12.0).color(p.muted));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if state.is_broadcasting {
                                status_chip(ui, "Aktif", p.ok_bg, p.ok_fg, p.ok_border);
                            } else {
                                status_chip(ui, "Siaga", p.info_bg, p.info_fg, p.info_border);
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    });
}

fn render_settings_tab(
    ui: &mut egui::Ui,
    state: &mut UiState,
    p: &Palette,
    actions: &mut Vec<UiAction>,
) {
    // ── Startup & Window Behavior ───────────────────────────────────────────
    section_card(ui, p, |ui| {
        ui.label(
            RichText::new("Preferensi Aplikasi")
                .size(14.5)
                .strong()
                .color(p.ink),
        );
        ui.add_space(6.0);

        let mut startup = state.launch_on_startup;
        if ui
            .checkbox(
                &mut startup,
                RichText::new("Launch on Startup (jalankan otomatis saat login Windows)")
                    .size(13.0)
                    .color(p.ink),
            )
            .changed()
        {
            state.launch_on_startup = startup;
            actions.push(UiAction::SetLaunchOnStartup(startup));
        }

        ui.add_space(4.0);
        let mut minimized = state.start_minimized;
        if ui
            .checkbox(
                &mut minimized,
                RichText::new("Mulai tersembunyi di system tray (Start Minimized)")
                    .size(13.0)
                    .color(p.ink),
            )
            .changed()
        {
            state.start_minimized = minimized;
            actions.push(UiAction::SetStartMinimized(minimized));
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        render_output_routing_controls(ui, state, p, actions, "settings_out");
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "Pada mode Pindah ke Output Virtual, Windows otomatis dipindahkan ke perangkat pilihan (misal VB-CABLE) saat HP streaming agar speaker fisik tetap hening meski volume PC diubah, lalu dikembalikan otomatis saat selesai.",
            )
            .size(11.5)
            .color(p.muted),
        );

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Pembaruan Aplikasi:")
                    .size(13.0)
                    .strong()
                    .color(p.ink),
            );
            match &state.update_state {
                UpdateUiState::Idle => {
                    ui.label(
                        RichText::new(format!("Versi saat ini v{}", env!("CARGO_PKG_VERSION")))
                            .size(12.5)
                            .color(p.muted),
                    );
                }
                UpdateUiState::Checking => {
                    status_chip(ui, "Memeriksa...", p.info_bg, p.info_fg, p.info_border);
                }
                UpdateUiState::UpToDate => {
                    status_chip(ui, "Sudah terbaru", p.ok_bg, p.ok_fg, p.ok_border);
                }
                UpdateUiState::Ready { version, .. } => {
                    status_chip(
                        ui,
                        &format!("Siap v{version}"),
                        p.ok_bg,
                        p.ok_fg,
                        p.ok_border,
                    );
                }
                UpdateUiState::Failed(msg) => {
                    ui.label(
                        RichText::new(format!("Gagal: {msg}"))
                            .size(12.0)
                            .color(p.err_fg),
                    );
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(state.update_state, UpdateUiState::Ready { .. }) {
                    let install_btn = egui::Button::new(
                        RichText::new("Install Update")
                            .size(12.5)
                            .strong()
                            .color(p.accent_ink),
                    )
                    .fill(p.accent)
                    .stroke(stroke(1.2, p.border_strong));
                    if ui.add(install_btn).clicked() {
                        actions.push(UiAction::InstallUpdate);
                    }
                } else if secondary_button(ui, "Cek Pembaruan", p).clicked() {
                    actions.push(UiAction::CheckForUpdates);
                }
            });
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        let config_path = crate::config::config_path();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("File Konfigurasi")
                        .size(12.5)
                        .strong()
                        .color(p.ink),
                );
                ui.label(
                    RichText::new(config_path.display().to_string())
                        .monospace()
                        .size(11.5)
                        .color(p.muted),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if secondary_button(ui, "Buka Folder Config", p).clicked() {
                    actions.push(UiAction::OpenConfigFolder);
                }
            });
        });
    });

    ui.add_space(10.0);

    // ── Trusted Devices ─────────────────────────────────────────────────────
    section_card(ui, p, |ui| {
        ui.label(
            RichText::new("Perangkat Dipercaya (Trusted Devices)")
                .size(14.5)
                .strong()
                .color(p.ink),
        );
        ui.label(
            RichText::new(
                "HP yang sudah pernah disetujui pairing-nya. Menghapus perangkat akan memutus koneksinya dan meminta pairing ulang.",
            )
            .size(12.0)
            .color(p.muted),
        );
        ui.add_space(8.0);

        if state.snapshot.trusted_devices.is_empty() {
            empty_box(
                ui,
                p,
                "Belum ada perangkat dipercaya. Saat HP Android pertama kali terhubung lewat LAN, setujui kode 6 digit untuk menyimpannya di sini.",
            );
        } else {
            for dev in &state.snapshot.trusted_devices {
                egui::Frame::NONE
                    .fill(p.inset)
                    .stroke(stroke(1.0, p.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&dev.device_name)
                                        .size(13.5)
                                        .strong()
                                        .color(p.ink),
                                );
                                ui.label(
                                    RichText::new(&dev.device_id.0)
                                        .monospace()
                                        .size(11.5)
                                        .color(p.muted),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let forget_btn = egui::Button::new(
                                        RichText::new("Hapus").size(12.0).strong().color(p.err_fg),
                                    )
                                    .fill(p.err_bg)
                                    .stroke(stroke(1.0, p.err_border));
                                    if ui.add(forget_btn).clicked() {
                                        actions.push(UiAction::ForgetTrustedDevice(
                                            dev.device_id.clone(),
                                        ));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(5.0);
            }
        }
    });
}

fn section_card(ui: &mut egui::Ui, p: &Palette, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(p.surface)
        .stroke(stroke(1.2, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn empty_box(ui: &mut egui::Ui, p: &Palette, text: &str) {
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(stroke(1.0, p.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(12.5).color(p.muted));
        });
}

fn status_chip(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32, border: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(stroke(1.0, border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.5).strong().color(fg));
        });
}

fn meta_pill(ui: &mut egui::Ui, label: &str, value: &str, p: &Palette) {
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(stroke(1.0, p.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{label}:")).size(11.5).color(p.muted));
                ui.label(RichText::new(value).size(11.5).strong().color(p.ink));
            });
        });
}

fn secondary_button(ui: &mut egui::Ui, text: &str, p: &Palette) -> egui::Response {
    secondary_button_enabled(ui, true, text, p)
}

fn secondary_button_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    text: &str,
    p: &Palette,
) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.5).strong().color(p.ink))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(Vec2::new(0.0, 30.0))
            .fill(p.bg)
            .stroke(stroke(1.2, p.border_strong))
            .corner_radius(CornerRadius::same(5)),
    )
}
