use crate::pointer_style::AssetStore;
use crate::preferences::{InkChoice, Preferences};
use crate::ui::ThumbCache;
use egui::{Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};

#[derive(Debug, Clone)]
pub enum ToolbarAction {
    PickStyle(String),
    SetInkChoice(InkChoice),
    ToggleSound,
    OpenSettings,
    RequestPermission,
    Exit,
}

pub struct ToolbarUi {
    pub ink_tray_open: bool,
    pub hint_text: Option<String>,
    pub thumbs: ThumbCache,
}

impl ToolbarUi {
    pub fn new() -> Self {
        Self {
            ink_tray_open: false,
            hint_text: None,
            thumbs: ThumbCache::new(),
        }
    }

    pub fn desired_size(&self, prefs: &Preferences, needs_permission: bool) -> (f32, f32) {
        let count = prefs.pinned_styles.len() as f32;
        let extra = (if prefs.show_ink_button { 44.0 } else { 0.0 })
            + 44.0 * 3.0
            + (if needs_permission { 170.0 } else { 0.0 });
        let w = (count * 44.0 + extra + 48.0).max(340.0);
        let h = if self.ink_tray_open || self.hint_text.is_some() {
            116.0
        } else {
            64.0
        };
        (w, h)
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        store: &mut AssetStore,
        needs_permission: bool,
        click_through: bool,
    ) -> Vec<ToolbarAction> {
        let mut actions = Vec::new();

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    // Optional hint or ink swatch tray above the main pill.
                    if self.ink_tray_open {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(24, 24, 28, 232))
                            .corner_radius(CornerRadius::same(14))
                            .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)))
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for &choice in InkChoice::ALL {
                                        let selected = prefs.ink_choice == choice;
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::splat(26.0),
                                            Sense::click(),
                                        );
                                        if selected || resp.hovered() {
                                            ui.painter().circle_filled(
                                                rect.center(),
                                                12.0,
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                                            );
                                        }
                                        let dot_col = match choice.rgba() {
                                            Some(c) => Color32::from_rgb(
                                                (c[0] * 255.0) as u8,
                                                (c[1] * 255.0) as u8,
                                                (c[2] * 255.0) as u8,
                                            ),
                                            None => Color32::from_rgb(180, 120, 255),
                                        };
                                        ui.painter().circle_filled(rect.center(), 7.5, dot_col);
                                        if resp.on_hover_text(choice.title()).clicked() {
                                            actions.push(ToolbarAction::SetInkChoice(choice));
                                            self.ink_tray_open = false;
                                        }
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    } else if let Some(ref hint) = self.hint_text {
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(24, 24, 28, 224))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.label(RichText::new(hint).size(12.0).color(Color32::from_gray(235)));
                            });
                        ui.add_space(6.0);
                    }

                    // Main floating dark-glass pill.
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(24, 24, 28, 235))
                        .corner_radius(CornerRadius::same(16))
                        .stroke(Stroke::new(
                            1.0_f32,
                            if click_through {
                                Color32::from_rgb(255, 159, 10)
                            } else {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 32)
                            },
                        ))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                for style_id in &prefs.pinned_styles {
                                    let selected = prefs.selected_style == *style_id;
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                                    if selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 48),
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                                        );
                                    }

                                    if style_id == "laser" {
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            8.5,
                                            Color32::from_rgba_unmultiplied(255, 40, 30, 90),
                                        );
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            5.5,
                                            Color32::from_rgb(255, 40, 30),
                                        );
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            2.4,
                                            Color32::from_rgb(255, 220, 210),
                                        );
                                    } else if let Some(tex) =
                                        self.thumbs.get_or_load(ctx, store, style_id)
                                    {
                                        let img_rect = rect.shrink(4.0);
                                        ui.painter().image(
                                            tex.id(),
                                            img_rect,
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            Color32::WHITE,
                                        );
                                    }

                                    let tip = store
                                        .resolve_style(style_id)
                                        .map(|d| d.title)
                                        .unwrap_or_else(|| style_id.clone());
                                    if resp.on_hover_text(tip).clicked() {
                                        actions.push(ToolbarAction::PickStyle(style_id.clone()));
                                    }
                                }

                                ui.separator();

                                if prefs.show_ink_button {
                                    let style_rgba = store
                                        .resolve_style(&prefs.selected_style)
                                        .map(|s| s.ink)
                                        .unwrap_or([0.53, 0.33, 0.95, 1.0]);
                                    let resolved = prefs.ink_choice.resolved(style_rgba);
                                    let col = Color32::from_rgb(
                                        (resolved[0] * 255.0) as u8,
                                        (resolved[1] * 255.0) as u8,
                                        (resolved[2] * 255.0) as u8,
                                    );
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                                    if self.ink_tray_open || resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                                        );
                                    }
                                    ui.painter().circle_filled(rect.center(), 8.0, col);
                                    if resp.on_hover_text("Ink color").clicked() {
                                        self.ink_tray_open = !self.ink_tray_open;
                                    }
                                }

                                let sound_on = prefs.sound_enabled_for(&prefs.selected_style);
                                let sound_label = if sound_on { "🔊" } else { "🔇" };
                                if pill_icon_button(ui, sound_label, "Tap sound") {
                                    actions.push(ToolbarAction::ToggleSound);
                                }

                                if pill_icon_button(ui, "⚙", "Settings") {
                                    actions.push(ToolbarAction::OpenSettings);
                                }

                                if pill_icon_button(ui, "✕", "Exit (Esc)") {
                                    actions.push(ToolbarAction::Exit);
                                }

                                if needs_permission {
                                    let btn = egui::Button::new(
                                        RichText::new("⚠ Allow clicks & drawing")
                                            .color(Color32::BLACK)
                                            .strong(),
                                    )
                                    .fill(Color32::from_rgb(255, 159, 10))
                                    .corner_radius(CornerRadius::same(10));
                                    if ui.add(btn).clicked() {
                                        actions.push(ToolbarAction::RequestPermission);
                                    }
                                }
                            });
                        });
                });
            });

        actions
    }
}

fn pill_icon_button(ui: &mut egui::Ui, label: &str, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 30),
        );
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(16.0),
        Color32::from_gray(235),
    );
    resp.on_hover_text(tip).clicked()
}
