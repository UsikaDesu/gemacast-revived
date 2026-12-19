//! Modular theme, typography, and surface-elevation tokens for Gemacast PC.
//!
//! Styled after modern native desktop audio utilities (Elgato Wave Link,
//! SteelSeries Sonar, Discord): layered surface elevation, hairline borders,
//! soft semantic accents, and crisp sans-serif typography.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke,
    TextStyle, Vec2,
};

/// Surface elevation and semantic color tokens for both dark and light modes.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Main window & central canvas background (`#111215` in dark mode).
    pub bg: Color32,
    /// Left navigation sidebar & footer bar surface (`#14161A` in dark mode).
    pub sidebar_bg: Color32,
    /// Elevated card surface (`#181A1F` in dark mode).
    pub card_bg: Color32,
    /// Controls, ComboBoxes, secondary buttons, and list rows (`#21242B` in dark mode).
    pub control_bg: Color32,
    /// Hovered control / list row surface (`#2C303A` in dark mode).
    pub control_hover: Color32,
    /// Active / pressed control surface.
    pub control_active: Color32,
    /// Subtle 1px hairline border for cards (`rgba(255,255,255,0.10)` in dark mode).
    pub border_subtle: Color32,
    /// Always-visible 1px border for interactive controls (ComboBox, Slider, Checkbox, Buttons).
    pub border_control: Color32,
    /// Brighter 1px border when hovering interactive controls.
    pub border_hover: Color32,
    /// Primary brand accent (`#EF5350`, aligned with Gemacast waveform icon).
    pub accent: Color32,
    /// Subtle brand tint for active nav item and soft callouts.
    pub accent_soft: Color32,
    /// Foreground text on solid brand accent buttons.
    pub accent_ink: Color32,
    /// Primary high-contrast text.
    pub ink: Color32,
    /// Secondary descriptive text.
    pub muted: Color32,
    /// Tertiary subtle captions & inactive icons.
    pub subtle: Color32,
    /// Semantic active/online status emerald (`#10B981` in dark mode).
    pub emerald: Color32,
    /// Soft emerald halo / subtle badge tint.
    pub emerald_soft: Color32,
    /// Semantic warning / destructive red.
    pub danger: Color32,
    /// Soft destructive button fill.
    pub danger_soft: Color32,
    /// Semantic warning amber (mode-aware for light/dark readability).
    pub warning: Color32,
    /// Soft warning fill.
    pub warning_soft: Color32,
    /// Semantic info blue.
    pub info: Color32,
    /// Soft info fill.
    pub info_soft: Color32,
}

impl Theme {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                bg: Color32::from_rgb(0x11, 0x12, 0x15),
                sidebar_bg: Color32::from_rgb(0x14, 0x16, 0x1A),
                card_bg: Color32::from_rgb(0x18, 0x1A, 0x1F),
                control_bg: Color32::from_rgb(0x21, 0x24, 0x2B),
                control_hover: Color32::from_rgb(0x2C, 0x30, 0x3A),
                control_active: Color32::from_rgb(0x34, 0x39, 0x46),
                border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                border_control: Color32::from_rgba_unmultiplied(255, 255, 255, 64),
                border_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 128),
                accent: Color32::from_rgb(0xEF, 0x53, 0x50),
                accent_soft: Color32::from_rgba_unmultiplied(0xEF, 0x53, 0x50, 38),
                accent_ink: Color32::WHITE,
                ink: Color32::from_rgb(0xF3, 0xF4, 0xF6),
                muted: Color32::from_rgb(0x9C, 0xA3, 0xAF),
                subtle: Color32::from_rgb(0x84, 0x8D, 0x9C),
                emerald: Color32::from_rgb(0x10, 0xB9, 0x81),
                emerald_soft: Color32::from_rgba_unmultiplied(0x10, 0xB9, 0x81, 32),
                danger: Color32::from_rgb(0xF8, 0x71, 0x71),
                danger_soft: Color32::from_rgba_unmultiplied(0xEF, 0x53, 0x50, 34),
                warning: Color32::from_rgb(0xF5, 0x9E, 0x0B),
                warning_soft: Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 32),
                info: Color32::from_rgb(0x60, 0xA5, 0xFA),
                info_soft: Color32::from_rgba_unmultiplied(0x60, 0xA5, 0xFA, 30),
            }
        } else {
            Self {
                bg: Color32::from_rgb(0xF2, 0xF4, 0xF8),
                sidebar_bg: Color32::from_rgb(0xE9, 0xEC, 0xF2),
                card_bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                control_bg: Color32::from_rgb(0xF1, 0xF3, 0xF7),
                control_hover: Color32::from_rgb(0xE4, 0xE8, 0xF0),
                control_active: Color32::from_rgb(0xD7, 0xDD, 0xE8),
                border_subtle: Color32::from_rgba_unmultiplied(15, 23, 42, 30),
                border_control: Color32::from_rgba_unmultiplied(15, 23, 42, 74),
                border_hover: Color32::from_rgba_unmultiplied(15, 23, 42, 138),
                accent: Color32::from_rgb(0xE0, 0x3E, 0x3B),
                accent_soft: Color32::from_rgba_unmultiplied(0xE0, 0x3E, 0x3B, 28),
                accent_ink: Color32::WHITE,
                ink: Color32::from_rgb(0x11, 0x18, 0x27),
                muted: Color32::from_rgb(0x4B, 0x55, 0x63),
                subtle: Color32::from_rgb(0x52, 0x5C, 0x6B),
                emerald: Color32::from_rgb(0x05, 0x96, 0x69),
                emerald_soft: Color32::from_rgba_unmultiplied(0x05, 0x96, 0x69, 28),
                danger: Color32::from_rgb(0xDC, 0x26, 0x26),
                danger_soft: Color32::from_rgba_unmultiplied(0xDC, 0x26, 0x26, 24),
                warning: Color32::from_rgb(0xB4, 0x53, 0x09),
                warning_soft: Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x06, 26),
                info: Color32::from_rgb(0x25, 0x63, 0xEB),
                info_soft: Color32::from_rgba_unmultiplied(0x25, 0x63, 0xEB, 24),
            }
        }
    }
}

pub fn stroke(width: f32, color: Color32) -> Stroke {
    Stroke { width, color }
}

/// Validate SFNT / TrueType Collection magic header so `epaint`/`ab_glyph` never panics
/// on malformed or unsupported font files.
fn is_supported_font_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 12 {
        return false;
    }
    matches!(
        &bytes[..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"ttcf" | b"true"
    )
}

fn load_valid_font(path: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    is_supported_font_bytes(&bytes).then_some(bytes)
}

/// Load a crisp native sans-serif system font (Segoe UI on Windows, etc.) plus
/// Unicode/CJK/Symbol fallback fonts so non-Latin Wi-Fi SSIDs, device names, and paths
/// render cleanly instead of missing-glyph (`□`) boxes.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let proportional_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    };

    for path in proportional_candidates {
        if let Some(bytes) = load_valid_font(path) {
            // Windows Segoe UI has tall top ascent metrics (~1.08em), which makes proportional
            // labels sit ~1px below the vertical center of pills, chips, buttons, and rows.
            let mut data = FontData::from_owned(bytes);
            if cfg!(target_os = "windows") {
                data = data.tweak(egui::FontTweak {
                    y_offset_factor: -0.06,
                    ..Default::default()
                });
            }
            fonts
                .font_data
                .insert("system_sans".to_owned(), data.into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "system_sans".to_owned());
            break;
        }
    }

    let mono_candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Windows\Fonts\consola.ttf",
            r"C:\Windows\Fonts\lucon.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/Menlo.ttc"]
    } else {
        &["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]
    };

    for path in mono_candidates {
        if let Some(bytes) = load_valid_font(path) {
            // Windows Consolas has tight top ascent metrics (~0.74em), so capitals/digits sit
            // above center unless nudged down; calibrated with Segoe UI so both share box center.
            let mut data = FontData::from_owned(bytes);
            if cfg!(target_os = "windows") {
                data = data.tweak(egui::FontTweak {
                    y_offset_factor: 0.08,
                    ..Default::default()
                });
            }
            fonts
                .font_data
                .insert("system_mono".to_owned(), data.into());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "system_mono".to_owned());
            break;
        }
    }

    // Fallback script groups: load the first available font from each group and append
    // to both Proportional and Monospace so Latin typography stays untouched while CJK,
    // Hangul, Thai, Indic, and Unicode symbols (common in Wi-Fi SSIDs) render cleanly.
    let fallback_groups: &[(&str, &[&str])] = if cfg!(target_os = "windows") {
        &[
            ("fallback_symbol", &[r"C:\Windows\Fonts\seguisym.ttf"]),
            ("fallback_emoji", &[r"C:\Windows\Fonts\seguiemj.ttf"]),
            (
                "fallback_cjk",
                &[
                    r"C:\Windows\Fonts\msyh.ttc",
                    r"C:\Windows\Fonts\YuGothM.ttc",
                    r"C:\Windows\Fonts\meiryo.ttc",
                    r"C:\Windows\Fonts\simsun.ttc",
                ],
            ),
            ("fallback_kr", &[r"C:\Windows\Fonts\malgun.ttf"]),
            ("fallback_sea", &[r"C:\Windows\Fonts\LeelawUI.ttf"]),
            (
                "fallback_multi",
                &[
                    r"C:\Windows\Fonts\SansSerifCollection.ttf",
                    r"C:\Windows\Fonts\Nirmala.ttc",
                    r"C:\Windows\Fonts\Nirmala.ttf",
                ],
            ),
        ]
    } else if cfg!(target_os = "macos") {
        &[
            (
                "fallback_cjk",
                &[
                    "/System/Library/Fonts/PingFang.ttc",
                    "/System/Library/Fonts/Hiragino Sans GB.ttc",
                ],
            ),
            (
                "fallback_kr",
                &["/System/Library/Fonts/AppleSDGothicNeo.ttc"],
            ),
        ]
    } else {
        &[
            (
                "fallback_cjk",
                &[
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                ],
            ),
            (
                "fallback_symbol",
                &["/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"],
            ),
        ]
    };

    for (key, candidates) in fallback_groups {
        for path in *candidates {
            if let Some(bytes) = load_valid_font(path) {
                fonts
                    .font_data
                    .insert((*key).to_owned(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(FontFamily::Proportional)
                    .or_default()
                    .push((*key).to_owned());
                fonts
                    .families
                    .entry(FontFamily::Monospace)
                    .or_default()
                    .push((*key).to_owned());
                break;
            }
        }
    }

    ctx.set_fonts(fonts);
}

/// Apply the layered surface-elevation theme, typography scale, spacing, and native desktop cursor.
pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let t = Theme::for_mode(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = t.bg;
    visuals.window_fill = t.card_bg;
    visuals.faint_bg_color = t.control_bg;
    visuals.extreme_bg_color = t.bg;
    visuals.override_text_color = Some(t.ink);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = stroke(1.0, t.border_subtle);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if dark { 120 } else { 32 }),
    };

    visuals.widgets.noninteractive.bg_fill = t.card_bg;
    visuals.widgets.noninteractive.weak_bg_fill = t.card_bg;
    visuals.widgets.noninteractive.bg_stroke = stroke(1.0, t.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = stroke(1.0, t.ink);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = t.control_bg;
    visuals.widgets.inactive.weak_bg_fill = t.control_bg;
    visuals.widgets.inactive.bg_stroke = stroke(1.0, t.border_control);
    visuals.widgets.inactive.fg_stroke = stroke(1.2, t.ink);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = t.control_hover;
    visuals.widgets.hovered.weak_bg_fill = t.control_hover;
    visuals.widgets.hovered.bg_stroke = stroke(1.0, t.border_hover);
    visuals.widgets.hovered.fg_stroke = stroke(1.4, t.ink);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = t.control_active;
    visuals.widgets.active.weak_bg_fill = t.control_active;
    visuals.widgets.active.bg_stroke = stroke(1.0, t.accent);
    visuals.widgets.active.fg_stroke = stroke(1.5, t.ink);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = t.control_hover;
    visuals.widgets.open.weak_bg_fill = t.control_hover;
    visuals.widgets.open.bg_stroke = stroke(1.0, t.accent);
    visuals.widgets.open.fg_stroke = stroke(1.4, t.ink);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = t.accent_soft;
    visuals.selection.stroke = stroke(1.2, t.accent);
    visuals.slider_trailing_fill = true;
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        // Keep native desktop arrow cursor on labels (never web-like I-beam text cursor).
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(12.0, 6.0);
        style.spacing.combo_height = 240.0;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.bar_inner_margin = 4.0;
        style.spacing.scroll.bar_outer_margin = 2.0;

        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        );
    });
}

/// Standard elevated card frame (`#181A1F` in dark mode, 1px hairline border, 10px radius).
pub fn card_frame(t: &Theme) -> egui::Frame {
    egui::Frame::NONE
        .fill(t.card_bg)
        .stroke(stroke(1.0, t.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(16))
}

/// Draw a subtle hairline horizontal divider inside a card or sidebar.
pub fn subtle_divider(ui: &mut egui::Ui, t: &Theme) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, t.border_subtle);
}

/// Draw a modern semantic status dot, optionally with a soft ambient glow ring.
pub fn draw_status_dot(ui: &mut egui::Ui, color: Color32, glowing: bool) {
    let size = if glowing { 14.0 } else { 10.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    if glowing {
        let halo = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 52);
        painter.circle_filled(center, 6.2, halo);
    }
    painter.circle_filled(center, 3.6, color);
}

/// Draw a compact 3-bar thin audio activity indicator (used in Volume Mixer rows).
pub fn draw_audio_bars(ui: &mut egui::Ui, color: Color32, active: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 12.0), egui::Sense::hover());
    let painter = ui.painter();
    let heights = if active {
        [5.0, 11.0, 7.5]
    } else {
        [3.0, 3.0, 3.0]
    };
    let bar_w = 2.6;
    let gap = 2.4;
    for (i, h) in heights.iter().enumerate() {
        let x = rect.left() + i as f32 * (bar_w + gap);
        let bar_rect = egui::Rect::from_min_max(
            egui::pos2(x, rect.bottom() - *h),
            egui::pos2(x + bar_w, rect.bottom()),
        );
        painter.rect_filled(bar_rect, CornerRadius::same(2), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_and_monospace_glyph_centers_align() {
        let ctx = egui::Context::default();
        configure_fonts(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts(|fonts| {
                let prop = fonts.layout_no_wrap(
                    "Latensi".to_string(),
                    FontId::proportional(12.0),
                    Color32::WHITE,
                );
                let mono = fonts.layout_no_wrap(
                    "57 ms".to_string(),
                    FontId::monospace(12.0),
                    Color32::WHITE,
                );
                let prop_g = &prop.rows[0].glyphs[0];
                let mono_g = &mono.rows[0].glyphs[0];
                let prop_top = prop_g.pos.y + prop_g.uv_rect.offset.y;
                let prop_bot = prop_top + prop_g.uv_rect.size.y;
                let prop_mid = (prop_top + prop_bot) * 0.5;
                let prop_box_mid = prop.rect.height() * 0.5;

                let mono_top = mono_g.pos.y + mono_g.uv_rect.offset.y;
                let mono_bot = mono_top + mono_g.uv_rect.size.y;
                let mono_mid = (mono_top + mono_bot) * 0.5;
                let mono_box_mid = mono.rect.height() * 0.5;

                let prop_delta = prop_mid - prop_box_mid;
                let mono_delta = mono_mid - mono_box_mid;
                assert!(
                    (prop_delta - mono_delta).abs() <= 0.6,
                    "proportional ({prop_delta:+.2}) and monospace ({mono_delta:+.2}) glyph centers must align"
                );

                // Also verify mixed LayoutJob (as used in metric_chip: proportional label + monospace value).
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    "Latensi Buffer",
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::proportional(11.0),
                        color: Color32::WHITE,
                        valign: egui::Align::Center,
                        ..Default::default()
                    },
                );
                job.append(
                    "57 ms",
                    6.0,
                    egui::TextFormat {
                        font_id: FontId::monospace(11.5),
                        color: Color32::WHITE,
                        valign: egui::Align::Center,
                        ..Default::default()
                    },
                );
                let mixed = fonts.layout_job(job);
                let g_l = &mixed.rows[0].glyphs[0]; // 'L'
                let g_5 = mixed.rows[0]
                    .glyphs
                    .iter()
                    .find(|g| g.chr == '5')
                    .expect("digit 5 glyph");
                let l_mid = g_l.pos.y + g_l.uv_rect.offset.y + g_l.uv_rect.size.y * 0.5;
                let d_mid = g_5.pos.y + g_5.uv_rect.offset.y + g_5.uv_rect.size.y * 0.5;
                assert!(
                    (l_mid - d_mid).abs() <= 0.6,
                    "mixed chip label center ({l_mid:.2}) and value center ({d_mid:.2}) must align"
                );
            });
        });
    }
}
