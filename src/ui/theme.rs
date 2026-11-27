use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Pos2,
    Rect, RichText, Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Vec2, Visuals,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::config::ThemeMode;
use crate::logger;

pub const RADIUS_CONTAINER: u8 = 8;
pub const RADIUS_CONTROL: u8 = 4;
pub const RADIUS_PILL: u8 = 12;

pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;

pub const NAV_RAIL_WIDTH: f32 = 244.0;
pub const HEADER_HEIGHT: f32 = 48.0;

pub const FONT_TITLE: f32 = 24.0;
pub const FONT_SUBTITLE: f32 = 16.0;
pub const FONT_BODY: f32 = 14.0;
pub const FONT_BUTTON: f32 = 13.5;
pub const FONT_CAPTION: f32 = 12.0;

const BOLD_FAMILY_NAME: &str = "bold";

pub struct FluentPalette {
    pub bg_canvas: Color32,
    pub bg_rail: Color32,
    pub bg_header: Color32,
    pub bg_card: Color32,
    pub bg_card_subtle: Color32,
    pub bg_control: Color32,
    pub bg_control_hover: Color32,
    pub bg_control_active: Color32,
    pub bg_nav_hover: Color32,
    pub bg_nav_selected: Color32,
    pub stroke_card: Color32,
    pub stroke_control: Color32,
    pub divider: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_active: Color32,
    pub text_on_accent: Color32,
    pub accent_disabled_bg: Color32,
    pub accent_disabled_stroke: Color32,
    pub accent_disabled_fg: Color32,
    pub control_disabled_bg: Color32,
    pub control_disabled_stroke: Color32,
    pub control_disabled_fg: Color32,
    pub progress_track: Color32,
    pub toggle_off_border: Color32,
    pub toggle_off_thumb: Color32,
    pub warning_bg: Color32,
    pub warning_border: Color32,
    pub warning_icon: Color32,
    pub warning_fg: Color32,
    pub success_bg: Color32,
    #[allow(dead_code)]
    pub success_border: Color32,
    pub success_fg: Color32,
    pub danger_bg: Color32,
    pub danger_border: Color32,
    pub danger_fg: Color32,
    pub info_bg: Color32,
    pub info_border: Color32,
    pub info_fg: Color32,
}

const fn white_alpha(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

static LIGHT_PALETTE: FluentPalette = FluentPalette {
    bg_canvas: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    bg_rail: Color32::from_rgb(0xEE, 0xEE, 0xEE),
    bg_header: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    bg_card: Color32::from_rgb(0xFB, 0xFB, 0xFB),
    bg_card_subtle: Color32::from_rgb(0xF6, 0xF6, 0xF6),
    bg_control: Color32::from_rgb(0xFB, 0xFB, 0xFB),
    bg_control_hover: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    bg_control_active: Color32::from_rgb(0xEA, 0xEA, 0xEA),
    bg_nav_hover: Color32::from_black_alpha(10),
    bg_nav_selected: Color32::from_black_alpha(15),
    stroke_card: Color32::from_rgb(0xE5, 0xE5, 0xE5),
    stroke_control: Color32::from_rgb(0xCD, 0xCD, 0xCD),
    divider: Color32::from_rgb(0xE5, 0xE5, 0xE5),
    text_primary: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    text_secondary: Color32::from_rgb(0x5D, 0x5D, 0x5D),
    text_muted: Color32::from_rgb(0x8A, 0x8A, 0x8A),
    accent: Color32::from_rgb(0x00, 0x5F, 0xB8),
    accent_hover: Color32::from_rgb(0x19, 0x6E, 0xC0),
    accent_active: Color32::from_rgb(0x00, 0x4E, 0x98),
    text_on_accent: Color32::WHITE,
    accent_disabled_bg: Color32::from_rgb(0xDC, 0xDC, 0xDC),
    accent_disabled_stroke: Color32::from_rgb(0xCE, 0xCE, 0xCE),
    accent_disabled_fg: Color32::from_rgb(0x88, 0x88, 0x88),
    control_disabled_bg: Color32::from_rgb(0xF0, 0xF0, 0xF0),
    control_disabled_stroke: Color32::from_rgb(0xDC, 0xDC, 0xDC),
    control_disabled_fg: Color32::from_rgb(0x94, 0x94, 0x94),
    progress_track: Color32::from_rgb(0xDC, 0xDC, 0xDC),
    toggle_off_border: Color32::from_rgb(0x86, 0x86, 0x86),
    toggle_off_thumb: Color32::from_rgb(0x5D, 0x5D, 0x5D),
    warning_bg: Color32::from_rgb(0xFF, 0xF4, 0xCE),
    warning_border: Color32::from_rgb(0xE5, 0xD5, 0x9B),
    warning_icon: Color32::from_rgb(0x9D, 0x5D, 0x00),
    warning_fg: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    success_bg: Color32::from_rgb(0xDF, 0xF6, 0xDD),
    success_border: Color32::from_rgb(0xB7, 0xE1, 0xB3),
    success_fg: Color32::from_rgb(0x0F, 0x7B, 0x0F),
    danger_bg: Color32::from_rgb(0xFD, 0xE7, 0xE9),
    danger_border: Color32::from_rgb(0xF1, 0xBC, 0xC0),
    danger_fg: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    info_bg: Color32::from_rgb(0xEB, 0xF3, 0xFC),
    info_border: Color32::from_rgb(0xC5, 0xDD, 0xF7),
    info_fg: Color32::from_rgb(0x00, 0x5F, 0xB8),
};

static DARK_PALETTE: FluentPalette = FluentPalette {
    bg_canvas: Color32::from_rgb(0x20, 0x20, 0x20),
    bg_rail: Color32::from_rgb(0x1C, 0x1C, 0x1C),
    bg_header: Color32::from_rgb(0x20, 0x20, 0x20),
    bg_card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
    bg_card_subtle: Color32::from_rgb(0x26, 0x26, 0x26),
    bg_control: Color32::from_rgb(0x36, 0x36, 0x36),
    bg_control_hover: Color32::from_rgb(0x3F, 0x3F, 0x3F),
    bg_control_active: Color32::from_rgb(0x2F, 0x2F, 0x2F),
    bg_nav_hover: white_alpha(15),
    bg_nav_selected: white_alpha(22),
    stroke_card: Color32::from_rgb(0x38, 0x38, 0x38),
    stroke_control: Color32::from_rgb(0x4A, 0x4A, 0x4A),
    divider: Color32::from_rgb(0x34, 0x34, 0x34),
    text_primary: Color32::WHITE,
    text_secondary: Color32::from_rgb(0xCE, 0xCE, 0xCE),
    text_muted: Color32::from_rgb(0x9A, 0x9A, 0x9A),
    accent: Color32::from_rgb(0x60, 0xCD, 0xFF),
    accent_hover: Color32::from_rgb(0x56, 0xBB, 0xE8),
    accent_active: Color32::from_rgb(0x4B, 0xA9, 0xD4),
    text_on_accent: Color32::BLACK,
    accent_disabled_bg: Color32::from_rgb(0x41, 0x41, 0x41),
    accent_disabled_stroke: Color32::from_rgb(0x4B, 0x4B, 0x4B),
    accent_disabled_fg: Color32::from_rgb(0x9A, 0x9A, 0x9A),
    control_disabled_bg: Color32::from_rgb(0x2E, 0x2E, 0x2E),
    control_disabled_stroke: Color32::from_rgb(0x3C, 0x3C, 0x3C),
    control_disabled_fg: Color32::from_rgb(0x7A, 0x7A, 0x7A),
    progress_track: Color32::from_rgb(0x40, 0x40, 0x40),
    toggle_off_border: Color32::from_rgb(0x9E, 0x9E, 0x9E),
    toggle_off_thumb: Color32::from_rgb(0xCE, 0xCE, 0xCE),
    warning_bg: Color32::from_rgb(0x43, 0x35, 0x19),
    warning_border: Color32::from_rgb(0x5C, 0x4A, 0x24),
    warning_icon: Color32::from_rgb(0xFC, 0xE1, 0x00),
    warning_fg: Color32::from_rgb(0xF5, 0xF5, 0xF5),
    success_bg: Color32::from_rgb(0x24, 0x3A, 0x26),
    success_border: Color32::from_rgb(0x34, 0x54, 0x37),
    success_fg: Color32::from_rgb(0x6C, 0xCB, 0x5F),
    danger_bg: Color32::from_rgb(0x44, 0x27, 0x26),
    danger_border: Color32::from_rgb(0x63, 0x39, 0x37),
    danger_fg: Color32::from_rgb(0xFF, 0x99, 0xA4),
    info_bg: Color32::from_rgb(0x1D, 0x35, 0x49),
    info_border: Color32::from_rgb(0x2C, 0x4E, 0x6B),
    info_fg: Color32::from_rgb(0x60, 0xCD, 0xFF),
};

pub fn palette(ctx: &egui::Context) -> &'static FluentPalette {
    if ctx.style().visuals.dark_mode {
        &DARK_PALETTE
    } else {
        &LIGHT_PALETTE
    }
}

/// Loads native Windows 11 `Segoe UI Variable` / `Segoe UI` into `egui::FontDefinitions`
/// while preserving symbol and built-in Cyrillic/glyph fallbacks.
pub fn load_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let regular_candidates = [
        r"C:\Windows\Fonts\SegUIVar.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
    ];
    let mut loaded_regular = false;
    for path in regular_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
            if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
                list.insert(0, "segoe_ui".to_owned());
            }
            loaded_regular = true;
            logger::info(&format!("Loaded system font: {path}"));
            break;
        }
    }
    if let Ok(sym_bytes) = std::fs::read(r"C:\Windows\Fonts\seguisym.ttf") {
        fonts.font_data.insert(
            "segoe_ui_symbol".to_owned(),
            Arc::new(FontData::from_owned(sym_bytes)),
        );
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            let idx = usize::from(loaded_regular).min(list.len());
            list.insert(idx, "segoe_ui_symbol".to_owned());
        }
    }
    if !loaded_regular {
        logger::warn("Could not load Segoe UI font; using built-in egui default font.");
    }

    let mut bold_family = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let semibold_candidates = [
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
    ];
    for path in semibold_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("segoe_ui_bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
            bold_family.insert(0, "segoe_ui_bold".to_owned());
            logger::info(&format!("Loaded system semibold/bold font: {path}"));
            break;
        }
    }

    fonts
        .families
        .insert(FontFamily::Name(BOLD_FAMILY_NAME.into()), bold_family);

    ctx.set_fonts(fonts);
}

#[allow(dead_code)]
pub fn detect_windows_dark_mode() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(personalize) =
        hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
    else {
        return false;
    };
    let apps_use_light: u32 = personalize.get_value("AppsUseLightTheme").unwrap_or(1);
    apps_use_light == 0
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    ctx.set_style_of(Theme::Light, build_style(&LIGHT_PALETTE, false));
    ctx.set_style_of(Theme::Dark, build_style(&DARK_PALETTE, true));

    let pref = match mode {
        ThemeMode::System => ThemePreference::System,
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    };
    ctx.set_theme(pref);
}

fn build_style(p: &FluentPalette, dark: bool) -> egui::Style {
    let mut style = egui::Style::default();

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(FONT_TITLE, FontFamily::Name(BOLD_FAMILY_NAME.into())),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(FONT_BODY, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(FONT_BUTTON, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(FONT_CAPTION, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(FONT_CAPTION, FontFamily::Monospace),
    );

    style.spacing.item_spacing = egui::vec2(SPACE_SM, SPACE_SM);
    style.spacing.button_padding = egui::vec2(SPACE_MD, 6.0);
    style.spacing.interact_size = egui::vec2(36.0, 28.0);
    style.spacing.indent = SPACE_LG;

    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };
    visuals.panel_fill = p.bg_canvas;
    visuals.window_fill = p.bg_card;
    visuals.faint_bg_color = p.bg_card_subtle;
    visuals.extreme_bg_color = p.bg_control;
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CONTAINER);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CONTAINER);
    visuals.window_stroke = Stroke::new(1.0_f32, p.stroke_card);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.text_on_accent);
    visuals.hyperlink_color = p.accent;
    visuals.slider_trailing_fill = true;

    let ctrl_radius = CornerRadius::same(RADIUS_CONTROL);

    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_card_subtle;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.divider);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = ctrl_radius;

    visuals.widgets.inactive.bg_fill = p.bg_control;
    visuals.widgets.inactive.weak_bg_fill = p.bg_control;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.stroke_control);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = ctrl_radius;

    visuals.widgets.hovered.bg_fill = p.bg_control_hover;
    visuals.widgets.hovered.weak_bg_fill = p.bg_control_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.stroke_control);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = ctrl_radius;

    visuals.widgets.active.bg_fill = p.bg_control_active;
    visuals.widgets.active.weak_bg_fill = p.bg_control_active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent_active);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.active.corner_radius = ctrl_radius;

    visuals.widgets.open.bg_fill = p.bg_control_hover;
    visuals.widgets.open.weak_bg_fill = p.bg_control_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = ctrl_radius;

    style.visuals = visuals;
    style
}

pub fn bold_text(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .size(size)
        .color(color)
        .family(FontFamily::Name(BOLD_FAMILY_NAME.into()))
}

pub fn card_frame(ctx: &egui::Context) -> egui::Frame {
    let p = palette(ctx);
    egui::Frame::new()
        .fill(p.bg_card)
        .stroke(Stroke::new(1.0_f32, p.stroke_card))
        .corner_radius(CornerRadius::same(RADIUS_CONTAINER))
        .inner_margin(Margin::same(SPACE_LG as i8))
}

pub fn subtle_card_frame(ctx: &egui::Context) -> egui::Frame {
    let p = palette(ctx);
    egui::Frame::new()
        .fill(p.bg_card_subtle)
        .stroke(Stroke::new(1.0_f32, p.stroke_card))
        .corner_radius(CornerRadius::same(RADIUS_CONTAINER))
        .inner_margin(Margin::same(SPACE_MD as i8))
}

/// Full-width primary WinUI 3 surface card ensuring consistent left-to-right width across views.
pub fn full_width_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let ctx = ui.ctx().clone();
    card_frame(&ctx).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add_contents(ui)
    })
}

/// Full-width secondary WinUI 3 nested/item card.
pub fn full_width_subtle_card<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let ctx = ui.ctx().clone();
    subtle_card_frame(&ctx).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add_contents(ui)
    })
}

#[allow(dead_code)]
pub fn primary_button<'a>(ctx: &egui::Context, text: &'a str) -> egui::Button<'a> {
    let p = palette(ctx);
    egui::Button::new(RichText::new(text).size(FONT_BUTTON).color(p.text_on_accent))
        .fill(p.accent)
        .stroke(Stroke::new(1.0_f32, p.accent_hover))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
}

/// Renders a Windows 11 Accent button using Regular `13.5px` text and clean WinUI 3
/// disabled tokens when `enabled == false` (no dark text on muddy teal).
pub fn add_primary_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let p = palette(ui.ctx());
    if enabled {
        ui.scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = p.accent;
            widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.accent_hover);
            widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_on_accent);
            widgets.hovered.weak_bg_fill = p.accent_hover;
            widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent_hover);
            widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text_on_accent);
            widgets.active.weak_bg_fill = p.accent_active;
            widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent_active);
            widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text_on_accent);
            ui.add(
                egui::Button::new(RichText::new(text).size(FONT_BUTTON).color(p.text_on_accent))
                    .corner_radius(CornerRadius::same(RADIUS_CONTROL)),
            )
        })
        .inner
    } else {
        ui.add_enabled_ui(false, |ui| {
            ui.set_opacity(1.0);
            ui.add(
                egui::Button::new(
                    RichText::new(text)
                        .size(FONT_BUTTON)
                        .color(p.accent_disabled_fg),
                )
                .fill(p.accent_disabled_bg)
                .stroke(Stroke::new(1.0_f32, p.accent_disabled_stroke))
                .corner_radius(CornerRadius::same(RADIUS_CONTROL)),
            )
        })
        .inner
    }
}

/// Standard WinUI 3 secondary button relying on `build_style` widget states
/// so hover/active feedback and enabled contrast remain crisp across themes.
pub fn secondary_button<'a>(ctx: &egui::Context, text: &'a str) -> egui::Button<'a> {
    let p = palette(ctx);
    egui::Button::new(RichText::new(text).size(FONT_BUTTON).color(p.text_primary))
        .corner_radius(CornerRadius::same(RADIUS_CONTROL))
}

/// Renders a Windows 11 standard secondary button with proper WinUI 3 disabled surface/text tokens.
pub fn add_secondary_button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    let p = palette(ui.ctx());
    if enabled {
        ui.add(secondary_button(ui.ctx(), text))
    } else {
        ui.add_enabled_ui(false, |ui| {
            ui.set_opacity(1.0);
            ui.add(
                egui::Button::new(
                    RichText::new(text)
                        .size(FONT_BUTTON)
                        .color(p.control_disabled_fg),
                )
                .fill(p.control_disabled_bg)
                .stroke(Stroke::new(1.0_f32, p.control_disabled_stroke))
                .corner_radius(CornerRadius::same(RADIUS_CONTROL)),
            )
        })
        .inner
    }
}

pub fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(FONT_CAPTION).color(fg));
        });
}

pub fn subtle_version_badge(ui: &mut egui::Ui, text: &str) {
    let p = palette(ui.ctx());
    egui::Frame::new()
        .fill(p.bg_control)
        .stroke(Stroke::new(1.0_f32, p.stroke_card))
        .corner_radius(CornerRadius::same(RADIUS_PILL))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(p.text_secondary));
        });
}

pub fn section_header(ui: &mut egui::Ui, title: &str, subtitle: Option<&str>) {
    let p = palette(ui.ctx());
    ui.label(bold_text(title, FONT_TITLE, p.text_primary));
    if let Some(sub) = subtitle {
        ui.add_space(2.0);
        ui.label(RichText::new(sub).size(FONT_BODY).color(p.text_secondary));
    }
    ui.add_space(SPACE_MD);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavIcon {
    Updates,
    IsoRecovery,
    History,
    Maintenance,
    Settings,
}

fn draw_nav_icon(painter: &egui::Painter, center: Pos2, icon: NavIcon, color: Color32) {
    let stroke = Stroke::new(1.4_f32, color);
    match icon {
        NavIcon::Updates => {
            let r = 6.0;
            // Top-left to top-right arc + bottom-right to bottom-left arc
            let mut top_pts = Vec::with_capacity(9);
            let mut bot_pts = Vec::with_capacity(9);
            for i in 0..=8 {
                let t = i as f32 / 8.0;
                let a_top = -std::f32::consts::PI * 0.85 + t * (std::f32::consts::PI * 0.72);
                top_pts.push(Pos2::new(center.x + r * a_top.cos(), center.y + r * a_top.sin()));
                let a_bot = std::f32::consts::PI * 0.15 + t * (std::f32::consts::PI * 0.72);
                bot_pts.push(Pos2::new(center.x + r * a_bot.cos(), center.y + r * a_bot.sin()));
            }
            painter.add(egui::Shape::line(top_pts, stroke));
            painter.add(egui::Shape::line(bot_pts, stroke));
            // Arrowhead at right-top
            let tip_t = Pos2::new(center.x + 5.5, center.y - 2.3);
            painter.line_segment([tip_t, Pos2::new(tip_t.x - 3.2, tip_t.y - 0.6)], stroke);
            painter.line_segment([tip_t, Pos2::new(tip_t.x + 0.5, tip_t.y - 3.2)], stroke);
            // Arrowhead at left-bottom
            let tip_b = Pos2::new(center.x - 5.5, center.y + 2.3);
            painter.line_segment([tip_b, Pos2::new(tip_b.x + 3.2, tip_b.y + 0.6)], stroke);
            painter.line_segment([tip_b, Pos2::new(tip_b.x - 0.5, tip_b.y + 3.2)], stroke);
        }
        NavIcon::IsoRecovery => {
            painter.circle_stroke(center, 6.5, stroke);
            painter.circle_stroke(center, 2.2, stroke);
            painter.line_segment(
                [
                    Pos2::new(center.x - 3.6, center.y - 3.6),
                    Pos2::new(center.x - 1.8, center.y - 1.8),
                ],
                Stroke::new(1.1_f32, color),
            );
        }
        NavIcon::History => {
            painter.circle_stroke(center, 6.2, stroke);
            painter.line_segment([center, Pos2::new(center.x, center.y - 3.6)], stroke);
            painter.line_segment([center, Pos2::new(center.x + 2.8, center.y + 1.4)], stroke);
        }
        NavIcon::Maintenance => {
            // Shield outline
            let top = Pos2::new(center.x, center.y - 6.5);
            let tl = Pos2::new(center.x - 5.2, center.y - 4.4);
            let bl = Pos2::new(center.x - 4.6, center.y + 1.5);
            let bot = Pos2::new(center.x, center.y + 6.5);
            let br = Pos2::new(center.x + 4.6, center.y + 1.5);
            let tr = Pos2::new(center.x + 5.2, center.y - 4.4);
            painter.add(egui::Shape::closed_line(vec![top, tr, br, bot, bl, tl], stroke));
            // Checkmark inside shield
            painter.add(egui::Shape::line(
                vec![
                    Pos2::new(center.x - 2.3, center.y + 0.2),
                    Pos2::new(center.x - 0.4, center.y + 2.1),
                    Pos2::new(center.x + 2.8, center.y - 1.8),
                ],
                stroke,
            ));
        }
        NavIcon::Settings => {
            painter.circle_stroke(center, 2.5, stroke);
            painter.circle_stroke(center, 5.2, Stroke::new(1.2_f32, color));
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let inner = Pos2::new(center.x + 4.8 * angle.cos(), center.y + 4.8 * angle.sin());
                let outer = Pos2::new(center.x + 6.9 * angle.cos(), center.y + 6.9 * angle.sin());
                painter.line_segment([inner, outer], Stroke::new(1.5_f32, color));
            }
        }
    }
}

/// Renders a Windows 11 NavigationView list item with a monochrome vector icon,
/// subtle pill highlight, and a thin 3px left accent indicator bar.
pub fn nav_rail_item(
    ui: &mut egui::Ui,
    icon: NavIcon,
    label: &str,
    selected: bool,
) -> egui::Response {
    let p = palette(ui.ctx());
    let desired_size = egui::vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(desired_size, egui::Sense::click());

    if ui.is_rect_visible(rect) {
        let bg = if selected {
            p.bg_nav_selected
        } else if response.hovered() {
            p.bg_nav_hover
        } else {
            Color32::TRANSPARENT
        };

        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), bg);

        if selected {
            let indicator = Rect::from_min_size(
                Pos2::new(rect.left() + 2.0, rect.center().y - 8.0),
                Vec2::new(3.0, 16.0),
            );
            ui.painter()
                .rect_filled(indicator, CornerRadius::same(2), p.accent);
        }

        let fg_color = if selected || response.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        };

        let icon_center = Pos2::new(rect.left() + 20.0, rect.center().y);
        draw_nav_icon(ui.painter(), icon_center, icon, fg_color);

        let family = if selected {
            FontFamily::Name(BOLD_FAMILY_NAME.into())
        } else {
            FontFamily::Proportional
        };
        let galley = ui.painter().layout_no_wrap(
            label.to_owned(),
            FontId::new(FONT_BODY, family),
            fg_color,
        );
        ui.painter().galley(
            Pos2::new(rect.left() + 38.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg_color,
        );
    }

    response
}

/// Native Windows 11 pill toggle switch (`40x20`).
pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let desired_size = Vec2::new(40.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let p = palette(ui.ctx());
        let anim = ui.ctx().animate_bool_responsive(response.id, *on);
        let radius = CornerRadius::same(10);

        if *on {
            let fill = if response.hovered() {
                p.accent_hover
            } else {
                p.accent
            };
            ui.painter().rect_filled(rect, radius, fill);
        } else {
            let fill = if response.hovered() {
                p.bg_control_hover
            } else {
                Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, radius, fill);
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, p.toggle_off_border),
                StrokeKind::Inside,
            );
        }

        let knob_radius = if response.is_pointer_button_down_on() {
            6.5
        } else if response.hovered() {
            6.2
        } else {
            5.8
        };
        let left_x = rect.left() + 10.0;
        let right_x = rect.right() - 10.0;
        let knob_x = egui::lerp(left_x..=right_x, anim);
        let knob_color = if *on {
            p.text_on_accent
        } else {
            p.toggle_off_thumb
        };
        ui.painter()
            .circle_filled(Pos2::new(knob_x, rect.center().y), knob_radius, knob_color);
    }

    response
}

/// Single-line row placing `left_ui` and `right_ui` on a single height-bounded horizontal
/// centerline via `egui::Sides`, reserving right-side controls first with zero vertical gaps.
pub fn single_line_sides(
    ui: &mut egui::Ui,
    left_ui: impl FnOnce(&mut egui::Ui),
    right_ui: impl FnOnce(&mut egui::Ui),
) {
    let h = ui.spacing().interact_size.y;
    single_line_sides_height(ui, h, left_ui, right_ui);
}

/// Height-bounded single-line row (`egui::Sides`) with explicit row height.
pub fn single_line_sides_height(
    ui: &mut egui::Ui,
    height: f32,
    left_ui: impl FnOnce(&mut egui::Ui),
    right_ui: impl FnOnce(&mut egui::Ui),
) {
    egui::Sides::new()
        .height(height)
        .shrink_left()
        .spacing(SPACE_MD)
        .show(ui, left_ui, right_ui);
}

/// Multi-line action row that lays out right-side controls in a height-bounded child rect FIRST
/// (never consuming remaining viewport height), then constrains left-side wrapping content to
/// the exact remaining width.
pub fn multiline_action_row(
    ui: &mut egui::Ui,
    left_ui: impl FnOnce(&mut egui::Ui),
    right_ui: impl FnOnce(&mut egui::Ui),
) {
    let full_rect = ui.available_rect_before_wrap();
    let row_min_h = ui.spacing().interact_size.y.max(30.0);
    let right_max = Rect::from_min_max(
        full_rect.min,
        Pos2::new(full_rect.max.x, full_rect.min.y + row_min_h),
    );

    let mut right_child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_max)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui(&mut right_child);
    let right_rect = right_child.min_rect();

    let left_w = (full_rect.width() - right_rect.width() - SPACE_MD).max(80.0);
    let left_max = Rect::from_min_size(full_rect.min, Vec2::new(left_w, 0.0));
    let mut left_child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left_max)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    left_child.set_min_width(left_w);
    left_child.set_max_width(left_w);
    left_ui(&mut left_child);
    let left_rect = left_child.min_rect();

    ui.advance_cursor_after_rect(left_rect | right_rect);
}

/// Renders a Settings toggle row reserving exact space on the right for the Win11 pill switch
/// and `On`/`Off` caption before laying out wrapping left-hand text.
pub fn setting_toggle_row(
    ui: &mut egui::Ui,
    on: &mut bool,
    label: &str,
    on_label: &str,
    off_label: &str,
) -> egui::Response {
    let p = palette(ui.ctx());
    let mut toggle_resp: Option<egui::Response> = None;

    multiline_action_row(
        ui,
        |ui| {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(RichText::new(label).size(FONT_BODY).color(p.text_primary)).wrap(),
            );
        },
        |ui| {
            let resp = toggle_switch(ui, on);
            ui.add_space(SPACE_SM);
            ui.label(
                RichText::new(if *on { on_label } else { off_label })
                    .size(FONT_CAPTION)
                    .color(if *on { p.text_primary } else { p.text_secondary }),
            );
            toggle_resp = Some(resp);
        },
    );

    toggle_resp.expect("toggle_switch always runs inside setting_toggle_row")
}

/// Sleek WinUI 3 `6px` progress bar (determinate or indeterminate) with optional cleanly-aligned
/// percentage label beside the track (never squished inside the bar at `0%`).
pub fn progress_bar(ui: &mut egui::Ui, fraction: Option<f32>, show_pct_beside: bool) {
    let p = palette(ui.ctx());
    let pct_slot = if show_pct_beside { 46.0 } else { 0.0 };
    let gap = if show_pct_beside { SPACE_SM } else { 0.0 };
    let total_w = ui.available_width().max(60.0);
    let track_w = (total_w - pct_slot - gap).max(40.0);

    ui.horizontal(|ui| {
        paint_progress_track(ui, track_w, 6.0, fraction);
        if show_pct_beside {
            ui.add_space(gap);
            let pct_text = match fraction {
                Some(f) => format!("{:.0}%", (f.clamp(0.0, 1.0)) * 100.0),
                None => "···".to_string(),
            };
            ui.allocate_ui_with_layout(
                Vec2::new(pct_slot, 18.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.label(
                        RichText::new(pct_text)
                            .size(FONT_CAPTION)
                            .color(p.text_secondary),
                    );
                },
            );
        }
    });
}

/// Compact `6px` progress bar of fixed width for the global top header bar.
pub fn progress_bar_compact(ui: &mut egui::Ui, width: f32, fraction: Option<f32>) {
    paint_progress_track(ui, width, 6.0, fraction);
}

fn paint_progress_track(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    fraction: Option<f32>,
) {
    let p = palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }

    let radius = CornerRadius::same((height * 0.5).round() as u8);
    ui.painter().rect_filled(rect, radius, p.progress_track);

    match fraction {
        Some(raw_f) => {
            let f = raw_f.clamp(0.0, 1.0);
            if f > 0.001 {
                let fill_w = (rect.width() * f).clamp(height, rect.width());
                let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
                ui.painter().rect_filled(fill_rect, radius, p.accent);
            }
        }
        None => {
            let t = ui.ctx().input(|i| i.time);
            let cycle = (t * 0.75).fract() as f32;
            let bar_w = (rect.width() * 0.30).max(16.0);
            let travel = rect.width() + bar_w;
            let raw_start = rect.left() - bar_w + travel * cycle;
            let clipped_left = raw_start.max(rect.left());
            let clipped_right = (raw_start + bar_w).min(rect.right());
            if clipped_right > clipped_left {
                let seg = Rect::from_min_max(
                    Pos2::new(clipped_left, rect.top()),
                    Pos2::new(clipped_right, rect.bottom()),
                );
                ui.painter().rect_filled(seg, radius, p.accent);
            }
            ui.ctx().request_repaint();
        }
    }
}

/// Crisp vector caution triangle icon for Win11 InfoBar.
pub fn caution_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), egui::Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let c = rect.center();
    let stroke = Stroke::new(1.5_f32, color);
    let top = Pos2::new(c.x, rect.top() + 2.0);
    let bl = Pos2::new(rect.left() + 1.5, rect.bottom() - 2.0);
    let br = Pos2::new(rect.right() - 1.5, rect.bottom() - 2.0);
    ui.painter()
        .add(egui::Shape::closed_line(vec![top, br, bl], stroke));
    ui.painter().line_segment(
        [Pos2::new(c.x, c.y - 2.5), Pos2::new(c.x, c.y + 2.0)],
        stroke,
    );
    ui.painter()
        .circle_filled(Pos2::new(c.x, c.y + 4.5), 1.0, color);
}

/// Compact Win11-style `×` dismiss icon button for InfoBars and banners.
pub fn close_icon_button(ui: &mut egui::Ui, tooltip: &str) -> egui::Response {
    let p = palette(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        if response.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(RADIUS_CONTROL),
                p.bg_nav_hover,
            );
        }
        let c = rect.center();
        let d = 4.0;
        let stroke = Stroke::new(1.5_f32, p.text_primary);
        ui.painter()
            .line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
        ui.painter()
            .line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], stroke);
    }
    response.on_hover_text(tooltip)
}
