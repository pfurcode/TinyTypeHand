use egui::{
    epaint::Shadow, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Frame, Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    TextStyle, Ui, Vec2,
};
use std::sync::Arc;

// ── Palette ──────────────────────────────────────────────────────────────────

pub const BG_SIDEBAR: Color32 = Color32::from_rgb(17, 17, 21);
pub const BG_CANVAS: Color32 = Color32::from_rgb(22, 22, 27);
pub const BG_CARD: Color32 = Color32::from_rgb(30, 30, 37);
pub const BG_SURFACE: Color32 = Color32::from_rgb(38, 38, 47);
pub const BG_SURFACE_HOVER: Color32 = Color32::from_rgb(47, 47, 58);
pub const BG_INPUT: Color32 = Color32::from_rgb(24, 24, 30);

/// Constructs a valid premultiplied `Color32` from unmultiplied sRGBA bytes in `const` context.
pub const fn rgba_premul(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let a32 = a as u32;
    Color32::from_rgba_premultiplied(
        ((r as u32 * a32 + 127) / 255) as u8,
        ((g as u32 * a32 + 127) / 255) as u8,
        ((b as u32 * a32 + 127) / 255) as u8,
        a,
    )
}

/// Applies an opacity `alpha` to an opaque RGB `Color32`, returning a valid
/// premultiplied `Color32` safe for transparent dark-glass overlays.
pub const fn with_alpha_premul(base: Color32, alpha: u8) -> Color32 {
    rgba_premul(base.r(), base.g(), base.b(), alpha)
}

pub const BORDER_SUBTLE: Color32 = rgba_premul(255, 255, 255, 16);
pub const BORDER_CARD: Color32 = rgba_premul(255, 255, 255, 24);
pub const BORDER_STRONG: Color32 = rgba_premul(255, 255, 255, 44);

pub const GLASS_BG: Color32 = rgba_premul(22, 22, 27, 240);
pub const GLASS_TRAY_BG: Color32 = rgba_premul(22, 22, 27, 238);
pub const GLASS_BORDER: Color32 = rgba_premul(255, 255, 255, 36);
pub const GLASS_HOVER_FILL: Color32 = rgba_premul(255, 255, 255, 26);
pub const GLASS_ACTIVE_FILL: Color32 = rgba_premul(255, 255, 255, 42);

pub const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(167, 139, 250);
pub const ACCENT_SOFT: Color32 = rgba_premul(139, 92, 246, 38);
pub const ACCENT_PILL_FILL: Color32 = rgba_premul(139, 92, 246, 62);
pub const SELECTION_FILL: Color32 = rgba_premul(139, 92, 246, 100);
pub const ACCENT_BORDER: Color32 = rgba_premul(167, 139, 250, 90);
pub const ACCENT_SOFT_BORDER: Color32 = rgba_premul(167, 139, 250, 75);
pub const ACCENT_PILL_BORDER: Color32 = rgba_premul(167, 139, 250, 165);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(154, 112, 250);
/// High-contrast solid violet for primary CTA buttons with crisp white text (WCAG AA > 5:1).
pub const ACCENT_FILL: Color32 = Color32::from_rgb(124, 77, 238);
pub const ACCENT_FILL_HOVER: Color32 = Color32::from_rgb(138, 92, 248);
pub const ACCENT_FILL_ACTIVE: Color32 = Color32::from_rgb(109, 64, 224);

pub const SPOTLIGHT_ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
pub const SPOTLIGHT_SOFT: Color32 = rgba_premul(56, 189, 248, 95);
pub const SPOTLIGHT_BORDER: Color32 = rgba_premul(56, 189, 248, 165);

pub const HIGHLIGHTER_ACCENT: Color32 = Color32::from_rgb(255, 204, 0);
pub const HIGHLIGHTER_BORDER: Color32 = rgba_premul(255, 204, 0, 155);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 242, 247);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(174, 174, 192);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(142, 142, 160);

pub const WARNING: Color32 = Color32::from_rgb(255, 159, 10);
pub const WARNING_HOVER: Color32 = Color32::from_rgb(255, 176, 46);
pub const WARNING_ACTIVE: Color32 = Color32::from_rgb(235, 140, 4);
pub const WARNING_SOFT: Color32 = rgba_premul(255, 159, 10, 26);
pub const WARNING_BORDER: Color32 = rgba_premul(255, 159, 10, 110);
pub const WARNING_CARD_SOFT: Color32 = rgba_premul(255, 159, 10, 22);
pub const WARNING_CARD_BORDER: Color32 = rgba_premul(255, 159, 10, 85);
pub const DARK_ON_BRIGHT: Color32 = Color32::from_rgb(20, 16, 10);

pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const SUCCESS_SOFT: Color32 = rgba_premul(52, 211, 153, 36);
pub const SUCCESS_BORDER: Color32 = rgba_premul(52, 211, 153, 110);

pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const DANGER_BG: Color32 = Color32::from_rgb(58, 28, 34);
pub const DANGER_BG_HOVER: Color32 = Color32::from_rgb(76, 34, 42);
pub const DANGER_BG_ACTIVE: Color32 = Color32::from_rgb(92, 38, 48);
pub const DANGER_SOFT: Color32 = rgba_premul(248, 113, 113, 28);
pub const DANGER_BORDER: Color32 = rgba_premul(248, 113, 113, 95);
pub const DANGER_PILL_BORDER: Color32 = rgba_premul(248, 113, 113, 185);

// ── Platform-Accurate Shortcut Labels ────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutPlatform {
    MacOs,
    Windows,
    Other,
}

impl ShortcutPlatform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Other
        }
    }
}

pub const fn undo_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘Z",
        ShortcutPlatform::Windows | ShortcutPlatform::Other => "Ctrl+Z",
    }
}

pub const fn redo_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⇧⌘Z",
        ShortcutPlatform::Windows | ShortcutPlatform::Other => "Ctrl+Shift+Z",
    }
}

pub const fn save_board_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘S",
        ShortcutPlatform::Windows | ShortcutPlatform::Other => "Ctrl+S",
    }
}

pub const fn arrow_drag_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘+Drag",
        ShortcutPlatform::Windows | ShortcutPlatform::Other => "Ctrl+Drag",
    }
}

pub const fn pin_label_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⇧+Enter",
        ShortcutPlatform::Windows | ShortcutPlatform::Other => "Shift+Enter",
    }
}

pub const fn overlay_clear_shortcut_for(platform: ShortcutPlatform) -> Option<&'static str> {
    match platform {
        ShortcutPlatform::MacOs => Some("⌘⌫"),
        ShortcutPlatform::Windows => Some("Ctrl+Backspace"),
        ShortcutPlatform::Other => None,
    }
}

pub const fn undo_shortcut() -> &'static str {
    undo_shortcut_for(ShortcutPlatform::current())
}

pub const fn redo_shortcut() -> &'static str {
    redo_shortcut_for(ShortcutPlatform::current())
}

pub const fn save_board_shortcut() -> &'static str {
    save_board_shortcut_for(ShortcutPlatform::current())
}

pub const fn arrow_drag_shortcut() -> &'static str {
    arrow_drag_shortcut_for(ShortcutPlatform::current())
}

pub const fn pin_label_shortcut() -> &'static str {
    pin_label_shortcut_for(ShortcutPlatform::current())
}

pub const fn overlay_clear_shortcut() -> Option<&'static str> {
    overlay_clear_shortcut_for(ShortcutPlatform::current())
}

/// Formats an overlay shortcut label using native OS conventions
/// (e.g. macOS: `"⌘L"`, `"⇧Tab"`, `"⇧⌘Z"`; Windows/Linux: `"Ctrl+L"`, `"Shift+Tab"`, `"Ctrl+Shift+Z"`).
pub fn format_shortcut_for_platform(
    platform: ShortcutPlatform,
    cmd: bool,
    shift: bool,
    key: &str,
) -> String {
    match platform {
        ShortcutPlatform::MacOs => {
            let mut out = String::new();
            if shift {
                out.push('⇧');
            }
            if cmd {
                out.push('⌘');
            }
            out.push_str(key);
            out
        }
        ShortcutPlatform::Windows | ShortcutPlatform::Other => {
            let mut parts = Vec::with_capacity(3);
            if cmd {
                parts.push("Ctrl");
            }
            if shift {
                parts.push("Shift");
            }
            parts.push(key);
            parts.join("+")
        }
    }
}

/// Formats a shortcut label for the current OS platform.
pub fn format_shortcut(cmd: bool, shift: bool, key: &str) -> String {
    format_shortcut_for_platform(ShortcutPlatform::current(), cmd, shift, key)
}

// ── Context Theme & System Fonts ─────────────────────────────────────────────

pub fn configure_context(ctx: &egui::Context) {
    install_system_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size = Vec2::new(32.0, 26.0);
    style.spacing.scroll = egui::style::ScrollStyle::floating();

    style.text_styles = [
        (TextStyle::Heading, FontId::new(20.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
    ]
    .into();

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_CANVAS;
    v.window_fill = BG_CARD;
    v.faint_bg_color = Color32::from_rgb(26, 26, 33);
    v.extreme_bg_color = BG_INPUT;
    v.code_bg_color = BG_INPUT;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.hyperlink_color = ACCENT_BRIGHT;
    v.selection.bg_fill = SELECTION_FILL;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);

    v.widgets.noninteractive.bg_fill = BG_CARD;
    v.widgets.noninteractive.weak_bg_fill = BG_CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    v.widgets.inactive.bg_fill = BG_SURFACE;
    v.widgets.inactive.weak_bg_fill = BG_SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_CARD);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = ACCENT;
    v.widgets.active.weak_bg_fill = ACCENT;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.active.expansion = 0.0;

    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    v.window_shadow = v.popup_shadow;
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.window_corner_radius = CornerRadius::same(10);

    style.visuals = v;
    ctx.set_style(style);
}

/// Applies the dark-glass TinyTypeHand design language to the transparent
/// floating toolbar's `egui::Context` (tooltips, floating scrollbars, inputs,
/// selection, and focus contrast) without overwriting transparent panel fills.
pub fn configure_toolbar_context(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.tooltip_width = 320.0;

    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = BG_CARD;
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.window_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = BG_INPUT;
    v.code_bg_color = BG_INPUT;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.hyperlink_color = ACCENT_BRIGHT;
    v.selection.bg_fill = rgba_premul(139, 92, 246, 105);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);

    v.widgets.noninteractive.bg_fill = BG_CARD;
    v.widgets.noninteractive.weak_bg_fill = BG_CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    v.widgets.inactive.bg_fill = BG_SURFACE;
    v.widgets.inactive.weak_bg_fill = BG_SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_CARD);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);

    v.widgets.hovered.bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = ACCENT_FILL;
    v.widgets.active.weak_bg_fill = ACCENT_FILL;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BRIGHT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.active.expansion = 0.0;

    v.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(130),
    };
    v.window_shadow = v.popup_shadow;

    style.visuals = v;
    ctx.set_style(style);
}

fn read_valid_font(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    // Validate with ab_glyph before handing to egui/epaint (epaint panics on corrupt fonts).
    ab_glyph::FontRef::try_from_slice(&bytes).ok()?;
    Some(bytes)
}

#[cfg(target_os = "windows")]
fn windows_fonts_dir() -> std::path::PathBuf {
    std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"))
        .join("Fonts")
}

pub(crate) fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    #[cfg(target_os = "windows")]
    {
        let dir = windows_fonts_dir();
        for name in ["segoeui.ttf", "arial.ttf", "calibri.ttf"] {
            if let Some(bytes) = read_valid_font(&dir.join(name)) {
                fonts
                    .font_data
                    .insert("system_ui".into(), Arc::new(FontData::from_owned(bytes)));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.insert(0, "system_ui".into());
                }
                break;
            }
        }
        // Segoe UI Symbol provides arrows (`→`, `↓`) and UI symbols missing from Segoe UI.
        if let Some(bytes) = read_valid_font(&dir.join("seguisym.ttf")) {
            fonts
                .font_data
                .insert("system_sym".into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                let pos = usize::from(fam.first().is_some_and(|n| n == "system_ui"));
                fam.insert(pos, "system_sym".into());
            }
        }
        for name in ["consola.ttf", "CascadiaMono.ttf", "cour.ttf", "lucon.ttf"] {
            if let Some(bytes) = read_valid_font(&dir.join(name)) {
                fonts
                    .font_data
                    .insert("system_mono".into(), Arc::new(FontData::from_owned(bytes)));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.insert(0, "system_mono".into());
                }
                break;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let ui_candidates: &[&str] = &[
            #[cfg(target_os = "macos")]
            "/System/Library/Fonts/SFNS.ttf",
            #[cfg(target_os = "macos")]
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            #[cfg(not(target_os = "macos"))]
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
            #[cfg(not(target_os = "macos"))]
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ];
        for path in ui_candidates {
            if let Some(bytes) = read_valid_font(std::path::Path::new(path)) {
                fonts
                    .font_data
                    .insert("system_ui".into(), Arc::new(FontData::from_owned(bytes)));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.insert(0, "system_ui".into());
                }
                break;
            }
        }

        let mono_candidates: &[&str] = &[
            #[cfg(target_os = "macos")]
            "/System/Library/Fonts/SFNSMono.ttf",
            #[cfg(not(target_os = "macos"))]
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ];
        for path in mono_candidates {
            if let Some(bytes) = read_valid_font(std::path::Path::new(path)) {
                fonts
                    .font_data
                    .insert("system_mono".into(), Arc::new(FontData::from_owned(bytes)));
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.insert(0, "system_mono".into());
                }
                break;
            }
        }
    }

    ctx.set_fonts(fonts);
}

// ── Layout Helpers ───────────────────────────────────────────────────────────

pub fn section_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(
        RichText::new(title)
            .size(22.0)
            .strong()
            .color(TEXT_PRIMARY),
    );
    if !subtitle.is_empty() {
        ui.add_space(2.0);
        ui.label(RichText::new(subtitle).size(13.0).color(TEXT_SECONDARY));
    }
    ui.add_space(16.0);
}

pub fn card_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .strong()
            .color(TEXT_MUTED),
    );
    ui.add_space(6.0);
}

pub fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(BG_CARD)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, BORDER_CARD))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

pub fn card_divider(ui: &mut Ui) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
    ui.add_space(6.0);
}

pub fn setting_row(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    right: impl FnOnce(&mut Ui),
) {
    setting_row_reserved(ui, title, subtitle, 136.0, right);
}

/// Renders a label+subtitle on the left and a control on the right, reserving
/// `right_width` pixels for the right control (plus a 16 px gutter). Stacks
/// vertically if the available width cannot comfortably fit both columns.
pub fn setting_row_reserved(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    right_width: f32,
    right: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_width();
    let gutter = 16.0;
    let min_left = 150.0;
    if avail < right_width + min_left + gutter {
        ui.vertical(|ui| {
            ui.set_max_width(avail);
            ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
            if let Some(sub) = subtitle {
                ui.add_space(1.0);
                ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::left_to_right(Align::Center), right);
        });
    } else {
        let left_max = (avail - right_width - gutter).max(min_left);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(left_max);
                ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
                if let Some(sub) = subtitle {
                    ui.add_space(1.0);
                    ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        });
    }
}

/// Like `setting_row`, but explicitly reserves `right_width` for wide controls
/// (sliders, segmented pickers) and stacks the control beneath the label when
/// the card width is below `min_side_by_side_width` so titles and controls
/// never collide or clip.
pub fn setting_row_wide(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    right_width: f32,
    min_side_by_side_width: f32,
    right: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_width();
    let gutter = 16.0;
    if avail < min_side_by_side_width.max(right_width + 160.0 + gutter) {
        ui.vertical(|ui| {
            ui.set_max_width(avail);
            ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
            if let Some(sub) = subtitle {
                ui.add_space(1.0);
                ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::left_to_right(Align::Center), right);
        });
    } else {
        let left_max = (avail - right_width - gutter).max(160.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(left_max);
                ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
                if let Some(sub) = subtitle {
                    ui.add_space(1.0);
                    ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        });
    }
}

/// Responsive amber warning banner with a right-aligned CTA button that never
/// overlaps the message text at narrow window widths.
pub fn warning_banner(ui: &mut Ui, title: &str, body: &str, button_label: &str) -> bool {
    let mut clicked = false;
    Frame::NONE
        .fill(WARNING_SOFT)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, WARNING_BORDER))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            let avail = ui.available_width();
            ui.set_width(avail);
            let btn_galley = ui.painter().layout_no_wrap(
                button_label.to_string(),
                FontId::proportional(12.5),
                DARK_ON_BRIGHT,
            );
            let btn_reserve = (btn_galley.size().x + 32.0).max(120.0);
            let gutter = 16.0;

            let draw_btn = |ui: &mut Ui| -> bool {
                styled_action_button(
                    ui,
                    RichText::new(button_label)
                        .size(12.5)
                        .strong()
                        .color(DARK_ON_BRIGHT),
                    30.0,
                    WARNING,
                    Stroke::NONE,
                    WARNING_HOVER,
                    Stroke::new(1.0_f32, rgba_premul(255, 255, 255, 90)),
                    WARNING_ACTIVE,
                    Stroke::new(1.0_f32, Color32::WHITE),
                )
                .clicked()
            };

            if avail < btn_reserve + 180.0 + gutter {
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).size(13.5).strong().color(WARNING));
                    ui.add_space(2.0);
                    ui.label(RichText::new(body).size(12.0).color(TEXT_SECONDARY));
                    ui.add_space(10.0);
                    if draw_btn(ui) {
                        clicked = true;
                    }
                });
            } else {
                let left_max = (avail - btn_reserve - gutter).max(180.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width(left_max);
                        ui.label(RichText::new(title).size(13.5).strong().color(WARNING));
                        ui.add_space(2.0);
                        ui.label(RichText::new(body).size(12.0).color(TEXT_SECONDARY));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if draw_btn(ui) {
                            clicked = true;
                        }
                    });
                });
            }
        });
    clicked
}

/// Truncates `text` with `"…"` so its rendered width in `font` stays within
/// `max_width` pixels.
pub fn truncate_text_to_width(
    painter: &egui::Painter,
    text: &str,
    font: &FontId,
    max_width: f32,
) -> String {
    if max_width <= 8.0 {
        return String::new();
    }
    let full = painter.layout_no_wrap(text.to_string(), font.clone(), TEXT_PRIMARY);
    if full.size().x <= max_width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let w = painter
            .layout_no_wrap(candidate, font.clone(), TEXT_PRIMARY)
            .size()
            .x;
        if w <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    let trimmed = out.trim_end().to_string();
    out = trimmed;
    out.push('…');
    out
}

/// Compact non-stretching status / tag pill safe inside any layout direction.
pub fn pill(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    border: Color32,
    text_color: Color32,
    font_size: f32,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(font_size), text_color);
    let size = Vec2::new(
        (galley.size().x + 16.0).ceil(),
        (galley.size().y + 8.0).max(22.0).ceil(),
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same((rect.height() * 0.5).min(10.0).round() as u8);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, bg);
        if border != Color32::TRANSPARENT {
            painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        let text_pos = rect.center() - galley.size() * 0.5;
        painter.galley(text_pos, galley, text_color);
    }
    resp
}

/// Fixed-height compact monospace value badge for sliders, safe inside RTL rows.
pub fn value_badge(ui: &mut Ui, text: &str, min_width: f32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::monospace(12.0), TEXT_PRIMARY);
    let size = Vec2::new((galley.size().x + 14.0).max(min_width).ceil(), 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), BG_SURFACE);
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, BORDER_CARD),
            StrokeKind::Inside,
        );
        let text_pos = rect.center() - galley.size() * 0.5;
        painter.galley(text_pos, galley, TEXT_PRIMARY);
    }
    resp
}

/// Draws a slider paired with a compact monospace value badge strictly
/// left-to-right (`[slider] [badge]`) regardless of parent layout direction.
pub fn slider_with_value(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    slider_width: f32,
    value_text: &str,
    badge_min_width: f32,
) -> Response {
    let badge_galley = ui
        .painter()
        .layout_no_wrap(value_text.to_string(), FontId::monospace(12.0), TEXT_PRIMARY);
    let badge_w = (badge_galley.size().x + 14.0).max(badge_min_width).ceil();
    let gap = 10.0;
    let total_size = Vec2::new(slider_width + gap + badge_w, 24.0);

    ui.allocate_ui_with_layout(total_size, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let resp = styled_slider(ui, value, range, slider_width);
        value_badge(ui, value_text, badge_min_width);
        resp
    })
    .inner
}

// ── Custom Controls ──────────────────────────────────────────────────────────

/// Draws a crisp, WCAG-visible keyboard focus ring around any rounded control.
pub fn draw_focus_ring(painter: &egui::Painter, rect: Rect, radius: u8) {
    let halo_r = radius.saturating_add(3);
    painter.rect_stroke(
        rect.expand(2.5),
        CornerRadius::same(halo_r),
        Stroke::new(2.0_f32, rgba_premul(139, 92, 246, 65)),
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        rect.expand(1.5),
        CornerRadius::same(radius.saturating_add(2)),
        Stroke::new(1.75_f32, ACCENT_BRIGHT),
        StrokeKind::Outside,
    );
}

/// Returns `true` when a focused custom control is activated via Space or Enter,
/// consuming the key press so parent shortcut handlers do not double-fire.
pub fn is_keyboard_activated(ui: &Ui, resp: &Response) -> bool {
    if !resp.has_focus() || !ui.is_enabled() {
        return false;
    }
    ui.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Space)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
    })
}

/// Paints a crisp rounded monogram fallback when a custom pointer thumbnail
/// fails to load from disk (so toolbar/tutorial buttons never appear blank).
pub fn paint_style_fallback_monogram(painter: &egui::Painter, rect: Rect, title_or_id: &str) {
    let ch = title_or_id
        .trim()
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('?');
    let inner = rect.shrink(1.0);
    let r = (inner.width().min(inner.height()) * 0.25).clamp(4.0, 10.0) as u8;
    painter.rect_filled(inner, CornerRadius::same(r), BG_SURFACE);
    painter.rect_stroke(
        inner,
        CornerRadius::same(r),
        Stroke::new(1.0_f32, BORDER_STRONG),
        StrokeKind::Inside,
    );
    let font_size = (inner.height() * 0.52).clamp(10.0, 24.0);
    painter.text(
        inner.center(),
        egui::Align2::CENTER_CENTER,
        ch.to_string(),
        FontId::proportional(font_size),
        TEXT_PRIMARY,
    );
}

/// Steps a slider value by `delta_steps` (5% normal, 1% fine) and clamps to `[min, max]`.
pub fn step_slider_value(current: f32, min: f32, max: f32, delta_steps: i32, fine: bool) -> f32 {
    let lo = min.min(max);
    let hi = min.max(max);
    let span = (hi - lo).max(1e-6);
    let step = span * if fine { 0.01 } else { 0.05 };
    (current + step * delta_steps as f32).clamp(lo, hi)
}

/// Moves a segmented-control index by `delta`, clamping safely within `0..len`.
pub fn step_segment_index(current_idx: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let next = current_idx as isize + delta;
    next.clamp(0, (len - 1) as isize) as usize
}

pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let desired_size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired_size, Sense::click());
    if resp.enabled() {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    let kb_activate = is_keyboard_activated(ui, &resp);
    if resp.clicked() || kb_activate {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, "")
    });

    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(resp.id, *on);
        let radius = rect.height() * 0.5;

        let off_bg = if resp.hovered() {
            Color32::from_rgb(62, 62, 76)
        } else {
            Color32::from_rgb(50, 50, 62)
        };
        let on_bg = if resp.hovered() { ACCENT_HOVER } else { ACCENT };
        let track_color = lerp_color(off_bg, on_bg, t);

        let painter = ui.painter();
        if resp.has_focus() {
            draw_focus_ring(painter, rect.expand(1.0), radius as u8);
        }
        painter.rect_filled(rect, CornerRadius::same(radius as u8), track_color);
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(
                1.0_f32,
                if *on {
                    rgba_premul(255, 255, 255, 30)
                } else {
                    BORDER_CARD
                },
            ),
            StrokeKind::Inside,
        );

        let knob_r = radius - 3.0;
        let cx = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
        let center = Pos2::new(cx, rect.center().y);
        painter.circle_filled(
            center + Vec2::new(0.0, 1.0),
            knob_r,
            Color32::from_black_alpha(55),
        );
        painter.circle_filled(center, knob_r, Color32::from_rgb(248, 248, 252));
    }

    resp
}

pub fn styled_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
) -> Response {
    let height = 22.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click_and_drag());
    if resp.enabled() {
        let cursor = if resp.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::PointingHand
        };
        resp = resp.on_hover_cursor(cursor);
    }
    let min = *range.start();
    let max = *range.end();
    let lo = min.min(max);
    let hi = min.max(max);
    let pad = 8.0;
    let track_left = rect.left() + pad;
    let track_right = rect.right() - pad;
    let track_w = (track_right - track_left).max(1.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let new_val = (lo + t * (hi - lo)).clamp(lo, hi);
            if (*value - new_val).abs() > 1e-5 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    if resp.has_focus() && ui.is_enabled() {
        let (delta, jump, fine) = ui.input_mut(|i| {
            let fine = i.modifiers.shift;
            let shift_mod = if fine {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                (0, Some(lo), false)
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::End) {
                (0, Some(hi), false)
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown) {
                (-4, None, false)
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp) {
                (4, None, false)
            } else if i.consume_key(shift_mod, egui::Key::ArrowLeft)
                || i.consume_key(shift_mod, egui::Key::ArrowDown)
            {
                (-1, None, fine)
            } else if i.consume_key(shift_mod, egui::Key::ArrowRight)
                || i.consume_key(shift_mod, egui::Key::ArrowUp)
            {
                (1, None, fine)
            } else {
                (0, None, fine)
            }
        });
        let new_val = if let Some(target) = jump {
            target
        } else if delta != 0 {
            step_slider_value(*value, lo, hi, delta, fine)
        } else {
            *value
        };
        if (*value - new_val).abs() > 1e-5 {
            *value = new_val;
            resp.mark_changed();
        }
    }

    resp.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), *value as f64, ""));

    if ui.is_rect_visible(rect) {
        let t = ((*value - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
        let cy = rect.center().y;
        let track_h = 5.0;
        let track_rect = Rect::from_min_max(
            Pos2::new(track_left, cy - track_h * 0.5),
            Pos2::new(track_right, cy + track_h * 0.5),
        );
        let fill_x = track_left + t * track_w;
        let fill_rect = Rect::from_min_max(
            Pos2::new(track_left, cy - track_h * 0.5),
            Pos2::new(fill_x, cy + track_h * 0.5),
        );

        let painter = ui.painter();
        if resp.has_focus() {
            draw_focus_ring(painter, rect, 6);
        }
        painter.rect_filled(track_rect, CornerRadius::same(3), Color32::from_rgb(56, 56, 70));
        painter.rect_stroke(
            track_rect,
            CornerRadius::same(3),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Inside,
        );
        if fill_rect.width() > 1.0 {
            painter.rect_filled(fill_rect, CornerRadius::same(3), ACCENT);
        }

        let knob_center = Pos2::new(fill_x, cy);
        let active = resp.hovered() || resp.dragged() || resp.has_focus();
        if active {
            painter.circle_filled(knob_center, 10.5, rgba_premul(139, 92, 246, 55));
        }
        painter.circle_filled(
            knob_center + Vec2::new(0.0, 1.0),
            7.0,
            Color32::from_black_alpha(70),
        );
        painter.circle_filled(knob_center, 7.0, Color32::WHITE);
        painter.circle_stroke(
            knob_center,
            7.0,
            Stroke::new(if active { 1.5 } else { 1.0_f32 }, ACCENT_BRIGHT),
        );
    }

    resp
}

/// Computes the exact logical width of `segmented_control` for the given labels.
pub fn segmented_control_width(ui: &Ui, labels: &[&str]) -> f32 {
    if labels.is_empty() {
        return 0.0;
    }
    let gap = 2.0;
    let mut inner = 0.0;
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            inner += gap;
        }
        let g = ui.painter().layout_no_wrap(
            (*label).to_string(),
            FontId::proportional(12.5),
            TEXT_PRIMARY,
        );
        inner += (g.size().x + 18.0).ceil();
    }
    inner + 6.0
}

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
) -> bool {
    if items.is_empty() {
        return false;
    }
    let mut changed = false;
    let gap = 2.0;
    let pad = 3.0;
    let seg_h = 26.0;

    let mut segments = Vec::with_capacity(items.len());
    let mut inner_w = 0.0;
    for (i, &(val, label)) in items.iter().enumerate() {
        if i > 0 {
            inner_w += gap;
        }
        let selected = *current == val;
        let color = if selected { TEXT_PRIMARY } else { TEXT_SECONDARY };
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(12.5), color);
        let w = (galley.size().x + 18.0).ceil();
        inner_w += w;
        segments.push((val, label, selected, galley, w));
    }

    let total_size = Vec2::new(inner_w + pad * 2.0, seg_h + pad * 2.0);
    let (outer_rect, outer_resp) = ui.allocate_exact_size(total_size, Sense::hover());

    // Paint container pill strictly left-to-right regardless of parent layout direction.
    if ui.is_rect_visible(outer_rect) {
        ui.painter()
            .rect_filled(outer_rect, CornerRadius::same(9), BG_INPUT);
        ui.painter().rect_stroke(
            outer_rect,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Inside,
        );
    }

    let mut x = outer_rect.left() + pad;
    let y = outer_rect.top() + pad;
    let mut ids = Vec::with_capacity(segments.len());
    let mut target_idx: Option<usize> = None;

    for (idx, (val, label, selected, galley, w)) in segments.into_iter().enumerate() {
        let seg_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, seg_h));
        // Scope segment IDs to `outer_resp.id` so two segmented controls with
        // identical labels in the same `Ui` never collide.
        let mut resp = ui.interact(
            seg_rect,
            outer_resp.id.with(("seg_item", idx)),
            Sense::click(),
        );
        if resp.enabled() {
            resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        ids.push(resp.id);
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                ui.is_enabled(),
                selected,
                label,
            )
        });

        if ui.is_rect_visible(seg_rect) {
            let hover_t = ui
                .ctx()
                .animate_bool_responsive(resp.id.with("seg_hover"), !selected && resp.hovered());
            if selected {
                ui.painter()
                    .rect_filled(seg_rect, CornerRadius::same(6), BG_SURFACE_HOVER);
                ui.painter().rect_stroke(
                    seg_rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, BORDER_STRONG),
                    StrokeKind::Inside,
                );
            } else if resp.is_pointer_button_down_on() {
                ui.painter()
                    .rect_filled(seg_rect, CornerRadius::same(6), GLASS_HOVER_FILL);
            } else if hover_t > 0.01 {
                ui.painter().rect_filled(
                    seg_rect,
                    CornerRadius::same(6),
                    rgba_premul(255, 255, 255, (16.0 * hover_t).round() as u8),
                );
            }
            if resp.has_focus() {
                draw_focus_ring(ui.painter(), seg_rect, 6);
            }
            let text_pos = seg_rect.center() - galley.size() * 0.5;
            ui.painter().galley(
                text_pos,
                galley,
                if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
            );
        }

        if resp.has_focus() && ui.is_enabled() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                target_idx = Some(step_segment_index(idx, items.len(), -1));
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight))
            {
                target_idx = Some(step_segment_index(idx, items.len(), 1));
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Home)) {
                target_idx = Some(0);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::End)) {
                target_idx = Some(items.len().saturating_sub(1));
            }
        }
        let kb_activate = is_keyboard_activated(ui, &resp);
        if (resp.clicked() || kb_activate) && !selected {
            *current = val;
            changed = true;
        }
        x += w + gap;
    }

    if let Some(next_idx) = target_idx {
        if let Some(&(val, _)) = items.get(next_idx) {
            if *current != val {
                *current = val;
                changed = true;
            }
        }
        if let Some(&next_id) = ids.get(next_idx) {
            ui.memory_mut(|m| m.request_focus(next_id));
        }
    }

    changed
}

/// Splits a formatted shortcut string (e.g. `"⌃⌥H"`, `"Ctrl+Shift+Z"`, `"⌘+Drag"`)
/// into individual keycap token labels.
pub fn parse_keycap_tokens(display: &str) -> Vec<String> {
    let trimmed = display.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed == "+" {
        return vec!["+".to_string()];
    }
    if trimmed.contains('+') {
        let mut out = Vec::new();
        let mut iter = trimmed.split('+').peekable();
        while let Some(part) = iter.next() {
            let p = part.trim();
            if !p.is_empty() {
                out.push(p.to_string());
            } else if iter.peek().is_some_and(|next| next.is_empty()) {
                // Handle literal "+" key at end such as "Ctrl++"
                out.push("+".to_string());
                iter.next();
            }
        }
        return out;
    }
    if trimmed.chars().any(|c| matches!(c, '⌃' | '⌥' | '⇧' | '⌘')) {
        let mut out = Vec::new();
        let mut rest = String::new();
        for ch in trimmed.chars() {
            if matches!(ch, '⌃' | '⌥' | '⇧' | '⌘') {
                if !rest.trim().is_empty() {
                    out.push(rest.trim().to_string());
                    rest.clear();
                }
                out.push(ch.to_string());
            } else {
                rest.push(ch);
            }
        }
        if !rest.trim().is_empty() {
            out.push(rest.trim().to_string());
        }
        return out;
    }
    vec![trimmed.to_string()]
}

pub fn keycap_combo(ui: &mut Ui, display: &str) {
    let tokens = parse_keycap_tokens(display);
    if tokens.is_empty() {
        return;
    }

    let gap = 4.0;
    let cap_h = 24.0;
    let mut caps = Vec::with_capacity(tokens.len());
    let mut total_w = 0.0;
    for (i, tok) in tokens.into_iter().enumerate() {
        if i > 0 {
            total_w += gap;
        }
        let galley = ui
            .painter()
            .layout_no_wrap(tok, FontId::monospace(12.0), TEXT_PRIMARY);
        let w = (galley.size().x + 12.0).max(24.0).ceil();
        total_w += w;
        caps.push((galley, w));
    }

    // Allocate as one unit and paint tokens strictly left-to-right so right-to-left
    // parent rows never reverse modifier key order (e.g. ⌃ ⌥ H stays ⌃ ⌥ H).
    let (combo_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, cap_h + 2.0), Sense::hover());
    if !ui.is_rect_visible(combo_rect) {
        return;
    }

    let painter = ui.painter();
    let mut x = combo_rect.left();
    let y = combo_rect.top();
    for (galley, w) in caps {
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, cap_h));
        // Subtle bottom lip shadow for tactile keycap feel.
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 1.5)),
            CornerRadius::same(6),
            Color32::from_black_alpha(110),
        );
        painter.rect_filled(rect, CornerRadius::same(6), BG_SURFACE);
        painter.rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, BORDER_STRONG),
            StrokeKind::Inside,
        );
        let text_pos = rect.center() - galley.size() * 0.5;
        painter.galley(text_pos, galley, TEXT_PRIMARY);
        x += w + gap;
    }
}

#[allow(clippy::too_many_arguments)]
fn styled_action_button(
    ui: &mut Ui,
    label: RichText,
    min_height: f32,
    inactive_fill: Color32,
    inactive_stroke: Stroke,
    hover_fill: Color32,
    hover_stroke: Stroke,
    active_fill: Color32,
    active_stroke: Stroke,
) -> Response {
    // Mutate and restore widget visuals directly on `ui` (without `ui.scope`) so
    // `horizontal_wrapped` wraps the button cleanly to a new line when needed.
    let saved = ui.style().visuals.widgets.clone();
    {
        let w = &mut ui.style_mut().visuals.widgets;
        w.inactive.weak_bg_fill = inactive_fill;
        w.inactive.bg_fill = inactive_fill;
        w.inactive.bg_stroke = inactive_stroke;
        w.hovered.weak_bg_fill = hover_fill;
        w.hovered.bg_fill = hover_fill;
        w.hovered.bg_stroke = hover_stroke;
        w.active.weak_bg_fill = active_fill;
        w.active.bg_fill = active_fill;
        w.active.bg_stroke = active_stroke;
    }
    let btn = egui::Button::new(label)
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, min_height));
    let mut resp = ui.add(btn);
    ui.style_mut().visuals.widgets = saved;
    if resp.enabled() {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        draw_focus_ring(ui.painter(), resp.rect, 8);
    }
    resp
}

pub fn accent_button(ui: &mut Ui, label: &str) -> Response {
    styled_action_button(
        ui,
        RichText::new(label).size(13.0).strong().color(Color32::WHITE),
        30.0,
        ACCENT_FILL,
        Stroke::new(1.0_f32, rgba_premul(255, 255, 255, 32)),
        ACCENT_FILL_HOVER,
        Stroke::new(1.0_f32, rgba_premul(255, 255, 255, 68)),
        ACCENT_FILL_ACTIVE,
        Stroke::new(1.0_f32, ACCENT_BRIGHT),
    )
}

pub fn secondary_button(ui: &mut Ui, label: &str) -> Response {
    styled_action_button(
        ui,
        RichText::new(label).size(12.5).color(TEXT_PRIMARY),
        28.0,
        BG_SURFACE,
        Stroke::new(1.0_f32, BORDER_CARD),
        BG_SURFACE_HOVER,
        Stroke::new(1.0_f32, BORDER_STRONG),
        Color32::from_rgb(56, 56, 70),
        Stroke::new(1.0_f32, ACCENT_BRIGHT),
    )
}

pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    styled_action_button(
        ui,
        RichText::new(label).size(12.5).strong().color(DANGER),
        28.0,
        DANGER_BG,
        Stroke::new(1.0_f32, DANGER_BORDER),
        DANGER_BG_HOVER,
        Stroke::new(1.0_f32, DANGER),
        DANGER_BG_ACTIVE,
        Stroke::new(1.0_f32, Color32::from_rgb(252, 165, 165)),
    )
}

// ── Crisp Vector Icons ───────────────────────────────────────────────────────

#[derive(Clone, Copy)]
pub enum NavIcon {
    Tutorial,
    General,
    Presentation,
    Pointers,
    Appearance,
    Drawing,
    Sound,
    About,
}

pub fn paint_nav_icon(painter: &egui::Painter, center: Pos2, icon: NavIcon, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    match icon {
        NavIcon::Tutorial => {
            // Open book / guide icon.
            let left_page = vec![
                center + Vec2::new(-6.2, -4.2),
                center + Vec2::new(-0.8, -3.2),
                center + Vec2::new(-0.8, 5.2),
                center + Vec2::new(-6.2, 4.2),
            ];
            let right_page = vec![
                center + Vec2::new(6.2, -4.2),
                center + Vec2::new(0.8, -3.2),
                center + Vec2::new(0.8, 5.2),
                center + Vec2::new(6.2, 4.2),
            ];
            painter.add(Shape::closed_line(left_page, Stroke::new(1.35_f32, color)));
            painter.add(Shape::closed_line(right_page, Stroke::new(1.35_f32, color)));
        }
        NavIcon::General => {
            // Three horizontal slider lines with knobs.
            for (dy, kx) in [(-4.5, -2.0), (0.0, 2.5), (4.5, -1.0)] {
                let y = center.y + dy;
                painter.line_segment([Pos2::new(center.x - 6.0, y), Pos2::new(center.x + 6.0, y)], s);
                painter.circle_filled(Pos2::new(center.x + kx, y), 2.1, color);
            }
        }
        NavIcon::Presentation => {
            // Presentation easel / spotlight icon.
            let ps = Stroke::new(1.45_f32, color);
            let board = Rect::from_center_size(
                center + Vec2::new(0.0, -1.2),
                Vec2::new(12.0, 8.5),
            );
            painter.rect_stroke(board, CornerRadius::same(2), ps, StrokeKind::Inside);
            painter.line_segment(
                [center + Vec2::new(-3.2, 3.2), center + Vec2::new(-4.8, 6.5)],
                ps,
            );
            painter.line_segment(
                [center + Vec2::new(3.2, 3.2), center + Vec2::new(4.8, 6.5)],
                ps,
            );
            painter.circle_filled(center + Vec2::new(0.0, -1.2), 1.8, color);
        }
        NavIcon::Pointers => {
            // Crisp pointer arrow.
            let pts = vec![
                center + Vec2::new(-4.0, -6.0),
                center + Vec2::new(-4.0, 5.5),
                center + Vec2::new(-0.8, 2.8),
                center + Vec2::new(1.8, 6.2),
                center + Vec2::new(3.6, 5.2),
                center + Vec2::new(1.2, 1.8),
                center + Vec2::new(5.0, 1.4),
            ];
            painter.add(Shape::closed_line(pts, s));
        }
        NavIcon::Appearance => {
            // Four-point sparkle star + small accent dot.
            let pts = vec![
                center + Vec2::new(-1.0, -6.5),
                center + Vec2::new(0.8, -1.6),
                center + Vec2::new(5.5, 0.0),
                center + Vec2::new(0.8, 1.6),
                center + Vec2::new(-1.0, 6.5),
                center + Vec2::new(-2.8, 1.6),
                center + Vec2::new(-7.0, 0.0),
                center + Vec2::new(-2.8, -1.6),
            ];
            painter.add(Shape::closed_line(pts, Stroke::new(1.35_f32, color)));
            painter.circle_filled(center + Vec2::new(5.0, -4.8), 1.3, color);
        }
        NavIcon::Drawing => {
            // Smooth S-curve ink stroke with tip dot.
            let pts = vec![
                center + Vec2::new(-5.5, 4.5),
                center + Vec2::new(-2.0, -4.0),
                center + Vec2::new(2.0, 3.5),
                center + Vec2::new(5.5, -4.0),
            ];
            painter.add(Shape::line(pts, Stroke::new(1.7_f32, color)));
            painter.circle_filled(center + Vec2::new(5.5, -4.0), 1.8, color);
        }
        NavIcon::Sound => {
            // Speaker cone + sound wave arc.
            let body = vec![
                center + Vec2::new(-6.0, -2.2),
                center + Vec2::new(-3.0, -2.2),
                center + Vec2::new(0.5, -5.2),
                center + Vec2::new(0.5, 5.2),
                center + Vec2::new(-3.0, 2.2),
                center + Vec2::new(-6.0, 2.2),
            ];
            painter.add(Shape::closed_line(body, Stroke::new(1.35_f32, color)));
            let wave1 = vec![
                center + Vec2::new(3.0, -2.5),
                center + Vec2::new(4.2, 0.0),
                center + Vec2::new(3.0, 2.5),
            ];
            let wave2 = vec![
                center + Vec2::new(5.2, -4.4),
                center + Vec2::new(6.8, 0.0),
                center + Vec2::new(5.2, 4.4),
            ];
            painter.add(Shape::line(wave1, Stroke::new(1.35_f32, color)));
            painter.add(Shape::line(wave2, Stroke::new(1.35_f32, color)));
        }
        NavIcon::About => {
            painter.circle_stroke(center, 6.2, s);
            painter.circle_filled(center + Vec2::new(0.0, -2.6), 1.1, color);
            painter.line_segment(
                [center + Vec2::new(0.0, -0.3), center + Vec2::new(0.0, 3.6)],
                Stroke::new(1.6_f32, color),
            );
        }
    }
}

pub fn paint_star(painter: &egui::Painter, center: Pos2, radius: f32, filled: bool, color: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { radius } else { radius * 0.46 };
        pts.push(Pos2::new(center.x + angle.cos() * r, center.y + angle.sin() * r));
    }
    if filled {
        // Fan triangles from center for concave star fill.
        for i in 0..10 {
            let a = pts[i];
            let b = pts[(i + 1) % 10];
            painter.add(Shape::convex_polygon(vec![center, a, b], color, Stroke::NONE));
        }
    } else {
        painter.add(Shape::closed_line(pts, Stroke::new(1.25_f32, color)));
    }
}

pub fn paint_play_triangle(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let pts = vec![
        Pos2::new(center.x - size * 0.42, center.y - size * 0.55),
        Pos2::new(center.x + size * 0.58, center.y),
        Pos2::new(center.x - size * 0.42, center.y + size * 0.55),
    ];
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Paints the 4-dot multi-color emblem used for "Match the pointer" ink choice.
pub fn paint_ink_match_emblem(painter: &egui::Painter, center: Pos2, radius: f32) {
    painter.circle_filled(center, radius, BG_SURFACE);
    let off = radius * 0.31;
    let dot_r = radius * 0.31;
    let dots = [
        (Vec2::new(-off, -off), Color32::from_rgb(255, 92, 120)),
        (Vec2::new(off, -off), Color32::from_rgb(255, 204, 0)),
        (Vec2::new(-off, off), Color32::from_rgb(48, 194, 90)),
        (Vec2::new(off, off), Color32::from_rgb(139, 92, 246)),
    ];
    for (delta, c) in dots {
        painter.circle_filled(center + delta, dot_r, c);
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_theme_constants_are_valid() {
        for c in [
            BORDER_SUBTLE,
            BORDER_CARD,
            BORDER_STRONG,
            GLASS_BG,
            GLASS_TRAY_BG,
            GLASS_BORDER,
            GLASS_HOVER_FILL,
            GLASS_ACTIVE_FILL,
            ACCENT_SOFT,
            ACCENT_PILL_FILL,
            SELECTION_FILL,
            ACCENT_BORDER,
            ACCENT_SOFT_BORDER,
            ACCENT_PILL_BORDER,
            SPOTLIGHT_SOFT,
            SPOTLIGHT_BORDER,
            HIGHLIGHTER_BORDER,
            WARNING_SOFT,
            WARNING_BORDER,
            WARNING_CARD_SOFT,
            WARNING_CARD_BORDER,
            SUCCESS_SOFT,
            SUCCESS_BORDER,
            DANGER_SOFT,
            DANGER_BORDER,
            DANGER_PILL_BORDER,
            with_alpha_premul(ACCENT, 80),
            with_alpha_premul(SPOTLIGHT_ACCENT, 140),
        ] {
            assert!(
                c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a(),
                "invalid premultiplied color: {c:?}"
            );
        }
        assert_eq!(rgba_premul(255, 255, 255, 0), Color32::TRANSPARENT);
        assert_eq!(rgba_premul(139, 92, 246, 255), ACCENT);
        assert_eq!(with_alpha_premul(ACCENT, 0), Color32::TRANSPARENT);
        assert_eq!(with_alpha_premul(ACCENT, 255), ACCENT);
    }

    #[test]
    fn format_shortcut_for_platform_handles_modifiers_cleanly() {
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::MacOs, true, false, "L"), "⌘L");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::MacOs, false, true, "Tab"), "⇧Tab");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::MacOs, true, true, "Z"), "⇧⌘Z");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::MacOs, false, false, "Tab"), "Tab");

        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::Windows, true, false, "L"), "Ctrl+L");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::Windows, false, true, "Tab"), "Shift+Tab");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::Windows, true, true, "Z"), "Ctrl+Shift+Z");
        assert_eq!(format_shortcut_for_platform(ShortcutPlatform::Other, true, false, "D"), "Ctrl+D");
    }

    fn relative_luminance(c: Color32) -> f64 {
        fn lin(ch: u8) -> f64 {
            let s = ch as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn palette_text_and_cta_pairs_meet_wcag_aa_contrast() {
        for (name, fg, bg) in [
            ("PRIMARY on CANVAS", TEXT_PRIMARY, BG_CANVAS),
            ("PRIMARY on CARD", TEXT_PRIMARY, BG_CARD),
            ("PRIMARY on SURFACE", TEXT_PRIMARY, BG_SURFACE),
            ("SECONDARY on CANVAS", TEXT_SECONDARY, BG_CANVAS),
            ("SECONDARY on CARD", TEXT_SECONDARY, BG_CARD),
            ("SECONDARY on SURFACE", TEXT_SECONDARY, BG_SURFACE),
            ("MUTED on CANVAS", TEXT_MUTED, BG_CANVAS),
            ("MUTED on CARD", TEXT_MUTED, BG_CARD),
            ("MUTED on SURFACE", TEXT_MUTED, BG_SURFACE),
            ("WHITE on ACCENT_FILL", Color32::WHITE, ACCENT_FILL),
            ("DANGER on DANGER_BG", DANGER, DANGER_BG),
            ("DARK_ON_BRIGHT on WARNING", DARK_ON_BRIGHT, WARNING),
            ("DARK_ON_BRIGHT on ACCENT_BRIGHT", DARK_ON_BRIGHT, ACCENT_BRIGHT),
            ("DARK_ON_BRIGHT on SUCCESS", DARK_ON_BRIGHT, SUCCESS),
        ] {
            let ratio = contrast_ratio(fg, bg);
            assert!(
                ratio >= 4.5,
                "{name} failed WCAG AA contrast: {ratio:.2}:1 (fg={fg:?}, bg={bg:?})"
            );
        }
    }

    #[test]
    fn duplicate_label_segmented_controls_and_keyboard_widgets_work_independently() {
        let ctx = egui::Context::default();
        configure_context(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 260.0));
        let mut seg_a = 0usize;
        let mut seg_b = 0usize;
        let mut toggle_on = false;
        let mut slider_val = 0.5_f32;
        let mut toggle_id = egui::Id::NULL;
        let mut slider_id = egui::Id::NULL;

        // Frame 1: lay out controls and capture IDs.
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                    segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
                    toggle_id = toggle_switch(ui, &mut toggle_on).id;
                    slider_id = styled_slider(ui, &mut slider_val, 0.0..=1.0, 140.0).id;
                });
            },
        );

        // Focus toggle and press Space -> toggles on.
        ctx.memory_mut(|m| m.request_focus(toggle_id));
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw.events.push(egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
                toggle_switch(ui, &mut toggle_on);
                styled_slider(ui, &mut slider_val, 0.0..=1.0, 140.0);
            });
        });
        assert!(toggle_on, "Space should activate focused toggle_switch");

        // Focus slider and press PageUp -> increases by 20% (4 * 5%).
        ctx.memory_mut(|m| m.request_focus(slider_id));
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw.events.push(egui::Event::Key {
            key: egui::Key::PageUp,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
                toggle_switch(ui, &mut toggle_on);
                styled_slider(ui, &mut slider_val, 0.0..=1.0, 140.0);
            });
        });
        assert!(
            (slider_val - 0.7).abs() < 1e-4,
            "PageUp should step slider from 0.5 to 0.7, got {slider_val}"
        );

        // Clicking second segmented control's "L" must NOT affect the first one.
        let mut second_l_center = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                    let before_y = ui.cursor().min.y;
                    segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
                    let w = segmented_control_width(ui, &["S", "M", "L"]);
                    second_l_center = Some(Pos2::new(ui.min_rect().left() + w - 12.0, before_y + 16.0));
                });
            },
        );
        let pos = second_l_center.unwrap();
        let mut raw_down = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw_down.events.push(egui::Event::PointerMoved(pos));
        raw_down.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(raw_down, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
            });
        });
        let mut raw_up = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw_up.events.push(egui::Event::PointerMoved(pos));
        raw_up.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(raw_up, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                segmented_control(ui, &mut seg_a, &[(0, "S"), (1, "M"), (2, "L")]);
                segmented_control(ui, &mut seg_b, &[(0, "S"), (1, "M"), (2, "L")]);
            });
        });
        assert_eq!(seg_a, 0, "first segmented control must remain untouched");
        assert_eq!(seg_b, 2, "second segmented control must select 'L'");
    }

    #[test]
    fn platform_shortcut_formatting_matches_os_conventions() {
        assert_eq!(undo_shortcut_for(ShortcutPlatform::MacOs), "⌘Z");
        assert_eq!(undo_shortcut_for(ShortcutPlatform::Other), "Ctrl+Z");

        assert_eq!(redo_shortcut_for(ShortcutPlatform::MacOs), "⇧⌘Z");
        assert_eq!(redo_shortcut_for(ShortcutPlatform::Other), "Ctrl+Shift+Z");

        assert_eq!(save_board_shortcut_for(ShortcutPlatform::MacOs), "⌘S");
        assert_eq!(save_board_shortcut_for(ShortcutPlatform::Other), "Ctrl+S");

        assert_eq!(arrow_drag_shortcut_for(ShortcutPlatform::MacOs), "⌘+Drag");
        assert_eq!(arrow_drag_shortcut_for(ShortcutPlatform::Other), "Ctrl+Drag");

        assert_eq!(pin_label_shortcut_for(ShortcutPlatform::MacOs), "⇧+Enter");
        assert_eq!(pin_label_shortcut_for(ShortcutPlatform::Other), "Shift+Enter");

        assert_eq!(overlay_clear_shortcut_for(ShortcutPlatform::MacOs), Some("⌘⌫"));
        assert_eq!(
            overlay_clear_shortcut_for(ShortcutPlatform::Windows),
            Some("Ctrl+Backspace")
        );
        assert_eq!(overlay_clear_shortcut_for(ShortcutPlatform::Other), None);
    }

    #[test]
    fn parse_keycap_tokens_handles_all_formats() {
        assert_eq!(parse_keycap_tokens("⌃⌥H"), vec!["⌃", "⌥", "H"]);
        assert_eq!(parse_keycap_tokens("⇧⌘Z"), vec!["⇧", "⌘", "Z"]);
        assert_eq!(parse_keycap_tokens("⌘⌫"), vec!["⌘", "⌫"]);
        assert_eq!(parse_keycap_tokens("⌘+Drag"), vec!["⌘", "Drag"]);
        assert_eq!(parse_keycap_tokens("Ctrl+Shift+Z"), vec!["Ctrl", "Shift", "Z"]);
        assert_eq!(parse_keycap_tokens("Shift+Shift"), vec!["Shift", "Shift"]);
        assert_eq!(parse_keycap_tokens("Esc"), vec!["Esc"]);
        assert_eq!(parse_keycap_tokens("Ctrl++"), vec!["Ctrl", "+"]);
        assert_eq!(parse_keycap_tokens("+"), vec!["+"]);
        assert!(parse_keycap_tokens("   ").is_empty());
    }

    #[test]
    fn lerp_color_clamps_and_interpolates() {
        let a = Color32::from_rgb(0, 100, 200);
        let b = Color32::from_rgb(100, 200, 100);
        assert_eq!(lerp_color(a, b, -0.5), a);
        assert_eq!(lerp_color(a, b, 1.5), b);
        assert_eq!(lerp_color(a, b, 0.5), Color32::from_rgb(50, 150, 150));
    }

    #[test]
    fn keyboard_widget_step_helpers_clamp_cleanly() {
        assert!((step_slider_value(0.5, 0.0, 1.0, 1, false) - 0.55).abs() < 1e-6);
        assert!((step_slider_value(0.5, 0.0, 1.0, -1, true) - 0.49).abs() < 1e-6);
        assert_eq!(step_slider_value(0.99, 0.0, 1.0, 5, false), 1.0);
        assert_eq!(step_slider_value(0.01, 0.0, 1.0, -5, false), 0.0);

        assert_eq!(step_segment_index(0, 4, -1), 0);
        assert_eq!(step_segment_index(1, 4, 1), 2);
        assert_eq!(step_segment_index(3, 4, 1), 3);
        assert_eq!(step_segment_index(0, 0, 1), 0);
    }
}
