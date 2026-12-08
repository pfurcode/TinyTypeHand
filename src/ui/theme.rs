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

pub const BORDER_SUBTLE: Color32 = rgba_premul(255, 255, 255, 16);
pub const BORDER_CARD: Color32 = rgba_premul(255, 255, 255, 24);
pub const BORDER_STRONG: Color32 = rgba_premul(255, 255, 255, 44);

pub const ACCENT: Color32 = Color32::from_rgb(139, 92, 246);
pub const ACCENT_BRIGHT: Color32 = Color32::from_rgb(167, 139, 250);
pub const ACCENT_SOFT: Color32 = rgba_premul(139, 92, 246, 38);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(154, 112, 250);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 242, 247);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(164, 164, 180);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(128, 128, 144);

pub const WARNING: Color32 = Color32::from_rgb(255, 159, 10);
pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const DANGER_BG: Color32 = Color32::from_rgb(58, 28, 34);

// ── Platform-Accurate Shortcut Labels ────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutPlatform {
    MacOs,
    Other,
}

impl ShortcutPlatform {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
}

pub const fn undo_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘Z",
        ShortcutPlatform::Other => "Ctrl+Z",
    }
}

pub const fn redo_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⇧⌘Z",
        ShortcutPlatform::Other => "Ctrl+Shift+Z",
    }
}

pub const fn save_board_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘S",
        ShortcutPlatform::Other => "Ctrl+S",
    }
}

pub const fn arrow_drag_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⌘+Drag",
        ShortcutPlatform::Other => "Ctrl+Drag",
    }
}

pub const fn pin_label_shortcut_for(platform: ShortcutPlatform) -> &'static str {
    match platform {
        ShortcutPlatform::MacOs => "⇧+Enter",
        ShortcutPlatform::Other => "Shift+Enter",
    }
}

pub const fn overlay_clear_shortcut_for(platform: ShortcutPlatform) -> Option<&'static str> {
    match platform {
        ShortcutPlatform::MacOs => Some("⌘⌫"),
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
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(139, 92, 246, 95);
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

    style.visuals = v;
    ctx.set_style(style);
}

fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let ui_candidates: &[&str] = &[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    for path in ui_candidates {
        if let Ok(bytes) = std::fs::read(path) {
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
        "/System/Library/Fonts/SFNSMono.ttf",
        "C:\\Windows\\Fonts\\consola.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];
    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("system_mono".into(), Arc::new(FontData::from_owned(bytes)));
            if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                fam.insert(0, "system_mono".into());
            }
            break;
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
    let avail = ui.available_width();
    let left_max = (avail - 128.0).max(140.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(left_max);
            ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

/// Like `setting_row`, but stacks the control beneath the label when the
/// available card width is narrow so wide controls (sliders, segmented pickers)
/// never collide with or clip titles on compact windows.
pub fn setting_row_wide(
    ui: &mut Ui,
    title: &str,
    subtitle: Option<&str>,
    min_side_by_side_width: f32,
    right: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_width();
    if avail < min_side_by_side_width {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
            if let Some(sub) = subtitle {
                ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                right(ui);
            });
        });
    } else {
        let left_max = (avail * 0.48).max(160.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(left_max);
                ui.label(RichText::new(title).size(13.5).color(TEXT_PRIMARY));
                if let Some(sub) = subtitle {
                    ui.label(RichText::new(sub).size(11.5).color(TEXT_SECONDARY));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        });
    }
}

// ── Custom Controls ──────────────────────────────────────────────────────────

pub fn toggle_switch(ui: &mut Ui, on: &mut bool) -> Response {
    let desired_size = Vec2::new(40.0, 22.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired_size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }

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
        painter.rect_filled(rect, CornerRadius::same(radius as u8), track_color);
        painter.rect_stroke(
            rect,
            CornerRadius::same(radius as u8),
            Stroke::new(
                1.0_f32,
                if *on {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 30)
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
    let min = *range.start();
    let max = *range.end();
    let pad = 8.0;
    let track_left = rect.left() + pad;
    let track_right = rect.right() - pad;
    let track_w = (track_right - track_left).max(1.0);

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let lo = min.min(max);
            let hi = min.max(max);
            let new_val = (lo + t * (hi - lo)).clamp(lo, hi);
            if (*value - new_val).abs() > 1e-5 {
                *value = new_val;
                resp.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let t = ((*value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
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
        painter.rect_filled(track_rect, CornerRadius::same(3), Color32::from_rgb(46, 46, 58));
        painter.rect_filled(fill_rect, CornerRadius::same(3), ACCENT);

        let knob_center = Pos2::new(fill_x, cy);
        let active = resp.hovered() || resp.dragged();
        if active {
            painter.circle_filled(
                knob_center,
                10.5,
                Color32::from_rgba_unmultiplied(139, 92, 246, 55),
            );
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

pub fn segmented_control<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
) -> bool {
    let mut changed = false;
    Frame::NONE
        .fill(BG_INPUT)
        .corner_radius(CornerRadius::same(9))
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label) in items {
                    let selected = *current == val;
                    let galley = ui.painter().layout_no_wrap(
                        label.to_string(),
                        FontId::proportional(12.5),
                        if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    );
                    let size = Vec2::new(galley.size().x + 18.0, 26.0);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    if selected {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), BG_SURFACE_HOVER);
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, BORDER_STRONG),
                            StrokeKind::Inside,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(6),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                        );
                    }
                    let text_pos = rect.center() - galley.size() * 0.5;
                    ui.painter().galley(
                        text_pos,
                        galley,
                        if selected { TEXT_PRIMARY } else { TEXT_SECONDARY },
                    );
                    if resp.clicked() && !selected {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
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

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for tok in tokens {
            let galley = ui.painter().layout_no_wrap(
                tok,
                FontId::monospace(12.0),
                TEXT_PRIMARY,
            );
            let w = (galley.size().x + 12.0).max(24.0);
            let h = 24.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            let painter = ui.painter();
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
        }
    });
}

pub fn accent_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).size(13.0).strong().color(Color32::WHITE))
        .fill(ACCENT)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 30.0));
    ui.add(btn)
}

pub fn secondary_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(TEXT_PRIMARY))
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_CARD))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).size(12.5).strong().color(DANGER))
        .fill(DANGER_BG)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(248, 113, 113, 85)))
        .corner_radius(CornerRadius::same(8))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

// ── Crisp Vector Icons ───────────────────────────────────────────────────────

#[derive(Clone, Copy)]
pub enum NavIcon {
    Tutorial,
    General,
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
        for c in [BORDER_SUBTLE, BORDER_CARD, BORDER_STRONG, ACCENT_SOFT] {
            assert!(
                c.r() <= c.a() && c.g() <= c.a() && c.b() <= c.a(),
                "invalid premultiplied color: {c:?}"
            );
        }
        assert_eq!(rgba_premul(255, 255, 255, 0), Color32::TRANSPARENT);
        assert_eq!(rgba_premul(139, 92, 246, 255), ACCENT);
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
}
