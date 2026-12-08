use crate::pointer_style::AssetStore;
use crate::preferences::{InkChoice, Preferences};
use crate::ui::theme;
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, RichText, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};

#[derive(Debug, Clone)]
pub enum ToolbarAction {
    PickStyle(String),
    SetInkChoice(InkChoice),
    ToggleSound,
    ToggleHold,
    ToggleEraser,
    ToggleSpotlight,
    ToggleHighlighter,
    Undo,
    Redo,
    ClearAll,
    SaveBoard(String),
    LoadBoard(String),
    DeleteBoard(String),
    StampPhrase(String),
    OpenSettings,
    RequestPermission,
    Exit,
}

#[derive(Debug, Clone, Default)]
pub struct ToolbarState {
    pub needs_permission: bool,
    pub click_through: bool,
    pub hold_mode: bool,
    pub eraser_mode: bool,
    pub spotlight_mode: bool,
    pub highlighter_mode: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_annotations: bool,
    pub saved_boards: Vec<String>,
}

pub struct ToolbarUi {
    pub ink_tray_open: bool,
    pub boards_tray_open: bool,
    pub phrases_tray_open: bool,
    pub board_name_input: String,
    pub hint_text: Option<String>,
    pub thumbs: ThumbCache,
    confirm_delete_board: Option<String>,
}

impl Default for ToolbarUi {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolbarUi {
    pub fn new() -> Self {
        Self {
            ink_tray_open: false,
            boards_tray_open: false,
            phrases_tray_open: false,
            board_name_input: String::new(),
            hint_text: None,
            thumbs: ThumbCache::new(),
            confirm_delete_board: None,
        }
    }

    pub fn close_trays(&mut self) {
        self.ink_tray_open = false;
        self.boards_tray_open = false;
        self.phrases_tray_open = false;
        self.confirm_delete_board = None;
    }

    pub fn has_open_tray(&self) -> bool {
        self.ink_tray_open || self.boards_tray_open || self.phrases_tray_open
    }

    pub fn toggle_ink_tray(&mut self) {
        let next = !self.ink_tray_open;
        self.close_trays();
        self.ink_tray_open = next;
    }

    pub fn toggle_boards_tray(&mut self) {
        let next = !self.boards_tray_open;
        self.close_trays();
        self.boards_tray_open = next;
    }

    pub fn toggle_phrases_tray(&mut self) {
        let next = !self.phrases_tray_open;
        self.close_trays();
        self.phrases_tray_open = next;
    }

    pub fn desired_size(&self, prefs: &Preferences, state: &ToolbarState) -> (f32, f32) {
        // Pinned style buttons: 38px + 4px spacing each.
        let styles_w = prefs.pinned_styles.len() as f32 * 42.0;
        // Ink color swatch button: 34px + 4px spacing.
        let ink_w = if prefs.show_ink_button { 38.0 } else { 0.0 };
        // 4 presentation toggles (highlighter, eraser, hold, spotlight): 34px + 4px each.
        let modes_w = 4.0 * 38.0;
        // 3 history/clear buttons (undo, redo, clear): 30px + 4px each.
        let history_w = 3.0 * 34.0;
        // 5 utility buttons: boards (38), phrases (38), sound (34), settings (34), exit (34).
        let util_w = 2.0 * 38.0 + 3.0 * 34.0;
        // 3 dividers (10px each) + pill horizontal padding (20px) + outer safety margin (24px).
        let chrome_w = 3.0 * 10.0 + 44.0;
        let perm_w = if state.needs_permission { 196.0 } else { 0.0 };

        let pill_w = styles_w + ink_w + modes_w + history_w + util_w + chrome_w + perm_w;
        let hint_min_w = if !self.has_open_tray() {
            self.hint_text
                .as_ref()
                .map(|h| (h.chars().count() as f32 * 6.8 + 40.0).clamp(240.0, 760.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let w = pill_w.max(hint_min_w).max(560.0);

        let h = if self.boards_tray_open {
            if state.saved_boards.is_empty() {
                124.0
            } else {
                166.0
            }
        } else if self.phrases_tray_open {
            124.0
        } else if self.ink_tray_open {
            116.0
        } else if self.hint_text.is_some() {
            112.0
        } else {
            62.0
        };
        (w, h)
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        store: &mut AssetStore,
        state: &ToolbarState,
    ) -> Vec<ToolbarAction> {
        let mut actions = Vec::new();

        if self.has_open_tray() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close_trays();
        }

        // Clear any stale delete confirmation if the board was already removed.
        if let Some(ref target) = self.confirm_delete_board {
            if !state.saved_boards.iter().any(|b| b == target) {
                self.confirm_delete_board = None;
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(4, 4)))
            .show(ctx, |ui| {
                // Bottom-up layout anchors the main pill stably to the bottom edge so opening
                // or resizing trays above never causes the main pill to jump vertically.
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    // Main floating dark-glass pill.
                    let pill_border = if state.click_through {
                        theme::WARNING
                    } else if state.eraser_mode {
                        Color32::from_rgba_unmultiplied(248, 113, 113, 185)
                    } else if state.hold_mode {
                        Color32::from_rgba_unmultiplied(167, 139, 250, 165)
                    } else if state.spotlight_mode {
                        Color32::from_rgba_unmultiplied(56, 189, 248, 165)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
                    };

                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(22, 22, 27, 240))
                        .corner_radius(CornerRadius::same(16))
                        .stroke(Stroke::new(1.1_f32, pill_border))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;

                                // Pinned pointer styles.
                                for style_id in &prefs.pinned_styles {
                                    let selected = prefs.selected_style == *style_id;
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                                    if selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(139, 92, 246, 62),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.2_f32, theme::ACCENT_BRIGHT),
                                            StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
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

                                pill_divider(ui);

                                // Ink color button.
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
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                    if self.ink_tray_open {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(139, 92, 246, 58),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.2_f32, theme::ACCENT_BRIGHT),
                                            StrokeKind::Inside,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
                                        );
                                    }
                                    ui.painter().circle_filled(rect.center(), 7.5, col);
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        7.5,
                                        Stroke::new(
                                            1.0_f32,
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 95),
                                        ),
                                    );
                                    let ink_tip =
                                        format!("Ink color ({})", prefs.ink_choice.title());
                                    if resp.on_hover_text(ink_tip).clicked() {
                                        self.toggle_ink_tray();
                                    }
                                }

                                // Highlighter toggle.
                                if pill_toggle_button(
                                    ui,
                                    state.highlighter_mode,
                                    Color32::from_rgb(255, 204, 0),
                                    if state.highlighter_mode {
                                        "Highlighter ON — click to switch back to Pen"
                                    } else {
                                        "Highlighter mode (wide translucent marker)"
                                    },
                                    paint_highlighter_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleHighlighter);
                                }

                                // Eraser toggle.
                                if pill_toggle_button(
                                    ui,
                                    state.eraser_mode,
                                    theme::DANGER,
                                    if state.eraser_mode {
                                        "Eraser ON — click or drag over strokes/text to remove"
                                    } else {
                                        "Eraser tool (or right-click any stroke/label)"
                                    },
                                    paint_eraser_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleEraser);
                                }

                                // Hold / Pin annotations toggle.
                                if pill_toggle_button(
                                    ui,
                                    state.hold_mode,
                                    theme::ACCENT_BRIGHT,
                                    if state.hold_mode {
                                        "Hold ON — drawings & typed text stay pinned"
                                    } else {
                                        "Hold annotations on screen"
                                    },
                                    paint_pin_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleHold);
                                }

                                // Spotlight toggle.
                                if pill_toggle_button(
                                    ui,
                                    state.spotlight_mode,
                                    Color32::from_rgb(56, 189, 248),
                                    if state.spotlight_mode {
                                        "Cursor Spotlight ON — click to turn off"
                                    } else {
                                        "Cursor Spotlight dimmer"
                                    },
                                    paint_spotlight_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleSpotlight);
                                }

                                pill_divider(ui);

                                // Undo / Redo / Clear.
                                let undo_key = theme::undo_shortcut();
                                let undo_tip = if state.can_undo {
                                    format!("Undo ({undo_key})")
                                } else {
                                    format!("Undo ({undo_key}) — nothing to undo")
                                };
                                if pill_action_button(
                                    ui,
                                    state.can_undo,
                                    &undo_tip,
                                    paint_undo_icon,
                                ) {
                                    actions.push(ToolbarAction::Undo);
                                }

                                let redo_key = theme::redo_shortcut();
                                let redo_tip = if state.can_redo {
                                    format!("Redo ({redo_key})")
                                } else {
                                    format!("Redo ({redo_key}) — nothing to redo")
                                };
                                if pill_action_button(
                                    ui,
                                    state.can_redo,
                                    &redo_tip,
                                    paint_redo_icon,
                                ) {
                                    actions.push(ToolbarAction::Redo);
                                }

                                let clear_combo = match theme::overlay_clear_shortcut() {
                                    Some(local) => {
                                        format!("{} or {local}", prefs.clear_shortcut.display())
                                    }
                                    None => prefs.clear_shortcut.display(),
                                };
                                let clear_tip = if state.has_annotations {
                                    format!("Clear all drawings & text ({clear_combo})")
                                } else {
                                    format!("Clear all ({clear_combo}) — canvas is empty")
                                };
                                if pill_action_button(
                                    ui,
                                    state.has_annotations,
                                    &clear_tip,
                                    paint_clear_icon,
                                ) {
                                    actions.push(ToolbarAction::ClearAll);
                                }

                                pill_divider(ui);

                                // Boards tray toggle.
                                let save_key = theme::save_board_shortcut();
                                let boards_tip = if state.saved_boards.is_empty() {
                                    format!("Save / Boards ({save_key}) — save & restore snapshots")
                                } else {
                                    format!(
                                        "Save / Boards ({} saved, {save_key}) — save & restore snapshots",
                                        state.saved_boards.len()
                                    )
                                };
                                if pill_toggle_button(
                                    ui,
                                    self.boards_tray_open,
                                    theme::ACCENT_BRIGHT,
                                    &boards_tip,
                                    |painter, center, col| {
                                        paint_boards_icon(painter, center, col);
                                        if let Some(badge) =
                                            board_badge_label(state.saved_boards.len())
                                        {
                                            let badge_c = center + Vec2::new(8.5, -8.0);
                                            painter.circle_filled(
                                                badge_c,
                                                6.0,
                                                theme::ACCENT,
                                            );
                                            painter.text(
                                                badge_c,
                                                egui::Align2::CENTER_CENTER,
                                                badge,
                                                FontId::proportional(if state.saved_boards.len() > 9 {
                                                    7.5
                                                } else {
                                                    8.5
                                                }),
                                                Color32::WHITE,
                                            );
                                        }
                                    },
                                ) {
                                    self.toggle_boards_tray();
                                }

                                // Quick Phrases tray toggle.
                                if pill_toggle_button(
                                    ui,
                                    self.phrases_tray_open,
                                    theme::SUCCESS,
                                    "Quick Phrases — one-click live typewriter stamps",
                                    paint_phrases_icon,
                                ) {
                                    self.toggle_phrases_tray();
                                }

                                // Sound toggle with clear active / muted visual feedback.
                                let sound_on = prefs.sound_enabled_for(&prefs.selected_style);
                                let sound_kind = if prefs.selected_style == "laser" {
                                    "Laser"
                                } else {
                                    "Hand"
                                };
                                let sound_tip = if sound_on {
                                    format!("{sound_kind} tap sound ON — click to mute")
                                } else {
                                    format!("{sound_kind} tap sound OFF — click to enable")
                                };
                                if pill_sound_button(ui, sound_on, &sound_tip) {
                                    actions.push(ToolbarAction::ToggleSound);
                                }

                                // Settings button.
                                if pill_action_button(
                                    ui,
                                    true,
                                    "Settings",
                                    paint_settings_icon,
                                ) {
                                    actions.push(ToolbarAction::OpenSettings);
                                }

                                // Exit button.
                                if pill_action_button(
                                    ui,
                                    true,
                                    "Exit overlay (Esc)",
                                    paint_exit_icon,
                                ) {
                                    actions.push(ToolbarAction::Exit);
                                }

                                if state.needs_permission {
                                    let btn = egui::Button::new(
                                        RichText::new("⚠ Allow clicks & drawing")
                                            .color(Color32::BLACK)
                                            .strong(),
                                    )
                                    .fill(theme::WARNING)
                                    .corner_radius(CornerRadius::same(10));
                                    if ui.add(btn).clicked() {
                                        actions.push(ToolbarAction::RequestPermission);
                                    }
                                }
                            });
                        });

                    // Optional mutually-exclusive tray or hint anchored directly above the pill.
                    if self.ink_tray_open {
                        ui.add_space(6.0);
                        self.draw_ink_tray(ui, prefs, &mut actions);
                    } else if self.boards_tray_open {
                        ui.add_space(6.0);
                        self.draw_boards_tray(ui, state, &mut actions);
                    } else if self.phrases_tray_open {
                        ui.add_space(6.0);
                        self.draw_phrases_tray(ui, prefs, &mut actions);
                    } else if let Some(ref hint) = self.hint_text {
                        ui.add_space(6.0);
                        let max_w = (ui.available_width() - 12.0).max(200.0);
                        egui::Frame::NONE
                            .fill(Color32::from_rgba_unmultiplied(24, 24, 28, 228))
                            .corner_radius(CornerRadius::same(12))
                            .stroke(Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                            ))
                            .inner_margin(Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.set_max_width(max_w);
                                ui.label(
                                    RichText::new(hint).size(12.0).color(Color32::from_gray(235)),
                                );
                            });
                    }
                });
            });

        actions
    }

    fn draw_ink_tray(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        actions: &mut Vec<ToolbarAction>,
    ) {
        tray_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for &choice in InkChoice::ALL {
                    let selected = prefs.ink_choice == choice;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    if selected {
                        ui.painter().circle_stroke(
                            rect.center(),
                            11.5,
                            Stroke::new(1.8_f32, Color32::WHITE),
                        );
                    } else if resp.hovered() {
                        ui.painter().circle_filled(
                            rect.center(),
                            12.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                        );
                    }
                    match choice.rgba() {
                        Some(c) => {
                            let dot_col = Color32::from_rgb(
                                (c[0] * 255.0) as u8,
                                (c[1] * 255.0) as u8,
                                (c[2] * 255.0) as u8,
                            );
                            ui.painter().circle_filled(rect.center(), 7.5, dot_col);
                            if choice == InkChoice::Black {
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    7.5,
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 90),
                                    ),
                                );
                            }
                        }
                        None => {
                            theme::paint_ink_match_emblem(ui.painter(), rect.center(), 8.0);
                        }
                    }
                    if resp.on_hover_text(choice.title()).clicked() {
                        actions.push(ToolbarAction::SetInkChoice(choice));
                        self.ink_tray_open = false;
                    }
                }
            });
        });
    }

    fn draw_boards_tray(
        &mut self,
        ui: &mut egui::Ui,
        state: &ToolbarState,
        actions: &mut Vec<ToolbarAction>,
    ) {
        let next_auto_name = next_board_name(&state.saved_boards);
        let typed = self.board_name_input.trim();
        let will_overwrite = !typed.is_empty()
            && state
                .saved_boards
                .iter()
                .any(|b| b.eq_ignore_ascii_case(typed));

        tray_frame().show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;

                // Top row: board name input + Save Current button.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let input_w = (ui.available_width() - 120.0).clamp(130.0, 200.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.board_name_input)
                            .hint_text(format!("Name (default: {next_auto_name})"))
                            .desired_width(input_w)
                            .char_limit(48)
                            .margin(Margin::symmetric(8, 4)),
                    );
                    let enter_pressed = (edit.lost_focus() || edit.has_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    let btn_label = if will_overwrite {
                        "Overwrite"
                    } else {
                        "Save Current"
                    };
                    let btn_fill = if will_overwrite {
                        theme::WARNING
                    } else {
                        theme::ACCENT
                    };
                    let btn_text_col = if will_overwrite {
                        Color32::from_rgb(20, 16, 10)
                    } else {
                        Color32::WHITE
                    };
                    let save_btn = egui::Button::new(
                        RichText::new(btn_label)
                            .size(12.0)
                            .strong()
                            .color(btn_text_col),
                    )
                    .fill(btn_fill)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(0.0, 24.0));

                    let save_resp = ui.add(save_btn).on_hover_text(if will_overwrite {
                        format!("Overwrite existing board \"{typed}\"")
                    } else {
                        "Save visible ink & text as a board snapshot".to_string()
                    });

                    if save_resp.clicked() || enter_pressed {
                        let name = self.board_name_input.trim();
                        let final_name = if name.is_empty() {
                            next_auto_name.clone()
                        } else {
                            name.to_string()
                        };
                        actions.push(ToolbarAction::SaveBoard(final_name));
                        self.board_name_input.clear();
                        self.confirm_delete_board = None;
                    }

                    if state.saved_boards.is_empty() {
                        ui.label(
                            RichText::new("No saved boards yet")
                                .size(11.5)
                                .color(Color32::from_gray(150)),
                        );
                    }
                });

                // Second row: saved board chips with click-to-load & two-step delete confirm.
                if !state.saved_boards.is_empty() {
                    let max_scroll_w = tray_scroll_max_width(ui.available_width());
                    egui::ScrollArea::horizontal()
                        .id_salt("toolbar_boards_scroll")
                        .max_width(max_scroll_w)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for name in &state.saved_boards {
                                    let confirming = self
                                        .confirm_delete_board
                                        .as_deref()
                                        .is_some_and(|t| t == name);
                                    let chip_stroke = if confirming {
                                        Color32::from_rgba_unmultiplied(248, 113, 113, 170)
                                    } else {
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
                                    };
                                    egui::Frame::NONE
                                        .fill(if confirming {
                                            Color32::from_rgba_unmultiplied(248, 113, 113, 30)
                                        } else {
                                            Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                                        })
                                        .corner_radius(CornerRadius::same(8))
                                        .stroke(Stroke::new(1.0_f32, chip_stroke))
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                let load_btn = egui::Button::new(
                                                    RichText::new(name)
                                                        .size(12.0)
                                                        .color(Color32::from_gray(240)),
                                                )
                                                .frame(false);
                                                if ui
                                                    .add(load_btn)
                                                    .on_hover_text(format!("Load \"{name}\""))
                                                    .clicked()
                                                {
                                                    actions
                                                        .push(ToolbarAction::LoadBoard(name.clone()));
                                                    self.close_trays();
                                                }

                                                if confirming {
                                                    let ok_del = egui::Button::new(
                                                        RichText::new("Delete?")
                                                            .size(10.5)
                                                            .strong()
                                                            .color(theme::DANGER),
                                                    )
                                                    .frame(false);
                                                    if ui
                                                        .add(ok_del)
                                                        .on_hover_text(format!(
                                                            "Click again to delete \"{name}\""
                                                        ))
                                                        .clicked()
                                                    {
                                                        actions.push(ToolbarAction::DeleteBoard(
                                                            name.clone(),
                                                        ));
                                                        self.confirm_delete_board = None;
                                                    }
                                                } else {
                                                    let del_btn = egui::Button::new(
                                                        RichText::new("✕")
                                                            .size(11.0)
                                                            .color(Color32::from_rgb(248, 113, 113)),
                                                    )
                                                    .frame(false);
                                                    if ui
                                                        .add(del_btn)
                                                        .on_hover_text(format!("Delete \"{name}\""))
                                                        .clicked()
                                                    {
                                                        self.confirm_delete_board =
                                                            Some(name.clone());
                                                    }
                                                }
                                            });
                                        });
                                }
                            });
                        });
                }
            });
        });
    }

    fn draw_phrases_tray(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        actions: &mut Vec<ToolbarAction>,
    ) {
        tray_frame().show(ui, |ui| {
            if prefs.quick_phrases.is_empty() {
                ui.label(
                    RichText::new("No quick phrases — add some in Settings → Presentation")
                        .size(12.0)
                        .color(Color32::from_gray(170)),
                );
            } else {
                let max_scroll_w = tray_scroll_max_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("toolbar_phrases_scroll")
                    .max_width(max_scroll_w)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for phrase in &prefs.quick_phrases {
                                let btn = egui::Button::new(
                                    RichText::new(phrase)
                                        .size(12.0)
                                        .strong()
                                        .color(Color32::from_gray(242)),
                                )
                                .fill(Color32::from_rgba_unmultiplied(52, 211, 153, 34))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(52, 211, 153, 95),
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(0.0, 26.0));
                                if ui
                                    .add(btn)
                                    .on_hover_text("Click to live-type on screen")
                                    .clicked()
                                {
                                    actions.push(ToolbarAction::StampPhrase(phrase.clone()));
                                    self.phrases_tray_open = false;
                                }
                            }
                        });
                    });
            }
        });
    }
}

fn next_board_name(existing: &[String]) -> String {
    let mut n = existing.len() + 1;
    loop {
        let candidate = format!("Board {n}");
        if !existing.iter().any(|b| b.eq_ignore_ascii_case(&candidate)) {
            return candidate;
        }
        n += 1;
    }
}

fn board_badge_label(count: usize) -> Option<String> {
    if count == 0 {
        None
    } else if count > 9 {
        Some("9+".to_string())
    } else {
        Some(count.to_string())
    }
}

/// Computes a safe horizontal scroll width for toolbar trays that never exceeds
/// the available viewport width on compact/narrow displays.
fn tray_scroll_max_width(available_width: f32) -> f32 {
    (available_width - 24.0).clamp(120.0, 680.0).min(available_width.max(120.0))
}

fn tray_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(22, 22, 27, 238))
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 32),
        ))
        .inner_margin(Margin::symmetric(10, 7))
}

fn pill_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 24.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 2.0),
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
    );
}

fn pill_toggle_button(
    ui: &mut egui::Ui,
    active: bool,
    accent: Color32,
    tip: &str,
    paint_icon: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    if active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 58),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(
                1.2_f32,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 200),
            ),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        );
    }
    let icon_col = if active {
        accent
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(215)
    };
    paint_icon(ui.painter(), rect.center(), icon_col);
    resp.on_hover_text(tip).clicked()
}

fn pill_action_button(
    ui: &mut egui::Ui,
    enabled: bool,
    tip: &str,
    paint_icon: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 34.0), sense);
    if enabled && resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        );
    }
    let icon_col = if !enabled {
        Color32::from_rgba_unmultiplied(180, 180, 195, 70)
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(220)
    };
    paint_icon(ui.painter(), rect.center(), icon_col);
    let resp = resp.on_hover_text(tip);
    enabled && resp.clicked()
}

// ── Crisp Vector Icons ───────────────────────────────────────────────────────

fn paint_highlighter_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    // Angled marker body
    let body = vec![
        c + Vec2::new(-1.5, -6.0),
        c + Vec2::new(5.5, -2.5),
        c + Vec2::new(0.5, 4.5),
        c + Vec2::new(-5.5, 1.5),
    ];
    painter.add(Shape::closed_line(body, s));
    // Chisel tip highlight bar
    painter.line_segment(
        [c + Vec2::new(-6.0, 6.2), c + Vec2::new(4.5, 6.2)],
        Stroke::new(2.4_f32, col),
    );
}

fn paint_eraser_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let pts = vec![
        c + Vec2::new(-1.0, -5.5),
        c + Vec2::new(6.0, -1.0),
        c + Vec2::new(0.5, 5.5),
        c + Vec2::new(-5.5, 5.5),
        c + Vec2::new(-6.5, 1.0),
    ];
    painter.add(Shape::closed_line(pts, s));
    painter.line_segment(
        [c + Vec2::new(-3.2, -1.8), c + Vec2::new(2.5, 2.2)],
        Stroke::new(1.2_f32, col),
    );
}

fn paint_pin_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    // Thumbtack head + stem
    painter.line_segment([c + Vec2::new(-4.5, -5.5), c + Vec2::new(4.5, -5.5)], s);
    let body = vec![
        c + Vec2::new(-3.2, -5.5),
        c + Vec2::new(3.2, -5.5),
        c + Vec2::new(4.5, 1.0),
        c + Vec2::new(-4.5, 1.0),
    ];
    painter.add(Shape::closed_line(body, s));
    painter.line_segment(
        [c + Vec2::new(0.0, 1.0), c + Vec2::new(0.0, 6.8)],
        Stroke::new(1.7_f32, col),
    );
}

fn paint_spotlight_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    painter.circle_stroke(c, 5.5, Stroke::new(1.5_f32, col));
    painter.circle_filled(c, 2.2, col);
    let ray = Stroke::new(1.3_f32, col);
    for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
        painter.line_segment(
            [
                c + Vec2::new(dx * 7.2, dy * 7.2),
                c + Vec2::new(dx * 9.0, dy * 9.0),
            ],
            ray,
        );
    }
}

fn paint_undo_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.6_f32, col);
    // Curved left-pointing arrow
    let arc = vec![
        c + Vec2::new(-5.0, -1.5),
        c + Vec2::new(1.0, -1.5),
        c + Vec2::new(4.5, 0.2),
        c + Vec2::new(5.0, 3.2),
        c + Vec2::new(2.0, 5.0),
    ];
    painter.add(Shape::line(arc, s));
    painter.line_segment([c + Vec2::new(-5.0, -1.5), c + Vec2::new(-1.8, -4.8)], s);
    painter.line_segment([c + Vec2::new(-5.0, -1.5), c + Vec2::new(-1.8, 1.8)], s);
}

fn paint_redo_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.6_f32, col);
    let arc = vec![
        c + Vec2::new(5.0, -1.5),
        c + Vec2::new(-1.0, -1.5),
        c + Vec2::new(-4.5, 0.2),
        c + Vec2::new(-5.0, 3.2),
        c + Vec2::new(-2.0, 5.0),
    ];
    painter.add(Shape::line(arc, s));
    painter.line_segment([c + Vec2::new(5.0, -1.5), c + Vec2::new(1.8, -4.8)], s);
    painter.line_segment([c + Vec2::new(5.0, -1.5), c + Vec2::new(1.8, 1.8)], s);
}

fn paint_clear_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    // Trash bin icon
    painter.line_segment([c + Vec2::new(-5.5, -4.0), c + Vec2::new(5.5, -4.0)], s);
    painter.line_segment([c + Vec2::new(-2.2, -6.0), c + Vec2::new(2.2, -6.0)], s);
    let bin = vec![
        c + Vec2::new(-4.2, -4.0),
        c + Vec2::new(4.2, -4.0),
        c + Vec2::new(3.4, 5.8),
        c + Vec2::new(-3.4, 5.8),
    ];
    painter.add(Shape::closed_line(bin, s));
    painter.line_segment([c + Vec2::new(-1.4, -1.5), c + Vec2::new(-1.2, 3.5)], s);
    painter.line_segment([c + Vec2::new(1.4, -1.5), c + Vec2::new(1.2, 3.5)], s);
}

fn paint_boards_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    // Stacked layers diamond
    let top = vec![
        c + Vec2::new(0.0, -6.2),
        c + Vec2::new(6.2, -2.5),
        c + Vec2::new(0.0, 1.2),
        c + Vec2::new(-6.2, -2.5),
    ];
    painter.add(Shape::closed_line(top, s));
    let mid = vec![
        c + Vec2::new(-6.2, 1.0),
        c + Vec2::new(0.0, 4.6),
        c + Vec2::new(6.2, 1.0),
    ];
    painter.add(Shape::line(mid, s));
    let bot = vec![
        c + Vec2::new(-5.2, 4.0),
        c + Vec2::new(0.0, 7.0),
        c + Vec2::new(5.2, 4.0),
    ];
    painter.add(Shape::line(bot, s));
}

fn paint_phrases_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    // Speech bubble with T/lines
    let bubble = vec![
        c + Vec2::new(-6.0, -5.0),
        c + Vec2::new(6.0, -5.0),
        c + Vec2::new(6.0, 2.8),
        c + Vec2::new(0.5, 2.8),
        c + Vec2::new(-3.2, 6.0),
        c + Vec2::new(-3.2, 2.8),
        c + Vec2::new(-6.0, 2.8),
    ];
    painter.add(Shape::closed_line(bubble, s));
    painter.line_segment([c + Vec2::new(-3.0, -2.0), c + Vec2::new(3.0, -2.0)], s);
    painter.line_segment([c + Vec2::new(-3.0, 0.5), c + Vec2::new(1.2, 0.5)], s);
}

fn pill_sound_button(ui: &mut egui::Ui, sound_on: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 34.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(255, 255, 255, 26),
        );
    } else if !sound_on {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(9),
            Color32::from_rgba_unmultiplied(248, 113, 113, 22),
        );
    }
    let icon_col = if sound_on {
        if resp.hovered() {
            Color32::WHITE
        } else {
            Color32::from_gray(225)
        }
    } else if resp.hovered() {
        theme::DANGER
    } else {
        Color32::from_rgba_unmultiplied(248, 113, 113, 190)
    };
    paint_sound_icon(ui.painter(), rect.center(), sound_on, icon_col);
    resp.on_hover_text(tip).clicked()
}

fn paint_settings_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    painter.circle_stroke(c, 5.0, s);
    painter.circle_stroke(c, 2.0, Stroke::new(1.3_f32, col));
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let dir = Vec2::new(a.cos(), a.sin());
        painter.line_segment([c + dir * 5.2, c + dir * 7.2], Stroke::new(1.7_f32, col));
    }
}

fn paint_exit_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.7_f32, col);
    let r = 4.8;
    painter.line_segment([c + Vec2::new(-r, -r), c + Vec2::new(r, r)], s);
    painter.line_segment([c + Vec2::new(r, -r), c + Vec2::new(-r, r)], s);
}

fn paint_sound_icon(painter: &egui::Painter, c: Pos2, on: bool, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    let body = vec![
        c + Vec2::new(-6.2, -2.2),
        c + Vec2::new(-3.2, -2.2),
        c + Vec2::new(0.2, -5.2),
        c + Vec2::new(0.2, 5.2),
        c + Vec2::new(-3.2, 2.2),
        c + Vec2::new(-6.2, 2.2),
    ];
    painter.add(Shape::closed_line(body, s));
    if on {
        let wave1 = vec![
            c + Vec2::new(2.8, -2.5),
            c + Vec2::new(4.0, 0.0),
            c + Vec2::new(2.8, 2.5),
        ];
        let wave2 = vec![
            c + Vec2::new(5.0, -4.4),
            c + Vec2::new(6.6, 0.0),
            c + Vec2::new(5.0, 4.4),
        ];
        painter.add(Shape::line(wave1, s));
        painter.add(Shape::line(wave2, s));
    } else {
        painter.line_segment([c + Vec2::new(2.5, -2.5), c + Vec2::new(6.5, 2.5)], s);
        painter.line_segment([c + Vec2::new(6.5, -2.5), c + Vec2::new(2.5, 2.5)], s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_trays_are_mutually_exclusive() {
        let mut tb = ToolbarUi::default();
        assert!(!tb.has_open_tray());

        tb.toggle_ink_tray();
        assert!(tb.ink_tray_open && !tb.boards_tray_open && !tb.phrases_tray_open);
        assert!(tb.has_open_tray());

        tb.toggle_boards_tray();
        assert!(!tb.ink_tray_open && tb.boards_tray_open && !tb.phrases_tray_open);

        tb.toggle_phrases_tray();
        assert!(!tb.ink_tray_open && !tb.boards_tray_open && tb.phrases_tray_open);

        // Toggling the already-open tray closes it.
        tb.toggle_phrases_tray();
        assert!(!tb.has_open_tray());

        // close_trays clears confirm_delete_board as well.
        tb.toggle_boards_tray();
        tb.confirm_delete_board = Some("Slide 1".into());
        tb.close_trays();
        assert!(!tb.has_open_tray());
        assert!(tb.confirm_delete_board.is_none());
    }

    #[test]
    fn desired_size_adapts_to_trays_and_permission() {
        let mut tb = ToolbarUi::new();
        let prefs = Preferences::default();
        let mut state = ToolbarState::default();

        let (base_w, base_h) = tb.desired_size(&prefs, &state);
        assert!(base_w >= 560.0);
        assert_eq!(base_h, 62.0);

        state.needs_permission = true;
        let (perm_w, _) = tb.desired_size(&prefs, &state);
        assert!(perm_w > base_w);
        state.needs_permission = false;

        tb.toggle_ink_tray();
        assert!(tb.desired_size(&prefs, &state).1 > base_h);

        tb.toggle_boards_tray();
        let h_empty_boards = tb.desired_size(&prefs, &state).1;
        state.saved_boards.push("Slide 1".into());
        let h_with_boards = tb.desired_size(&prefs, &state).1;
        assert!(h_with_boards > h_empty_boards);
    }

    #[test]
    fn next_board_name_avoids_case_insensitive_collisions() {
        assert_eq!(next_board_name(&[]), "Board 1");
        assert_eq!(next_board_name(&["board 1".into(), "Board 2".into()]), "Board 3");
        assert_eq!(
            next_board_name(&["Intro".into(), "board 3".into(), "Board 4".into()]),
            "Board 5"
        );
    }

    #[test]
    fn board_badge_label_handles_overflow() {
        assert_eq!(board_badge_label(0), None);
        assert_eq!(board_badge_label(1), Some("1".into()));
        assert_eq!(board_badge_label(9), Some("9".into()));
        assert_eq!(board_badge_label(10), Some("9+".into()));
        assert_eq!(board_badge_label(42), Some("9+".into()));
    }

    #[test]
    fn tray_scroll_max_width_clamps_for_narrow_and_wide_displays() {
        assert!(tray_scroll_max_width(240.0) <= 240.0);
        assert_eq!(tray_scroll_max_width(240.0), 216.0);
        assert_eq!(tray_scroll_max_width(1200.0), 680.0);
    }
}
