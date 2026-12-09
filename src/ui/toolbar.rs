use crate::pointer_style::AssetStore;
use crate::preferences::{InkChoice, Preferences};
use crate::spotlight::SpotlightShape;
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
    SetSpotlightShape(SpotlightShape),
    ToggleSpotlightPin,
    AdjustSpotlightRadius(f32),
    AddFocusStop,
    NextFocusStop,
    PrevFocusStop,
    JumpToFocusStop(usize),
    ClearFocusStops,
    SetPenWidthScale(f32),
    SetTypewriterScale(f32),
    ExportPng,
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
    pub spotlight_shape: SpotlightShape,
    pub spotlight_pinned: bool,
    pub focus_stop_count: usize,
    pub active_focus_stop: Option<usize>,
    pub highlighter_mode: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_annotations: bool,
    pub saved_boards: Vec<String>,
}

pub struct ToolbarUi {
    pub ink_tray_open: bool,
    pub stage_tray_open: bool,
    pub boards_tray_open: bool,
    pub phrases_tray_open: bool,
    pub board_name_input: String,
    pub hint_text: Option<String>,
    pub thumbs: ThumbCache,
    /// Exact toolbar-local logical bounds of interactive dark-glass surfaces (main pill + any
    /// open interactive tray), excluding transparent margins and non-interactive toasts/badges.
    pub interactive_rects: Vec<egui::Rect>,
    confirm_delete_board: Option<String>,
    theme_applied: bool,
    last_pinned_count: usize,
    last_show_ink: bool,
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
            stage_tray_open: false,
            boards_tray_open: false,
            phrases_tray_open: false,
            board_name_input: String::new(),
            hint_text: None,
            thumbs: ThumbCache::new(),
            interactive_rects: Vec::new(),
            confirm_delete_board: None,
            theme_applied: false,
            last_pinned_count: 6,
            last_show_ink: true,
        }
    }

    pub fn close_trays(&mut self) {
        self.ink_tray_open = false;
        self.stage_tray_open = false;
        self.boards_tray_open = false;
        self.phrases_tray_open = false;
        self.confirm_delete_board = None;
    }

    pub fn has_open_tray(&self) -> bool {
        self.ink_tray_open
            || self.stage_tray_open
            || self.boards_tray_open
            || self.phrases_tray_open
    }

    pub fn toggle_ink_tray(&mut self) {
        let next = !self.ink_tray_open;
        self.close_trays();
        self.ink_tray_open = next;
    }

    pub fn toggle_stage_tray(&mut self) {
        let next = !self.stage_tray_open;
        self.close_trays();
        self.stage_tray_open = next;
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

    fn shows_mode_badge(&self, state: &ToolbarState) -> bool {
        active_mode_badge(state).is_some()
            && (state.click_through || (!self.has_open_tray() && self.hint_text.is_none()))
    }

    fn compute_pill_width(
        pinned_count: usize,
        show_ink_button: bool,
        needs_permission: bool,
    ) -> f32 {
        // Pinned style buttons: 38px + 4px spacing each.
        let styles_w = pinned_count as f32 * 42.0;
        // Ink color swatch button: 34px + 4px spacing.
        let ink_w = if show_ink_button { 38.0 } else { 0.0 };
        // 5 presentation toggles (highlighter, eraser, hold, spotlight, stage): 34px + 4px each.
        let modes_w = 5.0 * 38.0;
        // 3 history/clear buttons (undo, redo, clear): 30px + 4px each.
        let history_w = 3.0 * 34.0;
        // 5 utility buttons: boards (38), phrases (38), sound (34), settings (34), exit (34).
        let util_w = 2.0 * 38.0 + 3.0 * 34.0;
        // Leading divider only shown when pinned styles are present.
        let divider_count = if pinned_count > 0 { 3.0 } else { 2.0 };
        // Dividers (10px each) + pill horizontal padding (20px) + tight outer margin (8px).
        let chrome_w = divider_count * 10.0 + 28.0;
        let perm_w = if needs_permission { 196.0 } else { 0.0 };

        styles_w + ink_w + modes_w + history_w + util_w + chrome_w + perm_w
    }

    fn compute_unclamped_size(
        &self,
        pinned_count: usize,
        show_ink_button: bool,
        state: &ToolbarState,
    ) -> (f32, f32) {
        let pill_w = Self::compute_pill_width(pinned_count, show_ink_button, state.needs_permission);
        let hint_min_w = if !self.has_open_tray() {
            self.hint_text
                .as_ref()
                .map(|h| (h.chars().count() as f32 * 6.8 + 40.0).clamp(240.0, 760.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        let w = pill_w.max(hint_min_w).max(540.0);

        let badge_extra = if self.shows_mode_badge(state) {
            28.0
        } else {
            0.0
        };

        let base_h = if self.boards_tray_open {
            if state.saved_boards.is_empty() {
                122.0
            } else {
                164.0
            }
        } else if self.stage_tray_open {
            160.0
        } else if self.phrases_tray_open {
            122.0
        } else if self.ink_tray_open {
            150.0
        } else if self.hint_text.is_some() {
            106.0
        } else {
            58.0
        };
        (w, base_h + badge_extra)
    }

    pub fn desired_size(&self, prefs: &Preferences, state: &ToolbarState) -> (f32, f32) {
        self.compute_unclamped_size(prefs.pinned_styles.len(), prefs.show_ink_button, state)
    }

    /// Computes toolbar `[width, height]` clamped to `max_width` for narrow or
    /// portrait monitors (e.g. 800px wide or 1080×1920), reserving compact
    /// horizontal scroll clearance when clamping occurs.
    pub fn desired_size_clamped(&self, state: &ToolbarState, max_width: f32) -> [f32; 2] {
        let (raw_w, raw_h) =
            self.compute_unclamped_size(self.last_pinned_count, self.last_show_ink, state);
        let extra_hint_h = self.wrapped_hint_extra_height(max_width);
        clamp_toolbar_dimensions(raw_w, raw_h + extra_hint_h, max_width)
    }

    /// Like `desired_size_clamped`, using exact `prefs` pinned/ink configuration.
    pub fn desired_size_for_viewport(
        &self,
        prefs: &Preferences,
        state: &ToolbarState,
        max_width: f32,
    ) -> [f32; 2] {
        let (raw_w, raw_h) = self.desired_size(prefs, state);
        let extra_hint_h = self.wrapped_hint_extra_height(max_width);
        clamp_toolbar_dimensions(raw_w, raw_h + extra_hint_h, max_width)
    }

    fn wrapped_hint_extra_height(&self, max_width: f32) -> f32 {
        if self.has_open_tray() {
            return 0.0;
        }
        let Some(ref hint) = self.hint_text else {
            return 0.0;
        };
        let safe_w = (max_width.max(320.0) - 40.0).max(160.0);
        let text_w = hint.chars().count() as f32 * 6.8;
        let lines = (text_w / safe_w).ceil().clamp(1.0, 4.0);
        if lines > 2.0 {
            (lines - 2.0) * 16.0
        } else {
            0.0
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        store: &mut AssetStore,
        state: &ToolbarState,
    ) -> Vec<ToolbarAction> {
        if !self.theme_applied {
            theme::configure_toolbar_context(ctx);
            self.theme_applied = true;
        }
        self.last_pinned_count = prefs.pinned_styles.len();
        self.last_show_ink = prefs.show_ink_button;
        self.interactive_rects.clear();
        let mut actions = Vec::new();

        if self.has_open_tray()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if self.confirm_delete_board.is_some() {
                self.confirm_delete_board = None;
            } else {
                self.close_trays();
            }
        }

        // Clear any stale delete confirmation if the board was already removed.
        if let Some(ref target) = self.confirm_delete_board {
            if !state.saved_boards.iter().any(|b| b == target) {
                self.confirm_delete_board = None;
            }
        }

        let pill_w = Self::compute_pill_width(
            prefs.pinned_styles.len(),
            prefs.show_ink_button,
            state.needs_permission,
        );
        let avail_screen_w = ctx.screen_rect().width();
        let needs_pill_scroll = avail_screen_w - 8.0 + 2.0 < pill_w;

        // Stack from the bottom up using separate TopBottomPanels so every panel
        // keeps standard top-down layout internally (preventing bottom_up + horizontal
        // vertical clipping) while the main pill stays stably anchored at the bottom.
        let pill_border = if state.click_through {
            theme::WARNING
        } else if state.eraser_mode {
            theme::DANGER_PILL_BORDER
        } else if state.hold_mode {
            theme::ACCENT_PILL_BORDER
        } else if state.spotlight_mode {
            theme::SPOTLIGHT_BORDER
        } else if state.highlighter_mode {
            theme::HIGHLIGHTER_BORDER
        } else {
            theme::GLASS_BORDER
        };

        egui::TopBottomPanel::bottom("toolbar_main_pill_panel")
            .show_separator_line(false)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(2, 2)))
            .show(ctx, |ui| {
                let panel_avail_w = ui.available_width();
                let pill_resp = horizontally_centered(
                    ui,
                    "toolbar_pill_width",
                    pill_w.min(panel_avail_w),
                    |ui| {
                        egui::Frame::NONE
                            .fill(theme::GLASS_BG)
                            .corner_radius(CornerRadius::same(16))
                            .stroke(Stroke::new(1.1_f32, pill_border))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                let mut draw_pill_items = |ui: &mut egui::Ui| {
                                    ui.spacing_mut().interact_size.y = 38.0;
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;

                                // Pinned pointer styles.
                                for (idx, style_id) in prefs.pinned_styles.iter().enumerate() {
                                    let selected = prefs.selected_style == *style_id;
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::splat(38.0), Sense::click());
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if selected {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::ACCENT_PILL_FILL,
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.2_f32, theme::ACCENT_BRIGHT),
                                            StrokeKind::Inside,
                                        );
                                    } else if resp.is_pointer_button_down_on() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::GLASS_ACTIVE_FILL,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::rgba_premul(255, 255, 255, 24),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.0_f32, theme::GLASS_BORDER),
                                            StrokeKind::Inside,
                                        );
                                    }
                                    if resp.has_focus() {
                                        theme::draw_focus_ring(ui.painter(), rect, 10);
                                    }

                                    let style_title = store
                                        .resolve_style(style_id)
                                        .map(|d| d.title)
                                        .unwrap_or_else(|| style_id.clone());
                                    let tip = if idx < 6 {
                                        let key = (idx + 1).to_string();
                                        format!(
                                            "{style_title} ({})",
                                            theme::format_shortcut(true, false, &key)
                                        )
                                    } else {
                                        style_title.clone()
                                    };

                                    if style_id == "laser" {
                                        ui.painter().circle_filled(
                                            rect.center(),
                                            8.5,
                                            theme::rgba_premul(255, 40, 30, 90),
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
                                    } else {
                                        theme::paint_style_fallback_monogram(
                                            ui.painter(),
                                            rect.shrink(4.0),
                                            &style_title,
                                        );
                                    }

                                    let kb_act = theme::is_keyboard_activated(ui, &resp);
                                    if resp.on_hover_text(tip).clicked() || kb_act {
                                        actions.push(ToolbarAction::PickStyle(style_id.clone()));
                                    }
                                }

                                if !prefs.pinned_styles.is_empty() {
                                    pill_divider(ui);
                                }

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
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if self.ink_tray_open {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::rgba_premul(139, 92, 246, 58),
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.2_f32, theme::ACCENT_BRIGHT),
                                            StrokeKind::Inside,
                                        );
                                        paint_tray_open_pip(
                                            ui.painter(),
                                            rect,
                                            theme::ACCENT_BRIGHT,
                                        );
                                    } else if resp.is_pointer_button_down_on() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::GLASS_ACTIVE_FILL,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(10),
                                            theme::GLASS_HOVER_FILL,
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::same(10),
                                            Stroke::new(1.0_f32, theme::GLASS_BORDER),
                                            StrokeKind::Inside,
                                        );
                                    }
                                    if resp.has_focus() {
                                        theme::draw_focus_ring(ui.painter(), rect, 10);
                                    }
                                    ui.painter().circle_filled(rect.center(), 7.5, col);
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        7.5,
                                        Stroke::new(1.0_f32, theme::rgba_premul(255, 255, 255, 95)),
                                    );
                                    let pen_dec = theme::format_shortcut(true, false, "[");
                                    let pen_inc = theme::format_shortcut(true, false, "]");
                                    let ink_tip = format!(
                                        "Ink, Pen ({pen_dec}/{pen_inc}) & Text size ({})",
                                        prefs.ink_choice.title()
                                    );
                                    let kb_act = theme::is_keyboard_activated(ui, &resp);
                                    if resp.on_hover_text(ink_tip).clicked() || kb_act {
                                        self.toggle_ink_tray();
                                    }
                                }

                                // Highlighter toggle.
                                let hi_key = theme::format_shortcut(true, false, "H");
                                let hi_tip = if state.highlighter_mode {
                                    format!("Highlighter ON ({hi_key}) — click to switch back to Pen")
                                } else {
                                    format!("Highlighter mode ({hi_key}) — wide translucent marker")
                                };
                                if pill_toggle_button(
                                    ui,
                                    state.highlighter_mode,
                                    false,
                                    theme::HIGHLIGHTER_ACCENT,
                                    &hi_tip,
                                    paint_highlighter_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleHighlighter);
                                }

                                // Eraser toggle.
                                let erase_key = theme::format_shortcut(true, false, "E");
                                let erase_tip = if state.eraser_mode {
                                    format!("Eraser ON ({erase_key}) — click or drag over strokes/text to remove")
                                } else {
                                    format!("Eraser tool ({erase_key}, or right-click any stroke/label)")
                                };
                                if pill_toggle_button(
                                    ui,
                                    state.eraser_mode,
                                    false,
                                    theme::DANGER,
                                    &erase_tip,
                                    paint_eraser_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleEraser);
                                }

                                // Hold / Pin annotations toggle.
                                let hold_key = theme::format_shortcut(true, false, "P");
                                let hold_tip = if state.hold_mode {
                                    format!("Hold ON ({hold_key}) — drawings & typed text stay pinned")
                                } else {
                                    format!("Hold annotations on screen ({hold_key})")
                                };
                                if pill_toggle_button(
                                    ui,
                                    state.hold_mode,
                                    false,
                                    theme::ACCENT_BRIGHT,
                                    &hold_tip,
                                    paint_pin_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleHold);
                                }

                                // Spotlight toggle.
                                let spot_key = theme::format_shortcut(true, false, "L");
                                let spot_tip = if state.spotlight_mode {
                                    format!("Cursor Spotlight ON ({spot_key} · scroll to resize, Shift+scroll dim)")
                                } else {
                                    format!("Cursor Spotlight dimmer ({spot_key})")
                                };
                                if pill_toggle_button(
                                    ui,
                                    state.spotlight_mode,
                                    false,
                                    theme::SPOTLIGHT_ACCENT,
                                    &spot_tip,
                                    paint_spotlight_icon,
                                ) {
                                    actions.push(ToolbarAction::ToggleSpotlight);
                                }

                                // Spotlight Stage tray toggle (shapes, pin, Focus Stops tour).
                                let shape_key = theme::format_shortcut(true, false, "G");
                                let pin_spot_key = theme::format_shortcut(true, false, "K");
                                let stop_key = theme::format_shortcut(true, false, "D");
                                let stage_tip = if state.focus_stop_count > 0 {
                                    format!(
                                        "Spotlight Stage ({} stops · Tab to glide · {stop_key} add)",
                                        state.focus_stop_count
                                    )
                                } else {
                                    format!(
                                        "Spotlight Stage — shapes ({shape_key}), Pin ({pin_spot_key}) & Focus Stops ({stop_key})"
                                    )
                                };
                                if pill_toggle_button(
                                    ui,
                                    self.stage_tray_open || state.spotlight_pinned,
                                    self.stage_tray_open,
                                    theme::WARNING,
                                    &stage_tip,
                                    |painter, center, col| {
                                        paint_stage_icon(painter, center, col);
                                        if let Some(badge) = board_badge_label(state.focus_stop_count) {
                                            let badge_c = center + Vec2::new(8.5, -8.0);
                                            painter.circle_filled(badge_c, 6.0, theme::WARNING);
                                            painter.text(
                                                badge_c,
                                                egui::Align2::CENTER_CENTER,
                                                badge,
                                                FontId::proportional(if state.focus_stop_count > 9 {
                                                    7.5
                                                } else {
                                                    8.5
                                                }),
                                                theme::DARK_ON_BRIGHT,
                                            );
                                        }
                                    },
                                ) {
                                    self.toggle_stage_tray();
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
                                                theme::ACCENT_FILL,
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
                                    "Open Settings",
                                    paint_settings_icon,
                                ) {
                                    self.close_trays();
                                    actions.push(ToolbarAction::OpenSettings);
                                }

                                // Exit button.
                                if pill_action_button(
                                    ui,
                                    true,
                                    "Exit overlay (Esc)",
                                    paint_exit_icon,
                                ) {
                                    self.close_trays();
                                    actions.push(ToolbarAction::Exit);
                                }

                                if state.needs_permission {
                                    let btn = egui::Button::new(
                                        RichText::new("⚠ Allow clicks & drawing")
                                            .color(theme::DARK_ON_BRIGHT)
                                            .strong(),
                                    )
                                    .fill(theme::WARNING)
                                    .corner_radius(CornerRadius::same(10));
                                    let resp = ui
                                        .add(btn)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.has_focus() {
                                        theme::draw_focus_ring(ui.painter(), resp.rect, 10);
                                    }
                                    if resp.clicked() {
                                        actions.push(ToolbarAction::RequestPermission);
                                    }
                                }
                            });
                                };
                                if needs_pill_scroll {
                                    let scroll_w = (panel_avail_w - 24.0)
                                        .clamp(120.0, ui.available_width().max(120.0));
                                    let out = egui::ScrollArea::horizontal()
                                        .id_salt("toolbar_main_pill_scroll")
                                        .max_width(scroll_w)
                                        .show(ui, draw_pill_items);
                                    paint_horizontal_overflow_cues(ui, &out);
                                } else {
                                    draw_pill_items(ui);
                                }
                            })
                    },
                );
                self.interactive_rects.push(pill_resp.response.rect);
            });

        // High-contrast accessible mode badge anchored directly above the main pill.
        if self.shows_mode_badge(state) {
            if let Some((label, bg, fg)) = active_mode_badge(state) {
                egui::TopBottomPanel::bottom("toolbar_mode_badge_panel")
                    .show_separator_line(false)
                    .frame(egui::Frame::NONE.inner_margin(Margin {
                        left: 4,
                        right: 4,
                        top: 2,
                        bottom: 3,
                    }))
                    .show(ctx, |ui| {
                        let est_badge_w = (label.chars().count() as f32 * 6.4 + 24.0).max(76.0);
                        horizontally_centered(ui, "toolbar_badge_width", est_badge_w, |ui| {
                            egui::Frame::NONE
                                .fill(bg)
                                .corner_radius(CornerRadius::same(10))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    theme::rgba_premul(255, 255, 255, 70),
                                ))
                                .inner_margin(Margin::symmetric(10, 3))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(label)
                                            .size(10.5)
                                            .strong()
                                            .color(fg),
                                    );
                                })
                        });
                    });
            }
        }

        // Optional mutually-exclusive tray or hint anchored directly above the pill/badge.
        if self.ink_tray_open
            || self.stage_tray_open
            || self.boards_tray_open
            || self.phrases_tray_open
            || self.hint_text.is_some()
        {
            egui::TopBottomPanel::bottom("toolbar_tray_panel")
                .show_separator_line(false)
                .frame(egui::Frame::NONE.inner_margin(Margin {
                    left: 4,
                    right: 4,
                    top: 2,
                    bottom: 4,
                }))
                .show(ctx, |ui| {
                    // Measure panel width BEFORE centering pad so tray scroll caps are
                    // completely invariant with respect to pad (no multi-frame creep!).
                    let panel_avail_w = ui.available_width();
                    let max_tray_w = (panel_avail_w - 4.0).max(200.0);
                    if self.ink_tray_open {
                        let r = horizontally_centered(
                            ui,
                            "toolbar_ink_tray_w",
                            370.0_f32.min(max_tray_w),
                            |ui| self.draw_ink_tray(ui, prefs, max_tray_w, &mut actions),
                        );
                        self.interactive_rects.push(r.response.rect);
                    } else if self.stage_tray_open {
                        let r = horizontally_centered(
                            ui,
                            "toolbar_stage_tray_w",
                            460.0_f32.min(max_tray_w),
                            |ui| self.draw_stage_tray(ui, state, max_tray_w, &mut actions),
                        );
                        self.interactive_rects.push(r.response.rect);
                    } else if self.boards_tray_open {
                        let r = horizontally_centered(
                            ui,
                            "toolbar_boards_tray_w",
                            460.0_f32.min(max_tray_w),
                            |ui| self.draw_boards_tray(ui, state, max_tray_w, &mut actions),
                        );
                        self.interactive_rects.push(r.response.rect);
                    } else if self.phrases_tray_open {
                        let r = horizontally_centered(
                            ui,
                            "toolbar_phrases_tray_w",
                            420.0_f32.min(max_tray_w),
                            |ui| self.draw_phrases_tray(ui, prefs, max_tray_w, &mut actions),
                        );
                        self.interactive_rects.push(r.response.rect);
                    } else if let Some(ref hint) = self.hint_text {
                        let max_w = (panel_avail_w - 28.0).max(180.0);
                        let est_w = (hint.chars().count() as f32 * 6.8 + 28.0).min(panel_avail_w);
                        horizontally_centered(ui, "toolbar_hint_w", est_w, |ui| {
                            egui::Frame::NONE
                                .fill(theme::rgba_premul(24, 24, 28, 228))
                                .corner_radius(CornerRadius::same(12))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    theme::rgba_premul(255, 255, 255, 26),
                                ))
                                .inner_margin(Margin::symmetric(12, 6))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_max_width(max_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(hint)
                                                    .size(12.0)
                                                    .color(theme::TEXT_PRIMARY),
                                            )
                                            .wrap(),
                                        );
                                    });
                                })
                        });
                    }
                });
        }

        // Transparent empty remainder so egui covers the window cleanly.
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |_| {});

        actions
    }

    fn draw_ink_tray(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        max_tray_w: f32,
        actions: &mut Vec<ToolbarAction>,
    ) -> egui::InnerResponse<()> {
        let inner_max_w = (max_tray_w - 20.0).max(180.0);
        let needs_scroll = inner_max_w < 336.0;
        tray_frame().show(ui, |ui| {
            let mut draw_rows = |ui: &mut egui::Ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.spacing_mut().interact_size.y = 26.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for &choice in InkChoice::ALL {
                            let selected = prefs.ink_choice == choice;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if selected {
                                ui.painter().circle_stroke(
                                    rect.center(),
                                    11.5,
                                    Stroke::new(1.8_f32, Color32::WHITE),
                                );
                            } else if resp.is_pointer_button_down_on() {
                                ui.painter().circle_filled(
                                    rect.center(),
                                    12.0,
                                    theme::GLASS_ACTIVE_FILL,
                                );
                            } else if resp.hovered() {
                                ui.painter().circle_filled(
                                    rect.center(),
                                    12.0,
                                    theme::GLASS_BORDER,
                                );
                            }
                            if resp.has_focus() {
                                theme::draw_focus_ring(ui.painter(), rect, 13);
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
                                                theme::rgba_premul(255, 255, 255, 95),
                                            ),
                                        );
                                    }
                                }
                                None => {
                                    theme::paint_ink_match_emblem(ui.painter(), rect.center(), 8.0);
                                }
                            }
                            let kb_act = theme::is_keyboard_activated(ui, &resp);
                            if resp.on_hover_text(choice.title()).clicked() || kb_act {
                                actions.push(ToolbarAction::SetInkChoice(choice));
                            }
                        }
                    });

                    // Second row: Pen thickness presets + Typewriter text scale presets.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            RichText::new("Pen:")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        for (lbl, scale) in [("S", 0.65_f32), ("M", 1.0), ("L", 1.45), ("XL", 2.0)]
                        {
                            let active = (prefs.pen_width_scale - scale).abs() < 0.18;
                            let btn = egui::Button::new(
                                RichText::new(lbl)
                                    .size(11.0)
                                    .strong()
                                    .color(if active {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_PRIMARY
                                    }),
                            )
                            .fill(if active {
                                theme::rgba_premul(139, 92, 246, 105)
                            } else {
                                theme::rgba_premul(255, 255, 255, 16)
                            })
                            .stroke(if active {
                                Stroke::new(1.0_f32, theme::ACCENT_BRIGHT)
                            } else {
                                Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                            })
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(24.0, 22.0));
                            let resp = ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!("Pen thickness {lbl}"));
                            if resp.has_focus() {
                                theme::draw_focus_ring(ui.painter(), resp.rect, 6);
                            }
                            if resp.clicked() {
                                actions.push(ToolbarAction::SetPenWidthScale(scale));
                            }
                        }

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Text:")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        for (lbl, scale) in [("S", 0.75_f32), ("M", 1.0), ("L", 1.3)] {
                            let active = (prefs.typewriter_scale - scale).abs() < 0.12;
                            let btn = egui::Button::new(
                                RichText::new(lbl)
                                    .size(11.0)
                                    .strong()
                                    .color(if active {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_PRIMARY
                                    }),
                            )
                            .fill(if active {
                                theme::rgba_premul(56, 189, 248, 95)
                            } else {
                                theme::rgba_premul(255, 255, 255, 16)
                            })
                            .stroke(if active {
                                Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248))
                            } else {
                                Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                            })
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(24.0, 22.0));
                            let resp = ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!("Typewriter text size {lbl}"));
                            if resp.has_focus() {
                                theme::draw_focus_ring(ui.painter(), resp.rect, 6);
                            }
                            if resp.clicked() {
                                actions.push(ToolbarAction::SetTypewriterScale(scale));
                            }
                        }
                    });
                });
            };
            if needs_scroll {
                let out = egui::ScrollArea::horizontal()
                    .id_salt("toolbar_ink_tray_scroll")
                    .max_width(inner_max_w)
                    .show(ui, draw_rows);
                paint_horizontal_overflow_cues(ui, &out);
            } else {
                draw_rows(ui);
            }
        })
    }

    fn draw_stage_tray(
        &mut self,
        ui: &mut egui::Ui,
        state: &ToolbarState,
        max_tray_w: f32,
        actions: &mut Vec<ToolbarAction>,
    ) -> egui::InnerResponse<()> {
        let inner_max_w = (max_tray_w - 20.0).max(180.0);
        let row1_needs_scroll = inner_max_w < 340.0;
        tray_frame().show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.spacing_mut().interact_size.y = 24.0;

                // Row 1: Spotlight shape selector + Pin + Size +/-
                let shape_key = theme::format_shortcut(true, false, "G");
                let pin_spot_key = theme::format_shortcut(true, false, "K");
                let mut draw_row1 = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        for &shape in SpotlightShape::ALL {
                            let active = state.spotlight_shape == shape;
                            let shape_tip = match shape {
                                SpotlightShape::Circle => {
                                    format!("Circular cursor spotlight ({shape_key} to cycle)")
                                }
                                SpotlightShape::Slit => {
                                    format!("Horizontal reading slit ({shape_key} to cycle)")
                                }
                                SpotlightShape::Rect => {
                                    format!("Rounded rectangular focus box ({shape_key} to cycle)")
                                }
                            };
                            let btn = egui::Button::new(
                                RichText::new(shape.title())
                                    .size(11.5)
                                    .strong()
                                    .color(if active {
                                        Color32::WHITE
                                    } else {
                                        theme::TEXT_PRIMARY
                                    }),
                            )
                            .fill(if active {
                                theme::SPOTLIGHT_SOFT
                            } else {
                                theme::rgba_premul(255, 255, 255, 16)
                            })
                            .stroke(if active {
                                Stroke::new(1.0_f32, theme::SPOTLIGHT_ACCENT)
                            } else {
                                Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                            })
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(0.0, 24.0));
                            let resp = ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(shape_tip);
                            if resp.has_focus() {
                                theme::draw_focus_ring(ui.painter(), resp.rect, 7);
                            }
                            if resp.clicked() {
                                actions.push(ToolbarAction::SetSpotlightShape(shape));
                            }
                        }

                        let pin_btn = egui::Button::new(
                            RichText::new(if state.spotlight_pinned { "Pinned" } else { "Pin" })
                                .size(11.5)
                                .strong()
                                .color(if state.spotlight_pinned {
                                    theme::DARK_ON_BRIGHT
                                } else {
                                    theme::TEXT_PRIMARY
                                }),
                        )
                        .fill(if state.spotlight_pinned {
                            theme::WARNING
                        } else {
                            theme::rgba_premul(255, 255, 255, 18)
                        })
                        .stroke(if state.spotlight_pinned {
                            Stroke::new(1.0_f32, theme::rgba_premul(255, 255, 255, 70))
                        } else {
                            Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                        })
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 24.0));
                        let pin_resp = ui
                            .add(pin_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "Pin spotlight in place ({pin_spot_key}) so your hand can move freely"
                            ));
                        if pin_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), pin_resp.rect, 7);
                        }
                        if pin_resp.clicked() {
                            actions.push(ToolbarAction::ToggleSpotlightPin);
                        }

                        let minus_btn = egui::Button::new(
                            RichText::new("−")
                                .size(13.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        )
                        .fill(theme::rgba_premul(255, 255, 255, 16))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(24.0, 24.0));
                        let minus_resp = ui
                            .add(minus_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Shrink spotlight");
                        if minus_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), minus_resp.rect, 6);
                        }
                        if minus_resp.clicked() {
                            actions.push(ToolbarAction::AdjustSpotlightRadius(-28.0));
                        }

                        let plus_btn = egui::Button::new(
                            RichText::new("+")
                                .size(13.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        )
                        .fill(theme::rgba_premul(255, 255, 255, 16))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(24.0, 24.0));
                        let plus_resp = ui
                            .add(plus_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Expand spotlight");
                        if plus_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), plus_resp.rect, 6);
                        }
                        if plus_resp.clicked() {
                            actions.push(ToolbarAction::AdjustSpotlightRadius(28.0));
                        }
                    });
                };

                if row1_needs_scroll {
                    let out = egui::ScrollArea::horizontal()
                        .id_salt("toolbar_stage_row1_scroll")
                        .max_width(inner_max_w)
                        .show(ui, draw_row1);
                    paint_horizontal_overflow_cues(ui, &out);
                } else {
                    draw_row1(ui);
                }

                // Row 2: Focus Stops tour controls (always bounded to `inner_max_w`).
                let stop_key = theme::format_shortcut(true, false, "D");
                let prev_stop_key = theme::format_shortcut(false, true, "Tab");
                let mut draw_row2 = |ui: &mut egui::Ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let add_btn = egui::Button::new(
                            RichText::new("+ Stop")
                                .size(11.5)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(theme::ACCENT_FILL)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, 24.0));
                        let add_resp = ui
                            .add(add_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "Drop a numbered Focus Stop ({stop_key} · saved inside Boards)"
                            ));
                        if add_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), add_resp.rect, 7);
                        }
                        if add_resp.clicked() {
                            actions.push(ToolbarAction::AddFocusStop);
                        }

                        let has_stops = state.focus_stop_count > 0;
                        let nav_sense = if has_stops {
                            Sense::click()
                        } else {
                            Sense::hover()
                        };
                        let nav_color = if has_stops {
                            theme::TEXT_PRIMARY
                        } else {
                            Color32::from_gray(110)
                        };

                        let (prev_rect, mut prev_resp) =
                            ui.allocate_exact_size(Vec2::new(26.0, 24.0), nav_sense);
                        if has_stops {
                            prev_resp = prev_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                        let prev_bg = if has_stops && prev_resp.is_pointer_button_down_on() {
                            theme::GLASS_ACTIVE_FILL
                        } else if has_stops && prev_resp.hovered() {
                            theme::rgba_premul(255, 255, 255, 32)
                        } else {
                            theme::rgba_premul(255, 255, 255, 16)
                        };
                        ui.painter()
                            .rect_filled(prev_rect, CornerRadius::same(6), prev_bg);
                        if has_stops && prev_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), prev_rect, 6);
                        }
                        let pc = prev_rect.center();
                        ui.painter().add(Shape::convex_polygon(
                            vec![
                                Pos2::new(pc.x - 4.0, pc.y),
                                Pos2::new(pc.x + 3.0, pc.y - 4.5),
                                Pos2::new(pc.x + 3.0, pc.y + 4.5),
                            ],
                            nav_color,
                            Stroke::NONE,
                        ));
                        let prev_tip = if has_stops {
                            format!("Previous Focus Stop ({prev_stop_key})")
                        } else {
                            format!("Add Focus Stops ({stop_key}) to glide with {prev_stop_key}")
                        };
                        let prev_kb = has_stops && theme::is_keyboard_activated(ui, &prev_resp);
                        let prev_resp = prev_resp.on_hover_text(prev_tip);
                        if has_stops && (prev_resp.clicked() || prev_kb) {
                            actions.push(ToolbarAction::PrevFocusStop);
                        }

                        let (next_rect, mut next_resp) =
                            ui.allocate_exact_size(Vec2::new(26.0, 24.0), nav_sense);
                        if has_stops {
                            next_resp = next_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        }
                        let next_bg = if has_stops && next_resp.is_pointer_button_down_on() {
                            theme::GLASS_ACTIVE_FILL
                        } else if has_stops && next_resp.hovered() {
                            theme::rgba_premul(255, 255, 255, 32)
                        } else {
                            theme::rgba_premul(255, 255, 255, 16)
                        };
                        ui.painter()
                            .rect_filled(next_rect, CornerRadius::same(6), next_bg);
                        if has_stops && next_resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), next_rect, 6);
                        }
                        let nc = next_rect.center();
                        ui.painter().add(Shape::convex_polygon(
                            vec![
                                Pos2::new(nc.x + 4.0, nc.y),
                                Pos2::new(nc.x - 3.0, nc.y - 4.5),
                                Pos2::new(nc.x - 3.0, nc.y + 4.5),
                            ],
                            nav_color,
                            Stroke::NONE,
                        ));
                        let next_tip = if has_stops {
                            "Next Focus Stop (Tab)".to_string()
                        } else {
                            format!("Add Focus Stops ({stop_key}) to glide with Tab")
                        };
                        let next_kb = has_stops && theme::is_keyboard_activated(ui, &next_resp);
                        let next_resp = next_resp.on_hover_text(next_tip);
                        if has_stops && (next_resp.clicked() || next_kb) {
                            actions.push(ToolbarAction::NextFocusStop);
                        }

                        if has_stops {
                            let chips_budget = (inner_max_w - 180.0).clamp(72.0, 260.0);
                            let mut draw_chips = |ui: &mut egui::Ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    for idx in 0..state.focus_stop_count {
                                        let is_cur = state.active_focus_stop == Some(idx);
                                        let chip = egui::Button::new(
                                            RichText::new(format!("{}", idx + 1))
                                                .size(11.0)
                                                .strong()
                                                .color(if is_cur {
                                                    theme::DARK_ON_BRIGHT
                                                } else {
                                                    theme::TEXT_PRIMARY
                                                }),
                                        )
                                        .fill(if is_cur {
                                            theme::WARNING
                                        } else {
                                            theme::rgba_premul(255, 255, 255, 20)
                                        })
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(22.0, 22.0));
                                        let resp = ui
                                            .add(chip)
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(format!("Glide to Stop {}", idx + 1));
                                        if resp.has_focus() {
                                            theme::draw_focus_ring(ui.painter(), resp.rect, 6);
                                        }
                                        if resp.clicked() {
                                            actions.push(ToolbarAction::JumpToFocusStop(idx));
                                        }
                                    }
                                });
                            };
                            if state.focus_stop_count as f32 * 26.0 > chips_budget {
                                let out = egui::ScrollArea::horizontal()
                                    .id_salt("toolbar_stage_stops_scroll")
                                    .max_width(chips_budget)
                                    .show(ui, draw_chips);
                                paint_horizontal_overflow_cues(ui, &out);
                            } else {
                                draw_chips(ui);
                            }

                            let clr_btn = egui::Button::new(
                                RichText::new("Clear")
                                    .size(11.0)
                                    .strong()
                                    .color(theme::DANGER),
                            )
                            .fill(theme::DANGER_SOFT)
                            .stroke(Stroke::new(1.0_f32, theme::DANGER_BORDER))
                            .corner_radius(CornerRadius::same(6))
                            .min_size(Vec2::new(0.0, 22.0));
                            let clr_resp = ui
                                .add(clr_btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Remove all Focus Stops");
                            if clr_resp.has_focus() {
                                theme::draw_focus_ring(ui.painter(), clr_resp.rect, 6);
                            }
                            if clr_resp.clicked() {
                                actions.push(ToolbarAction::ClearFocusStops);
                            }
                        } else {
                            let hint_max_w = (inner_max_w - 134.0).max(60.0);
                            let hint_font = FontId::proportional(11.0);
                            let fitted = theme::truncate_text_to_width(
                                ui.painter(),
                                "Drop stops, then press Tab to glide between them",
                                &hint_font,
                                hint_max_w,
                            );
                            ui.label(
                                RichText::new(fitted)
                                    .size(11.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        }
                    });
                };

                let row2_needs_scroll = inner_max_w < 300.0 && state.focus_stop_count > 0;
                if row2_needs_scroll {
                    let out = egui::ScrollArea::horizontal()
                        .id_salt("toolbar_stage_row2_scroll")
                        .max_width(inner_max_w)
                        .show(ui, draw_row2);
                    paint_horizontal_overflow_cues(ui, &out);
                } else {
                    draw_row2(ui);
                }
            });
        })
    }

    fn draw_boards_tray(
        &mut self,
        ui: &mut egui::Ui,
        state: &ToolbarState,
        max_tray_w: f32,
        actions: &mut Vec<ToolbarAction>,
    ) -> egui::InnerResponse<()> {
        let inner_max_w = (max_tray_w - 20.0).max(180.0);
        let next_auto_name = next_board_name(&state.saved_boards);
        let typed = self.board_name_input.trim().to_string();
        let will_overwrite = !typed.is_empty()
            && state
                .saved_boards
                .iter()
                .any(|b| b.eq_ignore_ascii_case(&typed));

        tray_frame().show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.spacing_mut().interact_size.y = 26.0;

                // Top row: board name input + Save Current/Overwrite + PNG export.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let input_w = (inner_max_w - 156.0).clamp(104.0, 210.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.board_name_input)
                            .hint_text(format!("Name ({next_auto_name})"))
                            .desired_width(input_w)
                            .char_limit(48)
                            .margin(Margin::symmetric(8, 4)),
                    );
                    let enter_pressed = (edit.lost_focus() || edit.has_focus())
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    let btn_label = if will_overwrite {
                        "Overwrite"
                    } else if inner_max_w < 310.0 {
                        "Save"
                    } else {
                        "Save Current"
                    };
                    let btn_fill = if will_overwrite {
                        theme::WARNING
                    } else {
                        theme::ACCENT_FILL
                    };
                    let btn_text_col = if will_overwrite {
                        theme::DARK_ON_BRIGHT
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

                    let save_resp = ui
                        .add(save_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if will_overwrite {
                            format!("Overwrite existing board \"{typed}\"")
                        } else {
                            "Save visible ink & text as a board snapshot".to_string()
                        });
                    if save_resp.has_focus() {
                        theme::draw_focus_ring(ui.painter(), save_resp.rect, 8);
                    }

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

                    let png_btn = egui::Button::new(
                        RichText::new("PNG")
                            .size(11.5)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(theme::SUCCESS_SOFT)
                    .stroke(Stroke::new(1.0_f32, theme::SUCCESS_BORDER))
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(0.0, 24.0));
                    let png_resp = ui
                        .add(png_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Export current ink & typed notes as transparent PNG");
                    if png_resp.has_focus() {
                        theme::draw_focus_ring(ui.painter(), png_resp.rect, 8);
                    }
                    if png_resp.clicked() {
                        actions.push(ToolbarAction::ExportPng);
                    }
                });

                // Second row: saved board chips (click-to-load & two-step delete confirm)
                // or compact empty-state hint.
                if state.saved_boards.is_empty() {
                    let hint_font = FontId::proportional(11.5);
                    let fitted = theme::truncate_text_to_width(
                        ui.painter(),
                        "No saved boards yet — save your current ink & notes",
                        &hint_font,
                        inner_max_w,
                    );
                    ui.label(RichText::new(fitted).size(11.5).color(theme::TEXT_MUTED));
                } else {
                    let max_scroll_w = tray_scroll_max_width(max_tray_w);
                    let chip_label_font = FontId::proportional(12.0);
                    let max_chip_label_w = (max_scroll_w - 72.0).clamp(72.0, 160.0);
                    let out = egui::ScrollArea::horizontal()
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
                                        theme::DANGER_PILL_BORDER
                                    } else {
                                        theme::rgba_premul(255, 255, 255, 28)
                                    };
                                    egui::Frame::NONE
                                        .fill(if confirming {
                                            theme::DANGER_SOFT
                                        } else {
                                            theme::rgba_premul(255, 255, 255, 16)
                                        })
                                        .corner_radius(CornerRadius::same(8))
                                        .stroke(Stroke::new(1.0_f32, chip_stroke))
                                        .inner_margin(Margin::symmetric(8, 3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                let display_name = theme::truncate_text_to_width(
                                                    ui.painter(),
                                                    name,
                                                    &chip_label_font,
                                                    max_chip_label_w,
                                                );
                                                let load_btn = egui::Button::new(
                                                    RichText::new(display_name)
                                                        .size(12.0)
                                                        .color(theme::TEXT_PRIMARY),
                                                )
                                                .frame(false);
                                                let load_resp = ui
                                                    .add(load_btn)
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(format!("Load \"{name}\""));
                                                if load_resp.has_focus() {
                                                    theme::draw_focus_ring(
                                                        ui.painter(),
                                                        load_resp.rect,
                                                        4,
                                                    );
                                                }
                                                if load_resp.clicked() {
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
                                                    let ok_resp = ui
                                                        .add(ok_del)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(format!(
                                                            "Click to permanently delete \"{name}\""
                                                        ));
                                                    if ok_resp.has_focus() {
                                                        theme::draw_focus_ring(
                                                            ui.painter(),
                                                            ok_resp.rect,
                                                            4,
                                                        );
                                                    }
                                                    if ok_resp.clicked() {
                                                        actions.push(ToolbarAction::DeleteBoard(
                                                            name.clone(),
                                                        ));
                                                        self.confirm_delete_board = None;
                                                    }
                                                    let cancel_del = egui::Button::new(
                                                        RichText::new("×")
                                                            .size(12.0)
                                                            .color(theme::TEXT_SECONDARY),
                                                    )
                                                    .frame(false);
                                                    let cancel_resp = ui
                                                        .add(cancel_del)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text("Cancel delete (Esc)");
                                                    if cancel_resp.has_focus() {
                                                        theme::draw_focus_ring(
                                                            ui.painter(),
                                                            cancel_resp.rect,
                                                            4,
                                                        );
                                                    }
                                                    if cancel_resp.clicked() {
                                                        self.confirm_delete_board = None;
                                                    }
                                                } else {
                                                    let del_btn = egui::Button::new(
                                                        RichText::new("×")
                                                            .size(13.0)
                                                            .color(theme::DANGER),
                                                    )
                                                    .frame(false);
                                                    let del_resp = ui
                                                        .add(del_btn)
                                                        .on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        )
                                                        .on_hover_text(format!("Delete \"{name}\""));
                                                    if del_resp.has_focus() {
                                                        theme::draw_focus_ring(
                                                            ui.painter(),
                                                            del_resp.rect,
                                                            4,
                                                        );
                                                    }
                                                    if del_resp.clicked() {
                                                        self.confirm_delete_board =
                                                            Some(name.clone());
                                                    }
                                                }
                                            });
                                        });
                                }
                            });
                        });
                    paint_horizontal_overflow_cues(ui, &out);
                }
            });
        })
    }

    fn draw_phrases_tray(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        max_tray_w: f32,
        actions: &mut Vec<ToolbarAction>,
    ) -> egui::InnerResponse<()> {
        let inner_max_w = (max_tray_w - 20.0).max(180.0);
        tray_frame().show(ui, |ui| {
            ui.spacing_mut().interact_size.y = 26.0;
            if prefs.quick_phrases.is_empty() {
                ui.vertical(|ui| {
                    ui.set_max_width(inner_max_w);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "No quick phrases — add some in Settings → Presentation",
                            )
                            .size(12.0)
                            .color(theme::TEXT_SECONDARY),
                        )
                        .wrap(),
                    );
                });
            } else {
                let max_scroll_w = tray_scroll_max_width(max_tray_w);
                let phrase_font = FontId::proportional(12.0);
                let max_phrase_label_w = (max_scroll_w - 32.0).clamp(80.0, 200.0);
                let out = egui::ScrollArea::horizontal()
                    .id_salt("toolbar_phrases_scroll")
                    .max_width(max_scroll_w)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for phrase in &prefs.quick_phrases {
                                let display_phrase = theme::truncate_text_to_width(
                                    ui.painter(),
                                    phrase,
                                    &phrase_font,
                                    max_phrase_label_w,
                                );
                                let btn = egui::Button::new(
                                    RichText::new(display_phrase)
                                        .size(12.0)
                                        .strong()
                                        .color(theme::TEXT_PRIMARY),
                                )
                                .fill(theme::SUCCESS_SOFT)
                                .stroke(Stroke::new(1.0_f32, theme::SUCCESS_BORDER))
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(0.0, 26.0));
                                let resp = ui
                                    .add(btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(format!("Click to live-type: \"{phrase}\""));
                                if resp.has_focus() {
                                    theme::draw_focus_ring(ui.painter(), resp.rect, 8);
                                }
                                if resp.clicked() {
                                    actions.push(ToolbarAction::StampPhrase(phrase.clone()));
                                    self.phrases_tray_open = false;
                                }
                            }
                        });
                    });
                paint_horizontal_overflow_cues(ui, &out);
            }
        })
    }
}

/// Horizontally centers a shrink-wrapped child widget (such as a dark-glass pill
/// or tray `Frame`) inside a top-down container without stretching it full-width
/// or inverting its internal layout.
fn horizontally_centered<R>(
    ui: &mut egui::Ui,
    id_salt: &str,
    est_width: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> egui::InnerResponse<R>,
) -> egui::InnerResponse<R> {
    let id = egui::Id::new(id_salt);
    let avail_w = ui.available_width();
    let measured_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(id))
        .unwrap_or(est_width)
        .min(avail_w);
    let pad = ((avail_w - measured_w) * 0.5).max(0.0);
    ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if pad > 0.5 {
            ui.add_space(pad);
        }
        let resp = add_contents(ui);
        let actual_w = resp.response.rect.width();
        if (actual_w - measured_w).abs() > 0.5 && actual_w > 1.0 {
            ui.ctx().data_mut(|d| d.insert_temp(id, actual_w));
            ui.ctx().request_repaint();
        }
        resp
    })
    .inner
}

/// Returns a high-contrast `(label, bg_color, text_color)` badge describing the
/// highest-priority active modal state so color-blind users can read active
/// modes without relying solely on border tint.
pub fn active_mode_badge(state: &ToolbarState) -> Option<(&'static str, Color32, Color32)> {
    if state.click_through {
        Some(("CLICK-THROUGH", theme::WARNING, theme::DARK_ON_BRIGHT))
    } else if state.eraser_mode {
        Some(("ERASER", theme::DANGER, Color32::from_rgb(24, 10, 12)))
    } else if state.hold_mode && state.spotlight_mode {
        Some((
            "HOLD • SPOTLIGHT",
            theme::ACCENT_BRIGHT,
            Color32::from_rgb(18, 14, 28),
        ))
    } else if state.hold_mode {
        Some((
            "HOLD",
            theme::ACCENT_BRIGHT,
            Color32::from_rgb(18, 14, 28),
        ))
    } else if state.spotlight_mode && state.spotlight_pinned {
        Some((
            "SPOTLIGHT • PINNED",
            Color32::from_rgb(56, 189, 248),
            Color32::from_rgb(10, 22, 30),
        ))
    } else if state.spotlight_mode {
        Some((
            "SPOTLIGHT",
            Color32::from_rgb(56, 189, 248),
            Color32::from_rgb(10, 22, 30),
        ))
    } else if state.highlighter_mode {
        Some((
            "HIGHLIGHTER",
            Color32::from_rgb(255, 204, 0),
            theme::DARK_ON_BRIGHT,
        ))
    } else {
        None
    }
}

fn clamp_toolbar_dimensions(raw_w: f32, raw_h: f32, max_width: f32) -> [f32; 2] {
    let safe_max = max_width.max(320.0);
    if raw_w > safe_max {
        // Reserve 10px for compact horizontal scrollbar clearance on narrow displays.
        [safe_max, raw_h + 10.0]
    } else {
        [raw_w, raw_h]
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
        .fill(theme::GLASS_TRAY_BG)
        .corner_radius(CornerRadius::same(14))
        .stroke(Stroke::new(1.0_f32, theme::rgba_premul(255, 255, 255, 32)))
        .inner_margin(Margin::symmetric(10, 7))
}

fn pill_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(6.0, 24.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 2.0),
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0_f32, theme::rgba_premul(255, 255, 255, 28)),
    );
}

fn paint_tray_open_pip(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let pip_rect = egui::Rect::from_center_size(
        Pos2::new(rect.center().x, rect.top() + 2.5),
        Vec2::new(10.0, 2.2),
    );
    painter.rect_filled(pip_rect, CornerRadius::same(1), color);
}

/// Paints subtle non-interactive dark-glass edge fades and directional chevrons
/// when a horizontal `ScrollArea` has off-screen items to the left or right.
fn paint_horizontal_overflow_cues<R>(
    ui: &egui::Ui,
    out: &egui::scroll_area::ScrollAreaOutput<R>,
) {
    let viewport = out.inner_rect;
    if viewport.width() < 28.0 || viewport.height() < 8.0 {
        return;
    }
    let can_left = out.state.offset.x > 1.5;
    let can_right = out.state.offset.x + viewport.width() < out.content_size.x - 1.5;
    if !can_left && !can_right {
        return;
    }

    let painter = ui.painter_at(viewport);
    let fade_steps: [(f32, u8); 3] = [(5.0, 195), (5.0, 115), (4.0, 45)];
    let chevron_stroke = Stroke::new(1.3_f32, theme::TEXT_SECONDARY);
    let cy = viewport.center().y;

    if can_left {
        let mut x = viewport.left();
        for (w, alpha) in fade_steps {
            let strip = egui::Rect::from_min_max(
                Pos2::new(x, viewport.top()),
                Pos2::new((x + w).min(viewport.right()), viewport.bottom()),
            );
            painter.rect_filled(strip, CornerRadius::ZERO, theme::rgba_premul(22, 22, 27, alpha));
            x += w;
        }
        let cx = viewport.left() + 4.5;
        painter.line_segment(
            [Pos2::new(cx + 2.5, cy - 3.5), Pos2::new(cx - 1.5, cy)],
            chevron_stroke,
        );
        painter.line_segment(
            [Pos2::new(cx - 1.5, cy), Pos2::new(cx + 2.5, cy + 3.5)],
            chevron_stroke,
        );
    }

    if can_right {
        let mut x = viewport.right();
        for (w, alpha) in fade_steps {
            let strip = egui::Rect::from_min_max(
                Pos2::new((x - w).max(viewport.left()), viewport.top()),
                Pos2::new(x, viewport.bottom()),
            );
            painter.rect_filled(strip, CornerRadius::ZERO, theme::rgba_premul(22, 22, 27, alpha));
            x -= w;
        }
        let cx = viewport.right() - 4.5;
        painter.line_segment(
            [Pos2::new(cx - 2.5, cy - 3.5), Pos2::new(cx + 1.5, cy)],
            chevron_stroke,
        );
        painter.line_segment(
            [Pos2::new(cx + 1.5, cy), Pos2::new(cx - 2.5, cy + 3.5)],
            chevron_stroke,
        );
    }
}

fn pill_toggle_button(
    ui: &mut egui::Ui,
    active: bool,
    tray_open: bool,
    accent: Color32,
    tip: &str,
    paint_icon: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if active {
        let fill_alpha = if resp.is_pointer_button_down_on() {
            84
        } else if resp.hovered() {
            72
        } else {
            58
        };
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            theme::with_alpha_premul(accent, fill_alpha),
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.2_f32, theme::with_alpha_premul(accent, 210)),
            StrokeKind::Inside,
        );
        if tray_open {
            paint_tray_open_pip(ui.painter(), rect, accent);
        }
    } else if resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), theme::GLASS_ACTIVE_FILL);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(10), theme::GLASS_HOVER_FILL);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, theme::GLASS_BORDER),
            StrokeKind::Inside,
        );
    }
    if resp.has_focus() {
        theme::draw_focus_ring(ui.painter(), rect, 10);
    }
    let icon_col = if active {
        accent
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(215)
    };
    paint_icon(ui.painter(), rect.center(), icon_col);
    let kb_act = theme::is_keyboard_activated(ui, &resp);
    resp.on_hover_text(tip).clicked() || kb_act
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
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(30.0, 34.0), sense);
    if enabled {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if enabled && resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), theme::GLASS_ACTIVE_FILL);
    } else if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), theme::GLASS_HOVER_FILL);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, theme::GLASS_BORDER),
            StrokeKind::Inside,
        );
    }
    if enabled && resp.has_focus() {
        theme::draw_focus_ring(ui.painter(), rect, 9);
    }
    let icon_col = if !enabled {
        theme::rgba_premul(180, 180, 195, 70)
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(220)
    };
    paint_icon(ui.painter(), rect.center(), icon_col);
    let kb_act = enabled && theme::is_keyboard_activated(ui, &resp);
    let resp = resp.on_hover_text(tip);
    enabled && (resp.clicked() || kb_act)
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

fn paint_stage_icon(painter: &egui::Painter, c: Pos2, col: Color32) {
    // Three connected tour-stop waypoints (1 -> 2 -> 3)
    let p1 = c + Vec2::new(-5.5, 3.8);
    let p2 = c + Vec2::new(0.0, -4.2);
    let p3 = c + Vec2::new(5.5, 3.2);
    let link = Stroke::new(1.3_f32, theme::with_alpha_premul(col, 155));
    painter.line_segment([p1, p2], link);
    painter.line_segment([p2, p3], link);
    painter.circle_filled(p1, 2.3, col);
    painter.circle_filled(p2, 2.7, col);
    painter.circle_filled(p3, 2.3, col);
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
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), theme::GLASS_ACTIVE_FILL);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(9), theme::GLASS_HOVER_FILL);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, theme::GLASS_BORDER),
            StrokeKind::Inside,
        );
    } else if !sound_on {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(9),
            theme::rgba_premul(248, 113, 113, 24),
        );
    }
    if resp.has_focus() {
        theme::draw_focus_ring(ui.painter(), rect, 9);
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
        theme::rgba_premul(248, 113, 113, 200)
    };
    paint_sound_icon(ui.painter(), rect.center(), sound_on, icon_col);
    let kb_act = theme::is_keyboard_activated(ui, &resp);
    resp.on_hover_text(tip).clicked() || kb_act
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
        assert!(base_w >= 540.0);
        assert_eq!(base_h, 58.0);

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

    #[test]
    fn desired_size_clamped_respects_narrow_and_portrait_displays() {
        let mut tb = ToolbarUi::new();
        let mut state = ToolbarState::default();
        let prefs = Preferences::default();

        let (raw_w, raw_h) = tb.desired_size(&prefs, &state);
        // Wide monitor: returns unclamped width and exact height.
        let wide = tb.desired_size_clamped(&state, 1920.0);
        assert_eq!(wide[0], raw_w);
        assert_eq!(wide[1], raw_h);

        // Portrait / narrow display (e.g. 600px available): clamps width and adds scrollbar room.
        state.needs_permission = true;
        let narrow = tb.desired_size_clamped(&state, 600.0);
        assert_eq!(narrow[0], 600.0);
        assert!(narrow[1] > raw_h);

        // Extreme narrow viewport still keeps a usable 320px floor.
        let tiny = tb.desired_size_clamped(&state, 120.0);
        assert_eq!(tiny[0], 320.0);

        // Mode badge adds vertical room for Click-Through / Eraser.
        state.needs_permission = false;
        state.click_through = true;
        let with_badge = tb.desired_size_for_viewport(&prefs, &state, 1920.0);
        assert!(with_badge[1] > raw_h);
        tb.toggle_boards_tray();
        let with_tray_and_ct = tb.desired_size_for_viewport(&prefs, &state, 1920.0);
        assert!(with_tray_and_ct[1] > with_badge[1]);
    }

    #[test]
    fn active_mode_badge_prioritizes_critical_modes() {
        let mut state = ToolbarState::default();
        assert!(active_mode_badge(&state).is_none());

        state.spotlight_mode = true;
        assert_eq!(active_mode_badge(&state).map(|b| b.0), Some("SPOTLIGHT"));

        state.hold_mode = true;
        assert_eq!(
            active_mode_badge(&state).map(|b| b.0),
            Some("HOLD • SPOTLIGHT")
        );

        state.eraser_mode = true;
        assert_eq!(active_mode_badge(&state).map(|b| b.0), Some("ERASER"));

        state.click_through = true;
        assert_eq!(
            active_mode_badge(&state).map(|b| b.0),
            Some("CLICK-THROUGH")
        );
    }

    #[test]
    fn toolbar_pill_and_trays_align_cleanly_without_clipping() {
        let mut store = AssetStore::new();
        let prefs = Preferences::default();

        type Scenario = (&'static str, fn(&mut ToolbarUi, &mut ToolbarState), f32);
        let scenarios: [Scenario; 6] = [
            ("default", |_, _| {}, 1440.0),
            ("ink_tray", |tb, _| tb.toggle_ink_tray(), 1440.0),
            (
                "boards_tray",
                |tb, st| {
                    st.saved_boards = vec!["Intro".into(), "Architecture".into()];
                    tb.toggle_boards_tray();
                },
                1440.0,
            ),
            ("phrases_tray", |tb, _| tb.toggle_phrases_tray(), 1440.0),
            (
                "click_through_and_hint",
                |tb, st| {
                    st.click_through = true;
                    tb.hint_text = Some("Clicks go through — double-tap Shift".into());
                },
                1440.0,
            ),
            (
                "narrow_portrait",
                |_, st| {
                    st.needs_permission = true;
                },
                600.0,
            ),
        ];

        for (name, configure, max_w) in scenarios {
            let ctx = egui::Context::default();
            let mut tb = ToolbarUi::new();
            let mut state = ToolbarState::default();
            configure(&mut tb, &mut state);

            let [w, h] = tb.desired_size_for_viewport(&prefs, &state, max_w);
            let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let mut raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };

            // Run 2 frames so horizontally_centered converges to exact measured width.
            let mut output = None;
            for _ in 0..2 {
                output = Some(ctx.run(raw.clone(), |ctx| {
                    tb.draw(ctx, &prefs, &mut store, &state);
                }));
                raw.events.clear();
            }
            let output = output.expect("egui output");

            // Find the main pill background rect (fill theme::GLASS_BG, corner radius 16).
            let mut pill_rect: Option<egui::Rect> = None;
            let mut selected_hand_rect: Option<egui::Rect> = None;
            for clipped in &output.shapes {
                if let egui::epaint::Shape::Rect(r) = &clipped.shape {
                    if r.fill == theme::GLASS_BG && r.corner_radius == CornerRadius::same(16) {
                        pill_rect = Some(r.rect);
                    }
                    if r.fill == theme::ACCENT_PILL_FILL
                        && r.corner_radius == CornerRadius::same(10)
                    {
                        selected_hand_rect = Some(r.rect);
                    }
                }
            }

            let pill = pill_rect
                .unwrap_or_else(|| panic!("scenario '{name}': main pill rect was not painted"));
            assert!(
                pill.top() >= -0.5 && pill.bottom() <= h + 0.5,
                "scenario '{name}': pill vertically clipped: pill={pill:?}, screen_h={h}"
            );
            assert!(
                pill.left() >= -0.5 && pill.right() <= w + 0.5,
                "scenario '{name}': pill horizontally clipped: pill={pill:?}, screen_w={w}"
            );
            // Pill height should tightly wrap the 38px icons + 14px vertical margin (+optional scroll bar).
            let max_pill_h = if name == "narrow_portrait" { 68.0 } else { 56.0 };
            assert!(
                pill.height() >= 48.0 && pill.height() <= max_pill_h,
                "scenario '{name}': pill height unexpected ({}px, expected 48..={max_pill_h}), pill={pill:?}",
                pill.height()
            );
            // Pill stays anchored near the bottom edge of the toolbar window.
            assert!(
                (h - pill.bottom()).abs() <= 8.0,
                "scenario '{name}': pill not bottom-anchored: pill.bottom()={}, screen_h={h}",
                pill.bottom()
            );

            // Selected pinned hand icon must sit strictly inside the pill with symmetric padding!
            let hand = selected_hand_rect
                .unwrap_or_else(|| panic!("scenario '{name}': selected hand rect not painted"));
            let top_pad = hand.top() - pill.top();
            let bottom_pad = pill.bottom() - hand.bottom();
            assert!(
                top_pad >= 6.0 && bottom_pad >= 6.0,
                "scenario '{name}': hand icon clipped inside pill! hand={hand:?}, pill={pill:?}, top_pad={top_pad}, bottom_pad={bottom_pad}"
            );
            let max_asym = if name == "narrow_portrait" { 12.0 } else { 1.5 };
            assert!(
                (top_pad - bottom_pad).abs() <= max_asym,
                "scenario '{name}': hand icon vertically unbalanced! top_pad={top_pad}, bottom_pad={bottom_pad}"
            );
            // Pill must be horizontally centered inside the toolbar window.
            assert!(
                (pill.center().x - w * 0.5).abs() <= 2.5,
                "scenario '{name}': pill not centered! pill_cx={}, screen_cx={}",
                pill.center().x,
                w * 0.5
            );
        }
    }

    #[test]
    fn active_mode_badge_includes_highlighter_and_pinned_spotlight() {
        let mut state = ToolbarState {
            highlighter_mode: true,
            ..Default::default()
        };
        assert_eq!(active_mode_badge(&state).map(|b| b.0), Some("HIGHLIGHTER"));

        state.spotlight_mode = true;
        state.spotlight_pinned = true;
        assert_eq!(
            active_mode_badge(&state).map(|b| b.0),
            Some("SPOTLIGHT • PINNED")
        );
    }

    #[test]
    fn toolbar_trays_never_clip_across_narrow_ultrawide_hidpi_and_long_names() {
        let mut store = AssetStore::new();

        type EdgeScenario = (
            &'static str,
            fn(&mut Preferences, &mut ToolbarUi, &mut ToolbarState),
            f32,
            f32, // pixels_per_point
        );
        let scenarios: [EdgeScenario; 10] = [
            (
                "stage_empty_narrow_320",
                |_, tb, _| tb.toggle_stage_tray(),
                320.0,
                1.0,
            ),
            (
                "stage_12_stops_narrow_360",
                |_, tb, st| {
                    st.focus_stop_count = 12;
                    st.active_focus_stop = Some(9);
                    st.spotlight_mode = true;
                    st.spotlight_pinned = true;
                    tb.toggle_stage_tray();
                },
                360.0,
                2.0,
            ),
            (
                "ink_tray_narrow_320",
                |_, tb, _| tb.toggle_ink_tray(),
                320.0,
                2.0,
            ),
            (
                "boards_empty_narrow_320",
                |_, tb, _| tb.toggle_boards_tray(),
                320.0,
                1.0,
            ),
            (
                "boards_long_names_and_confirm_narrow_360",
                |_, tb, st| {
                    st.saved_boards = vec![
                        "Q4 Quarterly Architecture Deep-Dive Walkthrough Slides".into(),
                        "Customer Onboarding Demo Sequence Part Two Revision".into(),
                        "Board 3".into(),
                    ];
                    tb.toggle_boards_tray();
                    tb.confirm_delete_board = Some(st.saved_boards[0].clone());
                },
                360.0,
                1.0,
            ),
            (
                "phrases_long_64char_narrow_360",
                |prefs, tb, _| {
                    prefs.quick_phrases = vec![
                        "This is a deliberately very long sixty-four character quick note".into(),
                        "Another long presentation callout phrase for narrow screen test!".into(),
                    ];
                    tb.toggle_phrases_tray();
                },
                360.0,
                2.0,
            ),
            (
                "phrases_empty_narrow_320",
                |prefs, tb, _| {
                    prefs.quick_phrases.clear();
                    tb.toggle_phrases_tray();
                },
                320.0,
                1.0,
            ),
            (
                "empty_pinned_styles_highlighter",
                |prefs, _, st| {
                    prefs.pinned_styles.clear();
                    st.highlighter_mode = true;
                },
                1440.0,
                1.0,
            ),
            (
                "long_hint_narrow_320",
                |_, tb, _| {
                    tb.hint_text = Some(
                        "Click-through lock is active — double-tap Shift again to return to tap & draw mode on this screen."
                            .into(),
                    );
                },
                320.0,
                1.0,
            ),
            (
                "ultrawide_2560_stage_tray",
                |_, tb, st| {
                    st.focus_stop_count = 6;
                    st.active_focus_stop = Some(2);
                    tb.toggle_stage_tray();
                },
                2560.0,
                2.0,
            ),
        ];

        for (name, configure, max_w, ppp) in scenarios {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(ppp);
            let mut prefs = Preferences::default();
            let mut tb = ToolbarUi::new();
            let mut state = ToolbarState::default();
            configure(&mut prefs, &mut tb, &mut state);

            let [w, h] = tb.desired_size_for_viewport(&prefs, &state, max_w);
            let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };

            let mut output = None;
            for _ in 0..2 {
                output = Some(ctx.run(raw.clone(), |ctx| {
                    tb.draw(ctx, &prefs, &mut store, &state);
                }));
            }
            let output = output.expect("egui output");

            // Main pill interactive rect + tray interactive rect (when open) must be recorded
            // and lie cleanly inside the window bounds.
            let expected_rects = if tb.has_open_tray() { 2 } else { 1 };
            assert_eq!(
                tb.interactive_rects.len(),
                expected_rects,
                "scenario '{name}': expected {expected_rects} interactive rects, got {:?}",
                tb.interactive_rects
            );
            for rect in &tb.interactive_rects {
                assert!(
                    rect.left() >= -1.0
                        && rect.right() <= w + 1.0
                        && rect.top() >= -1.0
                        && rect.bottom() <= h + 1.0,
                    "scenario '{name}': interactive rect out of window bounds: rect={rect:?}, screen={w}x{h}"
                );
            }

            // Every painted shape's tray/pill frame must stay inside the viewport.
            for clipped in &output.shapes {
                if let egui::epaint::Shape::Rect(r) = &clipped.shape {
                    if r.fill == theme::GLASS_BG || r.fill == theme::GLASS_TRAY_BG {
                        assert!(
                            r.rect.left() >= -1.0
                                && r.rect.right() <= w + 1.0
                                && r.rect.top() >= -1.0
                                && r.rect.bottom() <= h + 1.0,
                            "scenario '{name}': glass surface clipped: rect={:?}, screen={w}x{h}",
                            r.rect
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn escape_cancels_board_delete_confirmation_before_closing_tray() {
        let ctx = egui::Context::default();
        let mut store = AssetStore::new();
        let prefs = Preferences::default();
        let mut tb = ToolbarUi::new();
        let state = ToolbarState {
            saved_boards: vec!["Intro".into()],
            ..Default::default()
        };
        tb.toggle_boards_tray();
        tb.confirm_delete_board = Some("Intro".into());

        let [w, h] = tb.desired_size_for_viewport(&prefs, &state, 1440.0);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
        let esc_event = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };

        // First Esc cancels delete confirmation while keeping Boards tray open.
        let mut raw = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw.events.push(esc_event.clone());
        let _ = ctx.run(raw, |ctx| {
            tb.draw(ctx, &prefs, &mut store, &state);
        });
        assert!(tb.confirm_delete_board.is_none());
        assert!(tb.boards_tray_open, "first Esc should keep Boards tray open");

        // Second Esc closes the Boards tray.
        let mut raw2 = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        raw2.events.push(esc_event);
        let _ = ctx.run(raw2, |ctx| {
            tb.draw(ctx, &prefs, &mut store, &state);
        });
        assert!(!tb.boards_tray_open, "second Esc should close Boards tray");
    }

    #[test]
    fn overflow_cues_paint_only_when_horizontal_tray_or_pill_overflows() {
        let mut store = AssetStore::new();
        let prefs = Preferences::default();

        // 1) Wide display with just 2 short boards -> no overflow cue fade strips.
        let ctx_wide = egui::Context::default();
        let mut tb_wide = ToolbarUi::new();
        let state_wide = ToolbarState {
            saved_boards: vec!["Intro".into(), "Outro".into()],
            ..Default::default()
        };
        tb_wide.toggle_boards_tray();
        let [w, h] = tb_wide.desired_size_for_viewport(&prefs, &state_wide, 1440.0);
        let raw_wide = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
            ..Default::default()
        };
        let mut out_wide = None;
        for _ in 0..2 {
            out_wide = Some(ctx_wide.run(raw_wide.clone(), |ctx| {
                tb_wide.draw(ctx, &prefs, &mut store, &state_wide);
            }));
        }
        let fade_fill = theme::rgba_premul(22, 22, 27, 195);
        let wide_cues = out_wide
            .unwrap()
            .shapes
            .iter()
            .filter(|cs| matches!(&cs.shape, egui::epaint::Shape::Rect(r) if r.fill == fade_fill))
            .count();
        assert_eq!(wide_cues, 0, "wide boards tray with 2 chips should not paint overflow cues");

        // 2) Narrow display (360px) with many boards -> right-edge overflow cue must paint.
        let ctx_narrow = egui::Context::default();
        let mut tb_narrow = ToolbarUi::new();
        let state_narrow = ToolbarState {
            saved_boards: (1..=10).map(|i| format!("Architecture Slide {i}")).collect(),
            ..Default::default()
        };
        tb_narrow.toggle_boards_tray();
        let [nw, nh] = tb_narrow.desired_size_for_viewport(&prefs, &state_narrow, 360.0);
        let raw_narrow = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(nw, nh))),
            ..Default::default()
        };
        let mut out_narrow = None;
        for _ in 0..3 {
            out_narrow = Some(ctx_narrow.run(raw_narrow.clone(), |ctx| {
                tb_narrow.draw(ctx, &prefs, &mut store, &state_narrow);
            }));
        }
        let narrow_cues = out_narrow
            .unwrap()
            .shapes
            .iter()
            .filter(|cs| matches!(&cs.shape, egui::epaint::Shape::Rect(r) if r.fill == fade_fill))
            .count();
        assert!(
            narrow_cues >= 1,
            "narrow overflowing toolbar & boards tray should paint horizontal overflow cues"
        );
    }

    #[test]
    fn keyboard_activation_triggers_focused_ink_tray_swatch() {
        let ctx = egui::Context::default();
        let mut store = AssetStore::new();
        let prefs = Preferences::default();
        let mut tb = ToolbarUi::new();
        let state = ToolbarState::default();
        tb.toggle_ink_tray();

        let [w, h] = tb.desired_size_for_viewport(&prefs, &state, 1440.0);
        let screen = egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));

        // Render initial frames to register widgets, then Tab until a tray widget has focus
        // and verify Space activates it cleanly without panicking.
        for _ in 0..2 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    tb.draw(ctx, &prefs, &mut store, &state);
                },
            );
        }

        // Send Tab once so the first focusable toolbar control receives keyboard focus,
        // then press Space to trigger it via keyboard activation.
        let mut actions_emitted = Vec::new();
        let tab_in = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(tab_in, |ctx| {
            tb.draw(ctx, &prefs, &mut store, &state);
        });
        assert!(
            ctx.memory(|m| m.focused().is_some()),
            "Tab should focus a toolbar control"
        );

        let space_in = egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(space_in, |ctx| {
            actions_emitted = tb.draw(ctx, &prefs, &mut store, &state);
        });
        assert!(
            !actions_emitted.is_empty(),
            "Space on a focused toolbar button should emit a ToolbarAction"
        );
    }
}
