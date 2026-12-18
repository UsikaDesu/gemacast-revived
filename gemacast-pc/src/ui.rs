//! Native Rust desktop audio utility UI rendered with `egui`.
//!
//! Layout inspired by modern desktop audio utilities (Elgato Wave Link,
//! SteelSeries Sonar, Discord): slim left navigation sidebar, elevated surface
//! cards without heavy borders, clean PC status header, and Volume Mixer rows.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, Margin, RichText, Sense, Vec2, pos2,
};
use gemacast_core::control::types::{PhoneTelemetry, SyncedPhoneSettings};
use gemacast_core::domain::types::{AudioSource, DeviceId, TransportType};
use gemacast_core::network::{NetworkProfileCategory, Ports};

use crate::auto_mute::{PcOutputMode, find_preferred_virtual_output};
use crate::events::PanelSnapshot;
use crate::theme::{Theme, card_frame, draw_audio_bars, draw_status_dot, stroke, subtle_divider};

pub use crate::theme::apply_theme;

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
    /// Phone hardware media volume percentage (`0.0..=100.0`), `None` until synced by phone.
    pub media_volume_pct: Option<f32>,
    pub last_media_vol_sent_pct: f32,
    pub last_media_vol_sent_at: Instant,
    pub dragging_media_volume: bool,
    pub pre_mute_media_vol_pct: f32,
    pub match_pc_volume: bool,
    pub exclusive_mode: bool,
    /// Reported by the connected phone: `Some(false)` locks Exclusive Mode on PC.
    pub exclusive_supported: Option<bool>,
    /// Live buffer latency, jitter, and RTT reported by the phone.
    pub telemetry: Option<PhoneTelemetry>,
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
        if let Some(gain_db) = settings.gain_db
            && gain_db.is_finite()
        {
            let clamped = gain_db.clamp(-24.0, 12.0);
            self.gain_db = clamped;
            self.last_gain_sent = clamped;
        }
        if let Some(media_volume) = settings.media_volume
            && media_volume.is_finite()
            && !self.dragging_media_volume
        {
            let pct = (media_volume.clamp(0.0, 1.0) * 100.0).round();
            self.media_volume_pct = Some(pct);
            self.last_media_vol_sent_pct = pct;
            if pct > 0.0 {
                self.pre_mute_media_vol_pct = pct;
            }
        }
        if let Some(match_pc_volume) = settings.match_pc_volume {
            self.match_pc_volume = match_pc_volume;
        }
        if let Some(supported) = settings.exclusive_supported {
            self.exclusive_supported = Some(supported);
            if !supported {
                self.exclusive_mode = false;
            }
        }
        if let Some(exclusive_mode) = settings.exclusive_mode {
            self.exclusive_mode = if self.exclusive_supported == Some(false) {
                false
            } else {
                exclusive_mode
            };
        }
    }

    pub fn transport_label(&self) -> &'static str {
        if self.addr.ip().is_loopback() {
            "ADB"
        } else {
            match self.transport {
                Some(TransportType::Usb) => "USB",
                Some(TransportType::Adb) => "ADB",
                Some(TransportType::Wifi) | None => "Wi-Fi",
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
    ForgetInactiveTrustedDevices,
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

/// Cached QR matrix so the painter draws directly without regenerating every frame.
pub struct CachedQrCode {
    pub payload: String,
    pub width: usize,
    pub modules: Vec<bool>,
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
    pub qr_cache: Option<CachedQrCode>,
    pub public_network_approved: bool,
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
            qr_cache: None,
            public_network_approved: false,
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
                media_volume_pct: None,
                last_media_vol_sent_pct: 50.0,
                last_media_vol_sent_at: Instant::now(),
                dragging_media_volume: false,
                pre_mute_media_vol_pct: 50.0,
                match_pc_volume: false,
                exclusive_mode: false,
                exclusive_supported: None,
                telemetry: None,
            },
        );
    }

    pub fn apply_phone_settings(&mut self, device_id: &DeviceId, settings: SyncedPhoneSettings) {
        if let Some(dev) = self.connected_devices.get_mut(&device_id.0) {
            dev.apply_synced_settings(settings);
        }
    }

    pub fn apply_phone_telemetry(&mut self, device_id: &DeviceId, telemetry: PhoneTelemetry) {
        if let Some(dev) = self.connected_devices.get_mut(&device_id.0) {
            dev.telemetry = Some(telemetry);
        }
    }

    pub fn remove_device(&mut self, device_id: &DeviceId) {
        self.connected_devices.remove(&device_id.0);
    }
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

const BUFFER_PRESETS: &[(&str, &str, &str)] = &[
    (
        "auto",
        "Auto (Adaptif)",
        "Menyesuaikan ukuran buffer secara otomatis mengikuti kondisi jaringan untuk latensi terendah yang tetap stabil (Direkomendasikan).",
    ),
    (
        "wired",
        "Wired (USB/ADB)",
        "Buffer tetap 10 ms. Latensi sangat rendah, khusus untuk koneksi kabel USB Tethering atau USB ADB.",
    ),
    (
        "fast",
        "Fast (Low Latency)",
        "Buffer tetap 30 ms. Latensi sangat rendah, cocok untuk Wi-Fi 5 GHz yang kuat dan stabil.",
    ),
    (
        "balanced",
        "Balanced",
        "Buffer tetap 60 ms. Seimbang antara latensi rendah dan kestabilan untuk kebanyakan jaringan Wi-Fi.",
    ),
    (
        "stable",
        "Stable",
        "Buffer tetap 120 ms. Memberi cadangan ekstra agar audio tidak putus-putus di Wi-Fi 2.4 GHz atau jaringan padat.",
    ),
    (
        "resilient",
        "Resilient",
        "Buffer tetap 200 ms. Kestabilan maksimal untuk sinyal Wi-Fi lemah atau saat streaming dengan layar HP mati.",
    ),
    (
        "nobuffer",
        "No Buffer",
        "Buffer 0 ms (tanpa penahanan). Memutar audio seketika saat paket tiba; sangat sensitif dan hanya cocok untuk koneksi sempurna.",
    ),
];

fn buffer_preset_label(id: &str) -> String {
    for (key, label, _) in BUFFER_PRESETS {
        if *key == id {
            return (*label).to_string();
        }
    }
    id.to_string()
}

fn buffer_preset_description(id: &str) -> &'static str {
    for (key, _, desc) in BUFFER_PRESETS {
        if *key == id {
            return desc;
        }
    }
    "Mengatur ukuran penyangga (jitter buffer) audio di HP untuk menyeimbangkan delay dan kestabilan suara."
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
        AudioSource::Process { name, .. } => name.clone(),
    }
}

fn output_mode_label(mode: PcOutputMode) -> &'static str {
    match mode {
        PcOutputMode::Normal => "Normal (Speaker PC menyala)",
        PcOutputMode::MuteHardware => "Mute Hardware (Mute speaker PC)",
        PcOutputMode::SwitchOutputDevice => "Pindah ke Output Virtual",
    }
}

/// Render the entire desktop utility UI and return any user actions triggered this frame.
pub fn render(ctx: &egui::Context, state: &mut UiState) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let t = Theme::for_mode(state.dark_mode);

    if state.logo_texture.is_none()
        && let Some(img) = crate::tray::load_logo_color_image()
    {
        state.logo_texture =
            Some(ctx.load_texture("gemacast_logo", img, egui::TextureOptions::LINEAR));
    }

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && state.banner.is_some() {
        actions.push(UiAction::DismissBanner);
    }

    // ── Footer Status Bar (bottom full width) ───────────────────────────────
    render_footer_bar(ctx, state, &t);

    // ── Left Navigation Sidebar ─────────────────────────────────────────────
    render_left_sidebar(ctx, state, &t, &mut actions);

    // ── Main Content Canvas ─────────────────────────────────────────────────
    egui::CentralPanel::default()
        .frame(
            egui::Frame::NONE
                .fill(t.bg)
                .inner_margin(Margin::symmetric(20, 18)),
        )
        .show(ctx, |ui| {
            // Dismissible feedback toast banner (sticky above scroll area)
            if let Some((msg, is_error)) = state.banner.clone() {
                render_feedback_banner(ui, &msg, is_error, &t, &mut actions);
                ui.add_space(12.0);
            }

            // Scrollable Canvas (Hero Status Card + Active Tab Body) so small windows
            // (780x540) always keep full comfortable scroll room even when alerts are visible.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    render_hero_card(ui, ctx, state, &t, &mut actions);
                    ui.add_space(14.0);

                    match state.active_tab {
                        ControlTab::DevicesAndAudio => {
                            render_devices_and_audio_tab(ui, state, &t, &mut actions);
                        }
                        ControlTab::NetworkAndPorts => {
                            render_network_tab(ui, ctx, state, &t);
                        }
                        ControlTab::Settings => {
                            render_settings_tab(ui, state, &t, &mut actions);
                        }
                    }
                });
        });

    actions
}

fn render_footer_bar(ctx: &egui::Context, state: &UiState, t: &Theme) {
    egui::TopBottomPanel::bottom("footer_bar")
        .exact_height(30.0)
        .frame(
            egui::Frame::NONE
                .fill(t.sidebar_bg)
                .inner_margin(Margin::symmetric(16, 6))
                .stroke(stroke(1.0, t.border_subtle)),
        )
        .show(ctx, |ui| {
            fluid_single_line_row(
                ui,
                18.0,
                10.0,
                |ui| {
                    let count = state.connected_devices.len();
                    ui.label(
                        RichText::new(format!("Terhubung: {count} HP"))
                            .size(11.5)
                            .strong()
                            .color(if count > 0 { t.ink } else { t.muted }),
                    );
                    let dot_color = if count > 0 { t.emerald } else { t.subtle };
                    draw_status_dot(ui, dot_color, count > 0);
                },
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Menutup jendela (X) menyembunyikan Gemacast ke system tray.",
                            )
                            .size(11.5)
                            .color(t.subtle),
                        )
                        .truncate(),
                    );
                },
            );
        });
}

fn render_left_sidebar(
    ctx: &egui::Context,
    state: &mut UiState,
    t: &Theme,
    actions: &mut Vec<UiAction>,
) {
    egui::SidePanel::left("nav_sidebar")
        .resizable(false)
        .exact_width(196.0)
        .frame(
            egui::Frame::NONE
                .fill(t.sidebar_bg)
                .inner_margin(Margin::symmetric(12, 16))
                .stroke(stroke(1.0, t.border_subtle)),
        )
        .show(ctx, |ui| {
            // ── Top: Brand & Host Identity ──────────────────────────────────
            ui.horizontal(|ui| {
                if let Some(tex) = &state.logo_texture {
                    ui.image((tex.id(), Vec2::splat(28.0)));
                    ui.add_space(4.0);
                }
                let text_w = ui.available_width().max(60.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(text_w, 0.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_max_width(text_w);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add(
                            egui::Label::new(
                                RichText::new("Gemacast PC")
                                    .size(15.0)
                                    .strong()
                                    .color(t.ink),
                            )
                            .truncate(),
                        );
                        let host_meta = format!(
                            "v{} · {}",
                            env!("CARGO_PKG_VERSION"),
                            state.snapshot.streamer_name
                        );
                        ui.add(
                            egui::Label::new(RichText::new(&host_meta).size(11.0).color(t.muted))
                                .truncate(),
                        )
                        .on_hover_text(host_meta);
                    },
                );
            });

            ui.add_space(16.0);
            subtle_divider(ui, t);
            ui.add_space(12.0);

            // ── Middle: Vertical Navigation ─────────────────────────────────
            ui.label(
                RichText::new("NAVIGASI")
                    .size(10.5)
                    .strong()
                    .color(t.subtle),
            );
            ui.add_space(6.0);

            let nav_items = [
                (
                    ControlTab::DevicesAndAudio,
                    "Perangkat & Audio",
                    Some(state.connected_devices.len()),
                ),
                (ControlTab::NetworkAndPorts, "Jaringan & Port", None),
                (ControlTab::Settings, "Pengaturan", None),
            ];

            for (tab, label, badge_count) in nav_items {
                let active = state.active_tab == tab;
                if sidebar_nav_item(ui, label, badge_count, active, t).clicked() {
                    state.active_tab = tab;
                }
                ui.add_space(3.0);
            }

            // ── Bottom: Utilities & Quit ────────────────────────────────────
            ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                // Destructive secondary quit button isolated at the very bottom
                if destructive_sidebar_button(ui, "Keluar Aplikasi", t).clicked() {
                    actions.push(UiAction::QuitApp);
                }

                ui.add_space(8.0);
                subtle_divider(ui, t);
                ui.add_space(8.0);

                if sidebar_utility_button(ui, "Ke Tray", t).clicked() {
                    actions.push(UiAction::HideToTray);
                }
                ui.add_space(4.0);

                let theme_label = if state.dark_mode {
                    "Mode Terang"
                } else {
                    "Mode Gelap"
                };
                if sidebar_utility_button(ui, theme_label, t).clicked() {
                    actions.push(UiAction::ToggleTheme);
                }
                ui.add_space(4.0);

                if sidebar_utility_button(ui, "Segarkan", t).clicked() {
                    actions.push(UiAction::RefreshDiagnostics);
                }
            });
        });
}

fn sidebar_nav_item(
    ui: &mut egui::Ui,
    label: &str,
    badge_count: Option<usize>,
    active: bool,
    t: &Theme,
) -> egui::Response {
    let desired = Vec2::new(ui.available_width(), 36.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());

    if ui.is_rect_visible(rect) {
        let bg = if active {
            t.accent_soft
        } else if response.hovered() {
            t.control_hover
        } else {
            Color32::TRANSPARENT
        };

        let painter = ui.painter();
        if bg != Color32::TRANSPARENT {
            painter.rect_filled(rect, CornerRadius::same(8), bg);
        }

        // Crisp vertical accent pill on the left edge for the active tab
        if active {
            let pill = egui::Rect::from_min_max(
                pos2(rect.left() + 3.0, rect.top() + 8.0),
                pos2(rect.left() + 6.0, rect.bottom() - 8.0),
            );
            painter.rect_filled(pill, CornerRadius::same(2), t.accent);
        }

        let badge_w = if let Some(count) = badge_count {
            let badge_text = count.to_string();
            let badge_color = if count > 0 { t.emerald } else { t.subtle };
            let badge_bg = if count > 0 {
                t.emerald_soft
            } else {
                t.control_bg
            };
            let w = (14.0 + badge_text.len() as f32 * 7.0).max(22.0);
            let badge_rect = egui::Rect::from_center_size(
                pos2(rect.right() - 7.0 - w * 0.5, rect.center().y),
                Vec2::new(w, 18.0),
            );
            painter.rect_filled(badge_rect, CornerRadius::same(9), badge_bg);
            painter.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_text,
                egui::FontId::proportional(11.0),
                badge_color,
            );
            w + 14.0
        } else {
            10.0
        };

        let text_color = if active || response.hovered() {
            t.ink
        } else {
            t.muted
        };
        let label_rect = egui::Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.top()),
            pos2(
                (rect.right() - badge_w).max(rect.left() + 32.0),
                rect.bottom(),
            ),
        );
        let mut label_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(label_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        label_ui
            .add(egui::Label::new(RichText::new(label).size(13.0).color(text_color)).truncate());
    }

    response
}

fn sidebar_utility_button(ui: &mut egui::Ui, text: &str, t: &Theme) -> egui::Response {
    ui.add_sized(
        Vec2::new(ui.available_width(), 30.0),
        egui::Button::new(RichText::new(text).size(12.5).color(t.muted))
            .wrap_mode(egui::TextWrapMode::Extend)
            .fill(t.control_bg)
            .stroke(stroke(1.0, Color32::TRANSPARENT))
            .corner_radius(CornerRadius::same(8)),
    )
}

fn destructive_sidebar_button(ui: &mut egui::Ui, text: &str, t: &Theme) -> egui::Response {
    ui.add_sized(
        Vec2::new(ui.available_width(), 32.0),
        egui::Button::new(RichText::new(text).size(12.5).strong().color(t.danger))
            .wrap_mode(egui::TextWrapMode::Extend)
            .fill(t.danger_soft)
            .stroke(stroke(1.0, Color32::TRANSPARENT))
            .corner_radius(CornerRadius::same(8)),
    )
}

fn render_feedback_banner(
    ui: &mut egui::Ui,
    msg: &str,
    is_error: bool,
    t: &Theme,
    actions: &mut Vec<UiAction>,
) {
    let (bg, fg) = if is_error {
        (t.danger_soft, t.danger)
    } else {
        (t.emerald_soft, t.emerald)
    };
    egui::Frame::NONE
        .fill(bg)
        .stroke(stroke(1.0, t.border_subtle))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            fluid_wrapping_row(
                ui,
                8.0,
                |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Tutup").size(11.5).color(t.muted))
                                .wrap_mode(egui::TextWrapMode::Extend)
                                .fill(Color32::TRANSPARENT)
                                .stroke(stroke(0.0, Color32::TRANSPARENT)),
                        )
                        .clicked()
                    {
                        actions.push(UiAction::DismissBanner);
                    }
                },
                |ui| {
                    ui.horizontal_top(|ui| {
                        ui.add_space(0.0);
                        draw_status_dot(ui, fg, false);
                        let msg_w = ui.available_width().max(80.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(msg_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_max_width(msg_w);
                                ui.add(
                                    egui::Label::new(RichText::new(msg).color(t.ink).size(12.5))
                                        .wrap(),
                                );
                            },
                        );
                    });
                },
            );
        });
}

fn render_hero_card(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut UiState,
    t: &Theme,
    actions: &mut Vec<UiAction>,
) {
    card_frame(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let card_inner_w = ui.available_width();

        // ── Row 1: Glowing Status Header + Primary Action Button ────────────
        let amber = Color32::from_rgb(0xF5, 0x9E, 0x0B);
        let amber_soft = Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 30);
        let is_public_net = state.snapshot.network_profile.is_public();

        fluid_single_line_row(
            ui,
            34.0,
            10.0,
            |ui| {
                let toggle_label = if state.is_broadcasting {
                    "Hentikan Siaran"
                } else {
                    "Mulai Siaran"
                };
                if primary_accent_button(ui, toggle_label, t).clicked() {
                    actions.push(UiAction::ToggleBroadcast);
                }
            },
            |ui| {
                if state.is_broadcasting {
                    draw_status_dot(ui, t.emerald, true);
                    ui.label(
                        RichText::new("Siaran Aktif")
                            .size(12.5)
                            .strong()
                            .color(t.emerald),
                    );
                } else if is_public_net && !state.public_network_approved {
                    draw_status_dot(ui, amber, true);
                    ui.label(
                        RichText::new("Dijeda (Jaringan Publik)")
                            .size(12.5)
                            .strong()
                            .color(amber),
                    );
                } else {
                    draw_status_dot(ui, t.danger, false);
                    ui.label(
                        RichText::new("Siaran Berhenti")
                            .size(12.5)
                            .strong()
                            .color(t.danger),
                    );
                }

                if let Some(ref switched_name) =
                    state.snapshot.output_routing_status.switched_to_device_name
                {
                    ui.label(RichText::new("·").color(t.subtle));
                    draw_status_dot(ui, t.emerald, false);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Output -> {switched_name}"))
                                .size(12.0)
                                .color(t.emerald),
                        )
                        .truncate(),
                    )
                    .on_hover_text(format!("Output Windows aktif dialihkan ke: {switched_name}"));
                } else if state.snapshot.output_routing_status.muted_by_app {
                    ui.label(RichText::new("·").color(t.subtle));
                    draw_status_dot(ui, t.info, false);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Speaker PC Di-mute").size(12.0).color(t.info),
                        )
                        .truncate(),
                    );
                }
            },
        );

        ui.add_space(6.0);

        // ── Row 2: Title + Clean Inline Metadata ────────────────────────────
        let headline = if state.is_broadcasting {
            "Siap menerima koneksi Android (Wi-Fi, USB, ADB)"
        } else if is_public_net && !state.public_network_approved {
            "Siaran dijeda otomatis karena jaringan bertipe Publik"
        } else {
            "Siaran dihentikan, perangkat tidak dapat terhubung"
        };
        ui.add(egui::Label::new(RichText::new(headline).size(16.0).strong().color(t.ink)).wrap());

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.horizontal(|ui| {
                let vol_text = state
                    .snapshot
                    .pc_output_volume
                    .map(|v| format!("{}%", (v * 100.0).round() as i32))
                    .unwrap_or_else(|| "Tidak terbaca".to_string());
                ui.label(RichText::new("Volume PC:").size(12.0).color(t.muted));
                ui.label(RichText::new(vol_text).size(12.0).strong().color(t.ink));
            });

            let mut copied_fp = false;
            ui.horizontal(|ui| {
                let fp = &state.snapshot.pc_certificate_fingerprint;
                let short_fp = if fp.is_empty() {
                    "Menyiapkan...".to_string()
                } else {
                    format!("{}...", &fp[..fp.len().min(12)])
                };
                ui.label(RichText::new("·").size(12.0).color(t.subtle));
                ui.label(RichText::new("Fingerprint:").size(12.0).color(t.muted));
                ui.label(RichText::new(short_fp).monospace().size(12.0).color(t.ink));

                if !fp.is_empty()
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Salin").size(11.5).color(t.ink))
                                .wrap_mode(egui::TextWrapMode::Extend)
                                .min_size(Vec2::new(0.0, 22.0))
                                .fill(t.control_bg)
                                .stroke(stroke(1.0, t.border_control))
                                .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                {
                    ctx.copy_text(fp.clone());
                    copied_fp = true;
                }
            });

            let profile = &state.snapshot.network_profile;
            if profile.category != NetworkProfileCategory::Unknown {
                let net_suffix = profile
                    .name
                    .as_deref()
                    .filter(|n| !n.is_empty())
                    .map(|n| format!(" ({n})"))
                    .unwrap_or_default();
                let (pill_text, pill_bg, pill_fg, pill_tip) = match profile.category {
                    NetworkProfileCategory::Private => (
                        format!("Jaringan Pribadi{net_suffix}"),
                        t.emerald_soft,
                        t.emerald,
                        "Profil jaringan Windows bertipe Private (aman untuk streaming LAN).",
                    ),
                    NetworkProfileCategory::Domain => (
                        format!("Jaringan Domain{net_suffix}"),
                        t.info_soft,
                        t.info,
                        "Profil jaringan Windows bertipe Domain.",
                    ),
                    NetworkProfileCategory::Public => (
                        format!("Jaringan Publik{net_suffix}"),
                        amber_soft,
                        amber,
                        "Profil jaringan Windows bertipe Public. Audio UDP di Wi-Fi tidak terenkripsi; siaran hanya menyala atas izin manual kamu.",
                    ),
                    NetworkProfileCategory::Unknown => unreachable!(),
                };
                let max_pill_w = (card_inner_w - 24.0).clamp(120.0, 260.0);
                let full_tip = format!("{pill_text}\n{pill_tip}");
                egui::Frame::NONE
                    .fill(pill_bg)
                    .stroke(stroke(
                        1.0,
                        Color32::from_rgba_unmultiplied(pill_fg.r(), pill_fg.g(), pill_fg.b(), 70),
                    ))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 3))
                    .show(ui, |ui| {
                        ui.set_max_width(max_pill_w);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&pill_text)
                                    .size(11.0)
                                    .strong()
                                    .color(pill_fg),
                            )
                            .truncate(),
                        );
                    })
                    .response
                    .on_hover_text(full_tip);
            }

            if copied_fp {
                state.set_banner("Fingerprint sertifikat PC disalin.", false);
            }
        });

        if is_public_net {
            ui.add_space(10.0);
            let net_name = state
                .snapshot
                .network_profile
                .name
                .as_deref()
                .unwrap_or("Wi-Fi Publik");
            let warning_text = if state.is_broadcasting {
                format!(
                    "Siaran Wi-Fi LAN berjalan atas izin manual di jaringan Publik ({net_name}). Audio UDP di Wi-Fi tidak terenkripsi."
                )
            } else {
                format!(
                    "Jaringan Publik terdeteksi ({net_name}). Siaran Wi-Fi LAN dijeda otomatis; USB ADB tetap aktif & aman, atau ubah profil Wi-Fi rumah ke Private di Windows Settings."
                )
            };
            egui::Frame::NONE
                .fill(amber_soft)
                .stroke(stroke(
                    1.0,
                    Color32::from_rgba_unmultiplied(amber.r(), amber.g(), amber.b(), 95),
                ))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if state.is_broadcasting {
                        ui.add(
                            egui::Label::new(RichText::new(warning_text).size(11.5).color(t.ink))
                                .wrap(),
                        );
                    } else {
                        fluid_wrapping_row(
                            ui,
                            10.0,
                            |ui| {
                                if secondary_button(ui, "Izinkan & Mulai", t).clicked() {
                                    actions.push(UiAction::ToggleBroadcast);
                                }
                            },
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(warning_text).size(11.5).color(t.ink),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                    }
                });
        }

        // ── Row 3: Full-Width Aligned Audio Output Controls ─────────────────
        ui.add_space(12.0);
        subtle_divider(ui, t);
        ui.add_space(10.0);
        render_output_routing_controls(ui, state, t, actions, "hero_out");
    });
}

fn render_output_routing_controls(
    ui: &mut egui::Ui,
    state: &mut UiState,
    t: &Theme,
    actions: &mut Vec<UiAction>,
    id_prefix: &str,
) {
    let devices = state.snapshot.output_devices.clone();
    let virtual_dev = find_preferred_virtual_output(&devices).cloned();
    let mut next_mode = state.pc_output_mode;
    let mut mode_changed = false;

    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Output PC saat streaming")
                .size(12.5)
                .color(t.muted),
        );
        let current_mode_label = output_mode_label(state.pc_output_mode);
        bounded_combobox(
            ui,
            format!("{id_prefix}_mode"),
            current_mode_label,
            228.0,
            Some(current_mode_label),
            |ui| {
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
            },
        );

        if virtual_dev.is_some() {
            ui.horizontal(|ui| {
                draw_status_dot(ui, t.emerald, false);
                ui.label(
                    RichText::new("Output Virtual Siap")
                        .size(12.0)
                        .strong()
                        .color(t.emerald),
                );
            });
        } else if cfg!(target_os = "windows") {
            let btn_label = if state.installing_vbcable {
                "Memasang VB-CABLE..."
            } else {
                "Pasang Output Virtual (VB-CABLE)"
            };
            if secondary_button_enabled(ui, !state.installing_vbcable, btn_label, t).clicked() {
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
        ui.add_space(8.0);
        let selected_name = next_target
            .as_deref()
            .and_then(|id| devices.iter().find(|d| d.id == id))
            .map(|d| d.name.clone())
            .unwrap_or_else(|| "Pilih perangkat output target...".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Output target").size(12.5).color(t.muted));
            bounded_combobox(
                ui,
                format!("{id_prefix}_target"),
                selected_name.clone(),
                290.0,
                Some(&selected_name),
                |ui| {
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
                },
            );

            if cfg!(target_os = "windows")
                && virtual_dev.is_none()
                && secondary_button(ui, "Situs VB-CABLE", t).clicked()
            {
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
    t: &Theme,
    actions: &mut Vec<UiAction>,
) {
    let visible_processes =
        visible_audio_processes(&state.snapshot.processes, state.show_all_processes);

    // ── Section 1: Connected Phones ─────────────────────────────────────────
    section_card(ui, t, |ui| {
        ui.label(
            RichText::new("HP Terhubung (Live)")
                .size(15.0)
                .strong()
                .color(t.ink),
        );
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Ubah sumber audio, bitrate, buffer, gain, atau putuskan koneksi langsung dari PC (sinkron real time).",
                )
                .size(12.0)
                .color(t.muted),
            )
            .wrap(),
        );
        ui.add_space(12.0);

        if state.connected_devices.is_empty() {
            let ips: Vec<String> = state
                .snapshot
                .network_interfaces
                .iter()
                .map(|i| i.address.clone())
                .collect();
            let qr_payload = build_qr_connect_payload(&state.snapshot.streamer_name, &ips);
            render_connected_empty_state(ui, t, qr_payload.as_deref(), &mut state.qr_cache);
        } else {
            let processes = visible_processes.clone();
            let device_keys: Vec<String> = state.connected_devices.keys().cloned().collect();

            for key in device_keys {
                let Some(dev) = state.connected_devices.get_mut(&key) else {
                    continue;
                };
                egui::Frame::NONE
                    .fill(t.sidebar_bg)
                    .stroke(stroke(1.0, t.border_control))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let dev_name = dev.name.clone();
                        let transport_label = dev.transport_label();
                        let ip_str = dev.addr.ip().to_string();
                        let dev_id = dev.device_id.clone();

                        fluid_single_line_row(
                            ui,
                            28.0,
                            10.0,
                            |ui| {
                                let kick = egui::Button::new(
                                    RichText::new("Putuskan")
                                        .size(12.0)
                                        .strong()
                                        .color(t.danger),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend)
                                .min_size(Vec2::new(0.0, 28.0))
                                .fill(t.danger_soft)
                                .stroke(stroke(
                                    1.0,
                                    Color32::from_rgba_unmultiplied(
                                        t.danger.r(),
                                        t.danger.g(),
                                        t.danger.b(),
                                        95,
                                    ),
                                ))
                                .corner_radius(CornerRadius::same(7));
                                if ui.add(kick).clicked() {
                                    actions.push(UiAction::KickDevice(dev_id.clone()));
                                }
                            },
                            |ui| {
                                draw_status_dot(ui, t.emerald, true);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&dev_name).size(14.0).strong().color(t.ink),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&dev_name);
                                subtle_pill(ui, transport_label, t.info_soft, t.info);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&ip_str)
                                            .monospace()
                                            .size(11.5)
                                            .color(t.muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&ip_str);
                            },
                        );

                        ui.add_space(8.0);
                        render_phone_telemetry_strip(ui, dev.telemetry, t);

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
                            let mut next_source: Option<AudioSource> = None;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("Sumber Audio").size(12.0).color(t.muted));
                                let current_source_label = source_label(&dev.selected_source);
                                bounded_combobox(
                                    ui,
                                    format!("src_{}", dev.device_id.0),
                                    current_source_label.clone(),
                                    230.0,
                                    Some(&current_source_label),
                                    |ui| {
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
                                                format!("{} (Audio)", proc_info.name)
                                            } else {
                                                proc_info.name.clone()
                                            };
                                            if ui
                                                .selectable_label(selected, tag)
                                                .on_hover_text(format!("PID {}", proc_info.pid))
                                                .clicked()
                                                && !selected
                                            {
                                                next_source = Some(candidate);
                                            }
                                        }
                                    },
                                );
                            });

                            if let Some(new_src) = next_source {
                                dev.selected_source = new_src.clone();
                                actions.push(UiAction::ChangeDeviceSource {
                                    device_id: dev.device_id.clone(),
                                    source: new_src,
                                });
                            }

                            let mut next_bitrate: Option<Option<i32>> = None;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("Bitrate").size(12.0).color(t.muted));
                                let br_label = bitrate_label(dev.selected_bitrate);
                                bounded_combobox(
                                    ui,
                                    format!("br_{}", dev.device_id.0),
                                    br_label.clone(),
                                    155.0,
                                    Some(&br_label),
                                    |ui| {
                                        for (preset, label) in BITRATE_PRESETS {
                                            let selected = dev.selected_bitrate == *preset;
                                            if ui.selectable_label(selected, *label).clicked()
                                                && !selected
                                            {
                                                next_bitrate = Some(*preset);
                                            }
                                        }
                                    },
                                );
                            });

                            if let Some(new_br) = next_bitrate {
                                dev.selected_bitrate = new_br;
                                actions.push(UiAction::ChangeDeviceBitrate {
                                    device_id: dev.device_id.clone(),
                                    bitrate: new_br,
                                });
                            }
                        });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 6.0);
                            let mut next_preset: Option<String> = None;
                            let current_preset_desc = buffer_preset_description(&dev.buffer_preset);
                            let buf_tip = format!(
                                "{}\n\nArahkan kursor ke tiap opsi di dalam daftar untuk melihat fungsinya.",
                                current_preset_desc
                            );
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("Buffer Preset").size(12.0).color(t.muted))
                                    .on_hover_text(
                                        "Buffer menahan audio sejenak sebelum diputar agar suara tidak putus-putus.\nBuffer lebih besar = lebih stabil, namun delay sedikit lebih tinggi.",
                                    );
                                bounded_combobox(
                                    ui,
                                    format!("buf_{}", dev.device_id.0),
                                    buffer_preset_label(&dev.buffer_preset),
                                    155.0,
                                    Some(&buf_tip),
                                    |ui| {
                                        for (key, label, desc) in BUFFER_PRESETS {
                                            let selected = dev.buffer_preset == *key;
                                            if ui
                                                .selectable_label(selected, *label)
                                                .on_hover_text(*desc)
                                                .clicked()
                                                && !selected
                                            {
                                                next_preset = Some((*key).to_string());
                                            }
                                        }
                                    },
                                );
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

                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("Gain").size(12.0).color(t.muted));
                                ui.spacing_mut().slider_width =
                                    (ui.available_width() - 120.0).clamp(100.0, 155.0);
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
                        });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                            let slider_w = (ui.available_width() - 190.0).clamp(110.0, 180.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new("Volume HP").size(12.0).color(t.muted))
                                    .on_hover_text(
                                        "Mengatur volume media perangkat Android secara langsung (sinkron dua arah dengan tombol volume fisik HP).",
                                    );
                                ui.spacing_mut().slider_width = slider_w;
                                if let Some(mut vol_pct) = dev.media_volume_pct {
                                    let vol_resp = ui
                                        .add(
                                            egui::Slider::new(&mut vol_pct, 0.0..=100.0)
                                                .step_by(1.0)
                                                .fixed_decimals(0)
                                                .suffix("%"),
                                        )
                                        .on_hover_text(
                                            "Geser untuk mengatur volume media HP Android (0%–100%).",
                                        );
                                    dev.dragging_media_volume = vol_resp.dragged();
                                    dev.media_volume_pct = Some(vol_pct);
                                    if vol_pct > 0.0 {
                                        dev.pre_mute_media_vol_pct = vol_pct;
                                    }

                                    let vol_diff =
                                        (vol_pct - dev.last_media_vol_sent_pct).abs() >= 0.5;
                                    let should_flush_vol = vol_diff
                                        && (vol_resp.drag_stopped()
                                            || !vol_resp.dragged()
                                            || dev.last_media_vol_sent_at.elapsed()
                                                >= Duration::from_millis(60));
                                    if should_flush_vol {
                                        dev.last_media_vol_sent_pct = vol_pct;
                                        dev.last_media_vol_sent_at = Instant::now();
                                        actions.push(UiAction::SyncPhoneSettings {
                                            device_id: dev.device_id.clone(),
                                            settings: SyncedPhoneSettings {
                                                media_volume: Some(
                                                    (vol_pct / 100.0).clamp(0.0, 1.0),
                                                ),
                                                ..Default::default()
                                            },
                                        });
                                    }
                                } else {
                                    dev.dragging_media_volume = false;
                                    let mut placeholder = 0.0_f32;
                                    ui.add_enabled(
                                        false,
                                        egui::Slider::new(&mut placeholder, 0.0..=100.0)
                                            .fixed_decimals(0)
                                            .suffix("%"),
                                    )
                                    .on_disabled_hover_text(
                                        "Menunggu sinkronisasi volume media dari HP (butuh aplikasi Android versi terbaru).",
                                    );
                                }
                            });

                            if let Some(vol_pct) = dev.media_volume_pct {
                                let is_muted = vol_pct <= 0.0;
                                let mute_label = if is_muted { "Nyalakan" } else { "Bisu" };
                                if secondary_button(ui, mute_label, t)
                                    .on_hover_text(if is_muted {
                                        "Kembalikan volume media HP ke tingkat sebelumnya."
                                    } else {
                                        "Bisukan volume media HP ke 0%."
                                    })
                                    .clicked()
                                {
                                    let next_pct = if is_muted {
                                        dev.pre_mute_media_vol_pct.clamp(10.0, 100.0)
                                    } else {
                                        dev.pre_mute_media_vol_pct = vol_pct;
                                        0.0
                                    };
                                    dev.media_volume_pct = Some(next_pct);
                                    dev.last_media_vol_sent_pct = next_pct;
                                    dev.last_media_vol_sent_at = Instant::now();
                                    dev.dragging_media_volume = false;
                                    actions.push(UiAction::SyncPhoneSettings {
                                        device_id: dev.device_id.clone(),
                                        settings: SyncedPhoneSettings {
                                            media_volume: Some((next_pct / 100.0).clamp(0.0, 1.0)),
                                            ..Default::default()
                                        },
                                    });
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
                            if ui
                                .checkbox(
                                    &mut dev.match_pc_volume,
                                    RichText::new("Match Volume With PC")
                                        .size(12.0)
                                        .color(t.ink),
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

                            let exclusive_locked = dev.exclusive_supported == Some(false);
                            if exclusive_locked {
                                dev.exclusive_mode = false;
                            }
                            let mut exclusive_checked = !exclusive_locked && dev.exclusive_mode;
                            let exclusive_label = RichText::new("Exclusive Mode (Android)")
                                .size(12.0)
                                .color(if exclusive_locked { t.subtle } else { t.ink });
                            let exclusive_resp = ui
                                .add_enabled(
                                    !exclusive_locked,
                                    egui::Checkbox::new(&mut exclusive_checked, exclusive_label),
                                )
                                .on_disabled_hover_text(
                                    "HP ini tidak mendukung Exclusive Mode (mode audio eksklusif tidak tersedia pada perangkat ini).",
                                )
                                .on_hover_text(
                                    "Gunakan mode audio eksklusif latensi rendah pada perangkat Android yang mendukung.",
                                );
                            if !exclusive_locked && exclusive_resp.changed() {
                                dev.exclusive_mode = exclusive_checked;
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
                ui.add_space(8.0);
            }
        }
    });

    ui.add_space(14.0);

    // ── Section 2: Capturable PC Audio Processes (Volume Mixer aligned) ─────
    section_card(ui, t, |ui| {
        if ui.available_width() >= 470.0 {
            fluid_wrapping_row(
                ui,
                10.0,
                |ui| {
                    if secondary_button(ui, "Segarkan Daftar", t).clicked() {
                        actions.push(UiAction::RefreshDiagnostics);
                    }
                    ui.add_space(6.0);
                    ui.checkbox(
                        &mut state.show_all_processes,
                        RichText::new("Semua proses").size(12.0).color(t.muted),
                    );
                },
                |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Aplikasi Audio di Volume Mixer")
                                .size(15.0)
                                .strong()
                                .color(t.ink),
                        )
                        .wrap(),
                    );
                },
            );
        } else {
            ui.add(
                egui::Label::new(
                    RichText::new("Aplikasi Audio di Volume Mixer")
                        .size(15.0)
                        .strong()
                        .color(t.ink),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut state.show_all_processes,
                    RichText::new("Semua proses").size(12.0).color(t.muted),
                );
                if secondary_button(ui, "Segarkan Daftar", t).clicked() {
                    actions.push(UiAction::RefreshDiagnostics);
                }
            });
        }

        ui.add_space(4.0);
        let subtitle = if state.show_all_processes {
            "Menampilkan semua proses PC (arahkan kursor ke item untuk melihat PID)."
        } else {
            "Selaras dengan Windows Volume Mixer: hanya aplikasi dengan sesi audio aktif."
        };
        ui.add(egui::Label::new(RichText::new(subtitle).size(12.0).color(t.muted)).wrap());

        ui.add_space(12.0);
        if visible_processes.is_empty() {
            empty_box(
                ui,
                t,
                "Belum ada aplikasi dengan sesi audio aktif di Volume Mixer. Putar audio di aplikasi (misal Chrome, Spotify, atau game) agar muncul di sini.",
            );
        } else {
            for proc_info in &visible_processes {
                render_mixer_process_row(
                    ui,
                    &proc_info.name,
                    proc_info.pid,
                    proc_info.has_audio_session,
                    t,
                );
                ui.add_space(6.0);
            }
        }
    });
}

fn percent_encode_query_value(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Build the `gemacast://connect` QR payload encoding prioritized PC IPv4 addresses and host name.
pub fn build_qr_connect_payload(streamer_name: &str, ips: &[String]) -> Option<String> {
    let mut unique_ips: Vec<&str> = Vec::new();
    for ip in ips {
        let trimmed = ip.trim();
        if !trimmed.is_empty() && !unique_ips.contains(&trimmed) {
            unique_ips.push(trimmed);
            if unique_ips.len() >= 6 {
                break;
            }
        }
    }
    if unique_ips.is_empty() {
        return None;
    }

    let ips_param = unique_ips.join(",");
    let name_trimmed = streamer_name.trim();
    if name_trimmed.is_empty() {
        Some(format!("gemacast://connect?ips={ips_param}"))
    } else {
        let encoded_name = percent_encode_query_value(name_trimmed);
        Some(format!(
            "gemacast://connect?ips={ips_param}&name={encoded_name}"
        ))
    }
}

fn ensure_qr_cache<'a>(
    cache: &'a mut Option<CachedQrCode>,
    payload: &str,
) -> Option<&'a CachedQrCode> {
    let needs_rebuild = cache.as_ref().is_none_or(|entry| entry.payload != payload);
    if needs_rebuild {
        let code =
            qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::L)
                .ok()?;
        let width = code.width();
        let modules = code
            .to_colors()
            .into_iter()
            .map(|c| matches!(c, qrcode::Color::Dark))
            .collect();
        *cache = Some(CachedQrCode {
            payload: payload.to_string(),
            width,
            modules,
        });
    }
    cache.as_ref()
}

fn render_qr_code_widget(
    ui: &mut egui::Ui,
    cache: &mut Option<CachedQrCode>,
    payload: &str,
    box_size: f32,
) {
    let Some(qr) = ensure_qr_cache(cache, payload) else {
        return;
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        // High-contrast white quiet zone for instant camera recognition even in dark mode.
        painter.rect_filled(rect, CornerRadius::same(10), Color32::WHITE);
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            stroke(1.0, Color32::from_rgba_unmultiplied(15, 23, 42, 42)),
            egui::StrokeKind::Inside,
        );

        let quiet_zone = 14.0_f32;
        let inner_size = (box_size - quiet_zone * 2.0).max(16.0);
        let module_px = inner_size / (qr.width as f32);
        let origin_x = rect.left() + quiet_zone;
        let origin_y = rect.top() + quiet_zone;
        let dark = Color32::from_rgb(0x11, 0x12, 0x15);

        for row in 0..qr.width {
            for col in 0..qr.width {
                if qr.modules[row * qr.width + col] {
                    let x0 = origin_x + (col as f32) * module_px;
                    let y0 = origin_y + (row as f32) * module_px;
                    let x1 = origin_x + ((col + 1) as f32) * module_px;
                    let y1 = origin_y + ((row + 1) as f32) * module_px;
                    // Expand slightly (0.25px) to avoid hairline subpixel seams between adjacent dark modules.
                    let cell = egui::Rect::from_min_max(pos2(x0, y0), pos2(x1 + 0.25, y1 + 0.25));
                    painter.rect_filled(cell, 0.0, dark);
                }
            }
        }
    }
    response.on_hover_text(format!("Scan dari Gemacast Android\n{payload}"));
}

fn render_connected_empty_state(
    ui: &mut egui::Ui,
    t: &Theme,
    qr_payload: Option<&str>,
    qr_cache: &mut Option<CachedQrCode>,
) {
    egui::Frame::NONE
        .fill(t.sidebar_bg)
        .stroke(stroke(1.0, t.border_control))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(payload) = qr_payload {
                let side_by_side = ui.available_width() >= 520.0;
                if side_by_side {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(138.0, 0.0),
                            Layout::top_down(Align::Center),
                            |ui| {
                                render_qr_code_widget(ui, qr_cache, payload, 134.0);
                                ui.add_space(6.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Scan QR di Android")
                                            .size(11.5)
                                            .strong()
                                            .color(t.muted),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.add_space(16.0);
                        let right_w = ui.available_width().max(180.0);
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, 0.0),
                            Layout::top_down(Align::LEFT),
                            |ui| {
                                ui.set_max_width(right_w);
                                draw_pc_to_phone_illustration(ui, t);
                                ui.add_space(8.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new("Belum ada HP yang terhubung")
                                            .size(14.0)
                                            .strong()
                                            .color(t.ink),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(3.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            "Buka aplikasi Gemacast di Android, ketuk Scan QR untuk langsung terhubung, atau pilih PC ini dari daftar otomatis.",
                                        )
                                        .size(12.0)
                                        .color(t.muted),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(10.0);
                                ui.horizontal_wrapped(|ui| {
                                    subtle_pill(ui, "1. Scan QR / Wi-Fi LAN", t.card_bg, t.muted);
                                    subtle_pill(ui, "2. USB Tethering", t.card_bg, t.muted);
                                    subtle_pill(ui, "3. USB ADB", t.card_bg, t.muted);
                                });
                            },
                        );
                    });
                } else {
                    ui.vertical_centered(|ui| {
                        render_qr_code_widget(ui, qr_cache, payload, 134.0);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Scan QR di Android")
                                .size(11.5)
                                .strong()
                                .color(t.muted),
                        );
                        ui.add_space(10.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new("Belum ada HP yang terhubung")
                                    .size(14.0)
                                    .strong()
                                    .color(t.ink),
                            )
                            .wrap(),
                        );
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "Buka aplikasi Gemacast di Android, ketuk Scan QR untuk langsung terhubung, atau pilih PC ini dari daftar otomatis.",
                                )
                                .size(12.0)
                                .color(t.muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);
                    });
                    ui.horizontal_wrapped(|ui| {
                        subtle_pill(ui, "1. Scan QR / Wi-Fi LAN", t.card_bg, t.muted);
                        subtle_pill(ui, "2. USB Tethering", t.card_bg, t.muted);
                        subtle_pill(ui, "3. USB ADB", t.card_bg, t.muted);
                    });
                }
            } else {
                ui.vertical_centered(|ui| {
                    draw_pc_to_phone_illustration(ui, t);
                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new("Belum ada HP yang terhubung")
                                .size(14.0)
                                .strong()
                                .color(t.ink),
                        )
                        .wrap(),
                    );
                    ui.add_space(3.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Buka aplikasi Gemacast di Android lalu pilih PC ini untuk mulai mengalirkan audio.",
                            )
                            .size(12.0)
                            .color(t.muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                });
                ui.horizontal_wrapped(|ui| {
                    subtle_pill(ui, "1. Wi-Fi LAN", t.card_bg, t.muted);
                    subtle_pill(ui, "2. USB Tethering", t.card_bg, t.muted);
                    subtle_pill(ui, "3. USB ADB", t.card_bg, t.muted);
                });
            }
        });
}

/// Draw a crisp vector PC monitor -> audio waves -> Smartphone illustration via `ui.painter()`.
fn draw_pc_to_phone_illustration(ui: &mut egui::Ui, t: &Theme) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(152.0, 52.0), Sense::hover());
    let p = ui.painter();
    let cy = rect.center().y;

    // Monitor (left)
    let mon_screen =
        egui::Rect::from_min_size(pos2(rect.left() + 6.0, cy - 18.0), Vec2::new(42.0, 27.0));
    p.rect_stroke(
        mon_screen,
        CornerRadius::same(4),
        stroke(1.6, t.muted),
        egui::StrokeKind::Middle,
    );
    // Monitor stand
    p.line_segment(
        [
            pos2(mon_screen.center().x, mon_screen.bottom()),
            pos2(mon_screen.center().x, mon_screen.bottom() + 6.0),
        ],
        stroke(1.6, t.muted),
    );
    p.line_segment(
        [
            pos2(mon_screen.center().x - 10.0, mon_screen.bottom() + 6.0),
            pos2(mon_screen.center().x + 10.0, mon_screen.bottom() + 6.0),
        ],
        stroke(1.6, t.muted),
    );

    // Waveform / signal dots in center
    let wave_x0 = mon_screen.right() + 12.0;
    let bar_heights = [5.0, 12.0, 18.0, 11.0, 6.0];
    for (idx, h) in bar_heights.iter().enumerate() {
        let x = wave_x0 + idx as f32 * 8.0;
        let color = if idx == 2 { t.accent } else { t.subtle };
        p.line_segment(
            [pos2(x, cy - h * 0.5), pos2(x, cy + h * 0.5)],
            stroke(2.2, color),
        );
    }

    // Smartphone (right)
    let phone =
        egui::Rect::from_min_size(pos2(rect.right() - 32.0, cy - 19.0), Vec2::new(24.0, 38.0));
    p.rect_stroke(
        phone,
        CornerRadius::same(5),
        stroke(1.6, t.accent),
        egui::StrokeKind::Middle,
    );
    // Top speaker notch & bottom home indicator
    p.line_segment(
        [
            pos2(phone.center().x - 4.0, phone.top() + 4.0),
            pos2(phone.center().x + 4.0, phone.top() + 4.0),
        ],
        stroke(1.3, t.subtle),
    );
    p.line_segment(
        [
            pos2(phone.center().x - 4.5, phone.bottom() - 4.0),
            pos2(phone.center().x + 4.5, phone.bottom() - 4.0),
        ],
        stroke(1.3, t.subtle),
    );
}

fn render_mixer_process_row(
    ui: &mut egui::Ui,
    name: &str,
    pid: u32,
    has_audio_session: bool,
    t: &Theme,
) {
    let desired = Vec2::new(ui.available_width(), 40.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());

    if ui.is_rect_visible(rect) {
        let bg = if response.hovered() {
            t.control_hover
        } else {
            t.control_bg
        };
        ui.painter().rect_filled(rect, CornerRadius::same(8), bg);

        let inner_rect = rect.shrink2(Vec2::new(14.0, 0.0));
        let mut child_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner_rect)
                .layout(Layout::right_to_left(Align::Center)),
        );

        // Right-aligned modern audio activity indicator allocated first so long process names never clip it
        if has_audio_session {
            child_ui.label(
                RichText::new("Audio Aktif")
                    .size(11.5)
                    .strong()
                    .color(t.emerald),
            );
            child_ui.add_space(6.0);
            draw_audio_bars(&mut child_ui, t.emerald, true);
        } else {
            child_ui.label(RichText::new("Tanpa Audio").size(11.5).color(t.subtle));
            child_ui.add_space(6.0);
            draw_audio_bars(&mut child_ui, t.subtle, false);
        }

        child_ui.add_space(10.0);
        let left_w = child_ui.available_width().max(40.0);
        child_ui.allocate_ui_with_layout(
            Vec2::new(left_w, inner_rect.height()),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(left_w);
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                let icon_color = if has_audio_session {
                    t.emerald
                } else {
                    t.subtle
                };
                draw_status_dot(ui, icon_color, false);
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(name).size(13.0).strong().color(t.ink))
                        .truncate(),
                );
            },
        );
    }

    response.on_hover_text(format!("{name} · PID {pid}"));
}

fn render_network_tab(ui: &mut egui::Ui, ctx: &egui::Context, state: &mut UiState, t: &Theme) {
    section_card(ui, t, |ui| {
        ui.label(
            RichText::new("Hubungkan via QR Code & Jaringan Lokal PC")
                .size(15.0)
                .strong()
                .color(t.ink),
        );
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Scan QR Code di bawah lewat tombol Scan QR di aplikasi Gemacast Android untuk langsung terhubung, atau salin alamat IP secara manual.",
                )
                .size(12.0)
                .color(t.muted),
            )
            .wrap(),
        );
        ui.add_space(14.0);

        if state.snapshot.network_interfaces.is_empty() {
            empty_box(
                ui,
                t,
                "Tidak ada alamat IPv4 non-loopback yang aktif. Sambungkan PC ke Wi-Fi, Ethernet, atau USB Tethering lalu klik Segarkan.",
            );
        } else {
            let ips: Vec<String> = state
                .snapshot
                .network_interfaces
                .iter()
                .map(|i| i.address.clone())
                .collect();
            let qr_payload = build_qr_connect_payload(&state.snapshot.streamer_name, &ips);
            let mut copied_ip: Option<String> = None;

            let render_qr_card = |ui: &mut egui::Ui,
                                  qr_cache: &mut Option<CachedQrCode>,
                                  payload: &str,
                                  fixed_inner_width: Option<f32>| {
                egui::Frame::NONE
                    .fill(t.sidebar_bg)
                    .stroke(stroke(1.0, t.border_control))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        if let Some(w) = fixed_inner_width {
                            ui.set_max_width(w);
                            ui.set_min_width(w);
                        } else {
                            ui.set_width(ui.available_width());
                        }
                        ui.vertical_centered(|ui| {
                            render_qr_code_widget(ui, qr_cache, payload, 168.0);
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Scan untuk Hubung Cepat")
                                        .size(12.0)
                                        .strong()
                                        .color(t.ink),
                                )
                                .wrap(),
                            );
                            ui.add(
                                egui::Label::new(
                                    RichText::new("Otomatis mencoba IP Wi-Fi / USB PC ini")
                                        .size(11.0)
                                        .color(t.muted),
                                )
                                .wrap(),
                            );
                        });
                    });
            };

            let render_ip_rows = |ui: &mut egui::Ui, copied_ip: &mut Option<String>| {
                for (idx, iface) in state.snapshot.network_interfaces.iter().enumerate() {
                    let iface_meta = format!("{} · {}", iface.name, iface.kind);
                    egui::Frame::NONE
                        .fill(t.sidebar_bg)
                        .stroke(stroke(1.0, t.border_control))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            fluid_wrapping_row(
                                ui,
                                10.0,
                                |ui| {
                                    if secondary_button(ui, "Salin IP", t).clicked() {
                                        *copied_ip = Some(iface.address.clone());
                                    }
                                },
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.label(
                                            RichText::new(&iface.address)
                                                .monospace()
                                                .size(13.5)
                                                .strong()
                                                .color(t.ink),
                                        );
                                        if idx == 0 {
                                            subtle_pill(ui, "Utama", t.emerald_soft, t.emerald);
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&iface_meta).size(11.5).color(t.muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&iface_meta);
                                },
                            );
                        });
                    ui.add_space(6.0);
                }
            };

            let qr_inner_w = 212.0_f32;
            let side_by_side = qr_payload.is_some() && ui.available_width() >= 600.0;

            if side_by_side {
                ui.horizontal_top(|ui| {
                    if let Some(payload) = qr_payload.as_deref() {
                        render_qr_card(ui, &mut state.qr_cache, payload, Some(qr_inner_w));
                        ui.add_space(8.0);
                    }

                    let right_w = ui.available_width().max(180.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(right_w);
                        ui.set_min_width(right_w);
                        render_ip_rows(ui, &mut copied_ip);
                    });
                });
            } else {
                if let Some(payload) = qr_payload.as_deref() {
                    render_qr_card(ui, &mut state.qr_cache, payload, None);
                    ui.add_space(10.0);
                }
                render_ip_rows(ui, &mut copied_ip);
            }

            if let Some(ip) = copied_ip {
                ctx.copy_text(ip.clone());
                state.set_banner(format!("Alamat IP {ip} disalin ke clipboard."), false);
            }
        }
    });

    ui.add_space(14.0);

    section_card(ui, t, |ui| {
        ui.label(
            RichText::new("Port Layanan Gemacast")
                .size(15.0)
                .strong()
                .color(t.ink),
        );
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Pastikan firewall mengizinkan port LAN di bawah; mode ADB menggunakan port forwarding lokal otomatis.",
                )
                .size(12.0)
                .color(t.muted),
            )
            .wrap(),
        );
        ui.add_space(12.0);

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
                .fill(t.control_bg)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    fluid_single_line_row(
                        ui,
                        20.0,
                        10.0,
                        |ui| {
                            if state.is_broadcasting {
                                ui.label(
                                    RichText::new("Aktif").size(11.5).strong().color(t.emerald),
                                );
                                draw_status_dot(ui, t.emerald, false);
                            } else {
                                ui.label(RichText::new("Siaga").size(11.5).color(t.subtle));
                                draw_status_dot(ui, t.subtle, false);
                            }
                        },
                        |ui| {
                            ui.label(
                                RichText::new(format!("{port}/{proto}"))
                                    .monospace()
                                    .size(12.5)
                                    .strong()
                                    .color(t.ink),
                            );
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(RichText::new(desc).size(12.0).color(t.muted))
                                    .truncate(),
                            )
                            .on_hover_text(desc);
                        },
                    );
                });
            ui.add_space(6.0);
        }
    });
}

fn render_settings_tab(
    ui: &mut egui::Ui,
    state: &mut UiState,
    t: &Theme,
    actions: &mut Vec<UiAction>,
) {
    // ── Startup, Output Routing, Updates, Config ────────────────────────────
    section_card(ui, t, |ui| {
        ui.label(
            RichText::new("Preferensi Aplikasi")
                .size(15.0)
                .strong()
                .color(t.ink),
        );
        ui.add_space(8.0);

        let mut startup = state.launch_on_startup;
        if ui
            .checkbox(
                &mut startup,
                RichText::new("Jalankan otomatis saat login Windows")
                    .size(13.0)
                    .color(t.ink),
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
                RichText::new("Mulai tersembunyi di system tray")
                    .size(13.0)
                    .color(t.ink),
            )
            .changed()
        {
            state.start_minimized = minimized;
            actions.push(UiAction::SetStartMinimized(minimized));
        }

        ui.add_space(12.0);
        subtle_divider(ui, t);
        ui.add_space(10.0);
        render_output_routing_controls(ui, state, t, actions, "settings_out");
        ui.add_space(6.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Pada mode Pindah ke Output Virtual, Windows otomatis dialihkan ke perangkat virtual (misal VB-CABLE) saat HP streaming agar speaker fisik tetap hening meski volume PC diubah, lalu dikembalikan otomatis saat selesai.",
                )
                .size(11.5)
                .color(t.muted),
            )
            .wrap(),
        );

        ui.add_space(12.0);
        subtle_divider(ui, t);
        ui.add_space(10.0);

        let update_failed_msg = match &state.update_state {
            UpdateUiState::Failed(msg) => Some(msg.clone()),
            _ => None,
        };
        fluid_wrapping_row(
            ui,
            10.0,
            |ui| {
                if matches!(state.update_state, UpdateUiState::Ready { .. }) {
                    if primary_accent_button(ui, "Pasang Pembaruan", t).clicked() {
                        actions.push(UiAction::InstallUpdate);
                    }
                } else if secondary_button(ui, "Cek Pembaruan", t).clicked() {
                    actions.push(UiAction::CheckForUpdates);
                }
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new("Pembaruan Aplikasi")
                            .size(13.0)
                            .strong()
                            .color(t.ink),
                    );
                    match &state.update_state {
                        UpdateUiState::Idle => {
                            ui.label(
                                RichText::new(format!("Versi v{}", env!("CARGO_PKG_VERSION")))
                                    .size(12.0)
                                    .color(t.muted),
                            );
                        }
                        UpdateUiState::Checking => {
                            draw_status_dot(ui, t.info, false);
                            ui.label(RichText::new("Memeriksa...").size(12.0).color(t.info));
                        }
                        UpdateUiState::UpToDate => {
                            draw_status_dot(ui, t.emerald, false);
                            ui.label(
                                RichText::new("Sudah terbaru")
                                    .size(12.0)
                                    .strong()
                                    .color(t.emerald),
                            );
                        }
                        UpdateUiState::Ready { version, .. } => {
                            draw_status_dot(ui, t.emerald, true);
                            ui.label(
                                RichText::new(format!("Siap v{version}"))
                                    .size(12.0)
                                    .strong()
                                    .color(t.emerald),
                            );
                        }
                        UpdateUiState::Failed(_) => {
                            draw_status_dot(ui, t.danger, false);
                            ui.label(
                                RichText::new("Gagal memeriksa")
                                    .size(12.0)
                                    .strong()
                                    .color(t.danger),
                            );
                        }
                    }
                });
            },
        );
        if let Some(msg) = update_failed_msg {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Detail: {msg}"))
                        .size(11.5)
                        .color(t.danger),
                )
                .wrap(),
            );
        }

        ui.add_space(12.0);
        subtle_divider(ui, t);
        ui.add_space(10.0);

        let config_path_str = crate::config::config_path().display().to_string();
        fluid_wrapping_row(
            ui,
            10.0,
            |ui| {
                if secondary_button(ui, "Buka Folder Config", t).clicked() {
                    actions.push(UiAction::OpenConfigFolder);
                }
            },
            |ui| {
                ui.label(
                    RichText::new("File Konfigurasi")
                        .size(12.5)
                        .strong()
                        .color(t.ink),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(&config_path_str)
                            .monospace()
                            .size(11.5)
                            .color(t.muted),
                    )
                    .truncate(),
                )
                .on_hover_text(&config_path_str);
            },
        );
    });

    ui.add_space(14.0);

    // ── Trusted Devices ─────────────────────────────────────────────────────
    section_card(ui, t, |ui| {
        let total_trusted = state.snapshot.trusted_devices.len();
        let offline_trusted = state
            .snapshot
            .trusted_devices
            .iter()
            .filter(|d| !state.connected_devices.contains_key(&d.device_id.0))
            .count();

        fluid_wrapping_row(
            ui,
            10.0,
            |ui| {
                if offline_trusted > 0
                    && secondary_button(
                        ui,
                        &format!("Bersihkan Tidak Aktif ({offline_trusted})"),
                        t,
                    )
                    .on_hover_text(
                        "Hapus semua entri perangkat lama yang sedang tidak terhubung (perangkat yang sedang aktif tetap dipertahankan).",
                    )
                    .clicked()
                {
                    actions.push(UiAction::ForgetInactiveTrustedDevices);
                }
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Perangkat Dipercaya")
                            .size(15.0)
                            .strong()
                            .color(t.ink),
                    );
                    if total_trusted > 0 {
                        subtle_pill(
                            ui,
                            &format!("{total_trusted} tersimpan"),
                            t.control_bg,
                            t.muted,
                        );
                    }
                });
            },
        );
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                RichText::new(
                    "HP yang sudah disetujui pairing-nya. Menghapus perangkat akan memutus koneksinya dan meminta pairing ulang.",
                )
                .size(12.0)
                .color(t.muted),
            )
            .wrap(),
        );
        ui.add_space(12.0);

        if state.snapshot.trusted_devices.is_empty() {
            empty_box(
                ui,
                t,
                "Belum ada perangkat dipercaya. Saat HP Android pertama kali terhubung lewat LAN, setujui kode 6 digit untuk menyimpannya di sini.",
            );
        } else {
            for dev in &state.snapshot.trusted_devices {
                let is_connected = state.connected_devices.contains_key(&dev.device_id.0);
                egui::Frame::NONE
                    .fill(t.control_bg)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        fluid_wrapping_row(
                            ui,
                            10.0,
                            |ui| {
                                let forget_btn = egui::Button::new(
                                    RichText::new("Hapus").size(12.0).strong().color(t.danger),
                                )
                                .wrap_mode(egui::TextWrapMode::Extend)
                                .min_size(Vec2::new(0.0, 28.0))
                                .fill(t.danger_soft)
                                .stroke(stroke(
                                    1.0,
                                    Color32::from_rgba_unmultiplied(
                                        t.danger.r(),
                                        t.danger.g(),
                                        t.danger.b(),
                                        95,
                                    ),
                                ))
                                .corner_radius(CornerRadius::same(7));
                                if ui.add(forget_btn).clicked() {
                                    actions
                                        .push(UiAction::ForgetTrustedDevice(dev.device_id.clone()));
                                }
                            },
                            |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&dev.device_name)
                                                .size(13.5)
                                                .strong()
                                                .color(t.ink),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&dev.device_name);
                                    if is_connected {
                                        subtle_pill(ui, "Terhubung", t.emerald_soft, t.emerald);
                                    } else {
                                        subtle_pill(ui, "Offline", t.sidebar_bg, t.subtle);
                                    }
                                });
                                let id_tip = if is_connected {
                                    format!("ID Perangkat (aktif): {}", dev.device_id.0)
                                } else {
                                    format!("ID Perangkat: {}", dev.device_id.0)
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&dev.device_id.0)
                                            .monospace()
                                            .size(11.5)
                                            .color(t.muted),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(id_tip);
                            },
                        );
                    });
                ui.add_space(6.0);
            }
        }
    });
}

/// Allocates a single-line fluid row where the right-hand controls are placed first
/// and the left-hand content is clipped/truncated to the exact remaining width so
/// nothing can ever collide with or push the right-side controls outside card borders.
fn fluid_single_line_row(
    ui: &mut egui::Ui,
    row_height: f32,
    gap: f32,
    right: impl FnOnce(&mut egui::Ui),
    left: impl FnOnce(&mut egui::Ui),
) {
    let total_w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(total_w, row_height),
        Layout::right_to_left(Align::Center),
        |ui| {
            right(ui);
            ui.add_space(gap);
            let left_w = ui.available_width().max(40.0);
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, row_height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_max_width(left_w);
                    ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                    left(ui);
                },
            );
        },
    );
}

/// Allocates a multi-line fluid row where right-aligned actions are allocated first
/// (top-aligned via `Align::Min` so row height grows naturally without vertical-centering
/// explosions) and left-hand content wraps strictly inside the remaining width.
fn fluid_wrapping_row(
    ui: &mut egui::Ui,
    gap: f32,
    right: impl FnOnce(&mut egui::Ui),
    left: impl FnOnce(&mut egui::Ui),
) {
    let total_w = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(total_w, 0.0),
        Layout::right_to_left(Align::Min),
        |ui| {
            right(ui);
            ui.add_space(gap);
            let left_w = ui.available_width().max(60.0);
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                Layout::top_down(Align::LEFT),
                |ui| {
                    ui.set_max_width(left_w);
                    left(ui);
                },
            );
        },
    );
}

/// Renders a ComboBox whose displayed width is strictly clamped to both `desired_width`
/// and the currently available width, truncating long labels cleanly with an optional tooltip.
fn bounded_combobox(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    selected_text: impl Into<egui::WidgetText>,
    desired_width: f32,
    hover_text: Option<&str>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let clamped_w = desired_width.min(ui.available_width().max(120.0));
    ui.scope(|ui| {
        ui.set_max_width(clamped_w);
        let resp = egui::ComboBox::from_id_salt(id_salt)
            .selected_text(selected_text)
            .width(clamped_w)
            .truncate()
            .show_ui(ui, add_contents);
        if let Some(tip) = hover_text {
            resp.response.on_hover_text(tip);
        }
    });
}

fn section_card(ui: &mut egui::Ui, t: &Theme, add_contents: impl FnOnce(&mut egui::Ui)) {
    card_frame(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add_contents(ui);
    });
}

fn empty_box(ui: &mut egui::Ui, t: &Theme, text: &str) {
    egui::Frame::NONE
        .fill(t.control_bg)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(text).size(12.5).color(t.muted)).wrap());
        });
}

fn render_phone_telemetry_strip(ui: &mut egui::Ui, telemetry: Option<PhoneTelemetry>, t: &Theme) {
    let amber = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    let amber_soft = Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 30);

    let (buf_val, buf_bg, buf_fg) = match telemetry {
        Some(m) => {
            let text = format!("{:.0} ms", m.buffer_ms);
            if m.buffer_ms <= 50.0 {
                (text, t.emerald_soft, t.emerald)
            } else if m.buffer_ms <= 120.0 {
                (text, amber_soft, amber)
            } else {
                (text, t.danger_soft, t.danger)
            }
        }
        None => ("-- ms".to_string(), t.control_bg, t.subtle),
    };

    let (jitter_val, jitter_bg, jitter_fg) = match telemetry {
        Some(m) => {
            let text = format!("{:.1} ms", m.jitter_ms);
            if m.jitter_ms <= 10.0 {
                (text, t.emerald_soft, t.emerald)
            } else if m.jitter_ms <= 30.0 {
                (text, amber_soft, amber)
            } else {
                (text, t.danger_soft, t.danger)
            }
        }
        None => ("-- ms".to_string(), t.control_bg, t.subtle),
    };

    let (rtt_val, rtt_bg, rtt_fg) = match telemetry.and_then(|m| m.rtt_ms) {
        Some(rtt) => {
            let text = if rtt < 10.0 {
                format!("{rtt:.1} ms")
            } else {
                format!("{rtt:.0} ms")
            };
            if rtt <= 20.0 {
                (text, t.emerald_soft, t.emerald)
            } else if rtt <= 60.0 {
                (text, amber_soft, amber)
            } else {
                (text, t.danger_soft, t.danger)
            }
        }
        None => ("-- ms".to_string(), t.control_bg, t.subtle),
    };

    ui.horizontal_wrapped(|ui| {
        metric_chip(
            ui,
            "Latensi Buffer",
            &buf_val,
            buf_bg,
            buf_fg,
            t,
            "Kedalaman penyangga audio (jitter buffer) di HP saat ini. Nilai lebih rendah berarti delay lebih kecil.",
        );
        metric_chip(
            ui,
            "Jitter",
            &jitter_val,
            jitter_bg,
            jitter_fg,
            t,
            "Variasi keterlambatan antar-paket audio di jaringan. Semakin rendah berarti koneksi semakin stabil.",
        );
        metric_chip(
            ui,
            "RTT",
            &rtt_val,
            rtt_bg,
            rtt_fg,
            t,
            "Round-Trip Time: waktu tempuh pulang-pergi jaringan antara PC dan HP.",
        );
    });
}

fn metric_chip(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    bg: Color32,
    fg: Color32,
    t: &Theme,
    tooltip: &str,
) {
    let resp = egui::Frame::NONE
        .fill(bg)
        .stroke(stroke(
            1.0,
            Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 64),
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(RichText::new(label).size(11.0).color(t.muted));
                ui.label(
                    RichText::new(value)
                        .monospace()
                        .size(11.5)
                        .strong()
                        .color(fg),
                );
            });
        })
        .response;
    resp.on_hover_text(tooltip);
}

fn subtle_pill(ui: &mut egui::Ui, label: &str, bg: Color32, fg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).strong().color(fg));
        });
}

fn primary_accent_button(ui: &mut egui::Ui, text: &str, t: &Theme) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(text).size(13.0).strong().color(t.accent_ink))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(Vec2::new(136.0, 34.0))
            .fill(t.accent)
            .stroke(stroke(1.0, Color32::TRANSPARENT))
            .corner_radius(CornerRadius::same(8)),
    )
}

fn secondary_button(ui: &mut egui::Ui, text: &str, t: &Theme) -> egui::Response {
    secondary_button_enabled(ui, true, text, t)
}

fn secondary_button_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    text: &str,
    t: &Theme,
) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(12.5).strong().color(t.ink))
            .wrap_mode(egui::TextWrapMode::Extend)
            .min_size(Vec2::new(0.0, 30.0))
            .fill(t.control_bg)
            .stroke(stroke(1.0, t.border_control))
            .corner_radius(CornerRadius::same(8)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn make_device_view() -> ConnectedDeviceView {
        ConnectedDeviceView {
            device_id: DeviceId("phone-1".to_string()),
            name: "POCO F4".to_string(),
            addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 14)), 23556),
            transport: Some(TransportType::Wifi),
            selected_source: AudioSource::Desktop,
            selected_bitrate: Some(128_000),
            buffer_preset: "auto".to_string(),
            gain_db: 0.0,
            last_gain_sent: 0.0,
            last_gain_sent_at: Instant::now(),
            media_volume_pct: None,
            last_media_vol_sent_pct: 50.0,
            last_media_vol_sent_at: Instant::now(),
            dragging_media_volume: false,
            pre_mute_media_vol_pct: 50.0,
            match_pc_volume: false,
            exclusive_mode: true,
            exclusive_supported: None,
            telemetry: None,
        }
    }

    #[test]
    fn unsupported_exclusive_mode_locks_and_disables_toggle() {
        let mut dev = make_device_view();
        dev.apply_synced_settings(SyncedPhoneSettings {
            exclusive_mode: Some(true),
            exclusive_supported: Some(false),
            ..Default::default()
        });
        assert_eq!(dev.exclusive_supported, Some(false));
        assert!(!dev.exclusive_mode);
    }

    #[test]
    fn supported_exclusive_mode_accepts_remote_updates() {
        let mut dev = make_device_view();
        dev.apply_synced_settings(SyncedPhoneSettings {
            exclusive_mode: Some(false),
            exclusive_supported: Some(true),
            ..Default::default()
        });
        assert_eq!(dev.exclusive_supported, Some(true));
        assert!(!dev.exclusive_mode);

        dev.apply_synced_settings(SyncedPhoneSettings {
            exclusive_mode: Some(true),
            ..Default::default()
        });
        assert!(dev.exclusive_mode);
    }

    #[test]
    fn qr_payload_encodes_prioritized_ips_and_host_name() {
        let ips = vec![
            "192.168.1.4".to_string(),
            "192.168.56.1".to_string(),
            "192.168.1.4".to_string(),
        ];
        let payload = build_qr_connect_payload("Usika PC", &ips).expect("payload");
        assert_eq!(
            payload,
            "gemacast://connect?ips=192.168.1.4,192.168.56.1&name=Usika%20PC"
        );

        let mut cache = None;
        let qr = ensure_qr_cache(&mut cache, &payload).expect("qr generated");
        assert!(qr.width >= 21);
        assert_eq!(qr.modules.len(), qr.width * qr.width);
    }

    #[test]
    fn qr_payload_is_none_without_ips() {
        assert_eq!(build_qr_connect_payload("Usika", &[]), None);
    }

    #[test]
    fn media_volume_syncs_and_ignores_updates_while_dragging() {
        let mut dev = make_device_view();
        dev.apply_synced_settings(SyncedPhoneSettings {
            media_volume: Some(0.67),
            ..Default::default()
        });
        assert_eq!(dev.media_volume_pct, Some(67.0));
        assert_eq!(dev.pre_mute_media_vol_pct, 67.0);

        // Remote updates while user is actively dragging must not yank the slider.
        dev.dragging_media_volume = true;
        dev.apply_synced_settings(SyncedPhoneSettings {
            media_volume: Some(0.20),
            ..Default::default()
        });
        assert_eq!(dev.media_volume_pct, Some(67.0));

        // Once dragging ends, remote updates apply and clamp safely.
        dev.dragging_media_volume = false;
        dev.apply_synced_settings(SyncedPhoneSettings {
            media_volume: Some(1.5),
            ..Default::default()
        });
        assert_eq!(dev.media_volume_pct, Some(100.0));
    }
}
