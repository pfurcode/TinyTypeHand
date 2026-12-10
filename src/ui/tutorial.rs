use crate::pointer_style::AssetStore;
use crate::preferences::{InteractKey, Preferences};
use crate::ui::theme;
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::time::{Duration, Instant};

const DEMO_FADE_SECS: f32 = 4.5;
const MAX_DEMO_STRIPS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialAction {
    RequestPermission,
    StartPointing,
    JumpToPointers,
    JumpToPresentation,
    PlayIntro,
    MarkSeen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PracticeTool {
    Pen,
    Highlighter,
    Arrow,
}

struct PracticeStroke {
    points: Vec<Vec2>, // normalized 0..1 inside the practice canvas
    tool: PracticeTool,
}

struct DemoStrip {
    text: String,
    pinned: bool,
    created_at: Instant,
}

const STEP_TITLES: &[&str] = &[
    "Welcome",
    "Tap & Draw",
    "Typewriter",
    "Presentation",
    "Click-Through",
    "Toolbar",
];

const STEP_SHORT_TITLES: &[&str] = &["Intro", "Draw", "Type", "Present", "Clicks", "Bar"];

const TAP_RIPPLE_SECS: f32 = 0.38;

pub struct TutorialState {
    step: usize,
    cheat_sheet: bool,
    practice_tool: PracticeTool,
    practice_strokes: Vec<PracticeStroke>,
    drawing_active: bool,
    practice_tap: Option<(Vec2, Instant)>,
    demo_text: String,
    demo_strips: Vec<DemoStrip>,
    demo_last_key_at: Option<Instant>,
    demo_click_through: bool,
    demo_under_clicks: usize,
    demo_intercepted_clicks: usize,
    demo_sandbox_feedback: Option<(bool, Instant)>,
}

impl Default for TutorialState {
    fn default() -> Self {
        Self::new()
    }
}

impl TutorialState {
    pub fn new() -> Self {
        Self {
            step: 0,
            cheat_sheet: false,
            practice_tool: PracticeTool::Pen,
            practice_strokes: Vec::new(),
            drawing_active: false,
            practice_tap: None,
            demo_text: "LOOK HERE ↓".to_string(),
            demo_strips: Vec::new(),
            demo_last_key_at: None,
            demo_click_through: false,
            demo_under_clicks: 0,
            demo_intercepted_clicks: 0,
            demo_sandbox_feedback: None,
        }
    }

    pub fn demo_click_through(&self) -> bool {
        self.demo_click_through
    }

    pub fn set_demo_click_through(&mut self, on: bool) {
        self.demo_click_through = on;
    }

    pub fn demo_under_clicks(&self) -> usize {
        self.demo_under_clicks
    }

    pub fn demo_intercepted_clicks(&self) -> usize {
        self.demo_intercepted_clicks
    }

    fn record_demo_click_target(&mut self, now: Instant) {
        if self.demo_click_through {
            self.demo_under_clicks += 1;
            self.demo_sandbox_feedback = Some((true, now));
        } else {
            self.demo_intercepted_clicks += 1;
            self.demo_sandbox_feedback = Some((false, now));
        }
    }

    pub fn demo_set_text(&mut self, text: impl Into<String>) {
        self.demo_text = text.into();
        self.demo_last_key_at = Some(Instant::now());
    }

    /// Commits the current Step 3 sandbox text as either a pinned or fading demo strip.
    /// Returns `true` if a non-empty strip was added.
    pub fn demo_commit_current(&mut self, pinned: bool) -> bool {
        self.demo_commit_at(pinned, Instant::now())
    }

    fn demo_commit_at(&mut self, pinned: bool, now: Instant) -> bool {
        let trimmed = self.demo_text.trim();
        if trimmed.is_empty() {
            return false;
        }
        if self.demo_strips.len() >= MAX_DEMO_STRIPS {
            self.demo_strips.remove(0);
        }
        self.demo_strips.push(DemoStrip {
            text: trimmed.to_string(),
            pinned,
            created_at: now,
        });
        self.demo_text.clear();
        self.demo_last_key_at = Some(now);
        true
    }

    /// Removes unpinned demo strips whose fade lifetime has elapsed.
    pub fn demo_prune_expired(&mut self, now: Instant) {
        self.demo_strips.retain(|s| {
            s.pinned || now.saturating_duration_since(s.created_at).as_secs_f32() < DEMO_FADE_SECS
        });
    }

    pub fn demo_clear(&mut self) {
        self.demo_strips.clear();
        self.demo_text.clear();
        self.demo_last_key_at = None;
    }

    pub fn demo_strip_count(&self) -> usize {
        self.demo_strips.len()
    }

    pub fn demo_pinned_count(&self) -> usize {
        self.demo_strips.iter().filter(|s| s.pinned).count()
    }

    pub fn step(&self) -> usize {
        self.step
    }

    pub const fn step_count() -> usize {
        STEP_TITLES.len()
    }

    pub fn is_cheat_sheet(&self) -> bool {
        self.cheat_sheet
    }

    pub fn set_cheat_sheet(&mut self, on: bool) {
        self.cheat_sheet = on;
    }

    /// Advances to the next walkthrough step, returning `true` if the step changed.
    pub fn next_step(&mut self) -> bool {
        if self.step + 1 < STEP_TITLES.len() {
            self.step += 1;
            self.drawing_active = false;
            self.practice_tap = None;
            true
        } else {
            false
        }
    }

    /// Moves to the previous walkthrough step, returning `true` if the step changed.
    pub fn prev_step(&mut self) -> bool {
        if self.step > 0 {
            self.step -= 1;
            self.drawing_active = false;
            self.practice_tap = None;
            true
        } else {
            false
        }
    }

    /// Jumps to `step`, clamping safely to the valid range `0..STEP_TITLES.len()`.
    pub fn go_to_step(&mut self, step: usize) {
        let clamped = step.min(STEP_TITLES.len().saturating_sub(1));
        if clamped != self.step {
            self.drawing_active = false;
            self.practice_tap = None;
        }
        self.step = clamped;
    }

    pub fn reset_to_start(&mut self) {
        self.step = 0;
        self.cheat_sheet = false;
        self.drawing_active = false;
        self.practice_tap = None;
        self.demo_click_through = false;
        self.demo_under_clicks = 0;
        self.demo_intercepted_clicks = 0;
        self.demo_sandbox_feedback = None;
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &mut AssetStore,
        thumbs: &mut ThumbCache,
        has_permission: bool,
    ) -> Vec<TutorialAction> {
        let mut actions = Vec::new();

        // Header with Walkthrough / Cheat Sheet segmented switcher (responsive so it never overlaps).
        let header_avail = ui.available_width();
        let mode_items = [(0usize, "Walkthrough"), (1usize, "Cheat Sheet")];
        let seg_w = theme::segmented_control_width(ui, &["Walkthrough", "Cheat Sheet"]);
        let mut mode = if self.cheat_sheet { 1usize } else { 0usize };
        if header_avail < seg_w + 260.0 {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Interactive Guide")
                        .size(22.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Learn how to point, annotate, type, and present in 60 seconds.")
                        .size(13.0)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(10.0);
                if theme::segmented_control(ui, &mut mode, &mode_items) {
                    self.cheat_sheet = mode == 1;
                }
            });
        } else {
            let left_max = (header_avail - seg_w - 16.0).max(200.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(left_max);
                    ui.label(
                        RichText::new("Interactive Guide")
                            .size(22.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Learn how to point, annotate, type, and present in 60 seconds.")
                            .size(13.0)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if theme::segmented_control(ui, &mut mode, &mode_items) {
                        self.cheat_sheet = mode == 1;
                    }
                });
            });
        }

        ui.add_space(16.0);

        if self.cheat_sheet {
            if !ctx.wants_keyboard_input()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.cheat_sheet = false;
            } else {
                self.draw_cheat_sheet(ui, prefs, &mut actions);
                return actions;
            }
        }

        // Clickable progress stepper.
        self.draw_stepper(ui);
        ui.add_space(16.0);

        match self.step {
            0 => self.draw_step_welcome(ctx, ui, prefs, store, thumbs, has_permission, &mut actions),
            1 => self.draw_step_draw(ctx, ui, prefs, store),
            2 => self.draw_step_typewriter(ctx, ui, prefs, store),
            3 => self.draw_step_presentation(ui, &mut actions),
            4 => self.draw_step_click_through(ctx, ui, prefs),
            _ => self.draw_step_toolbar(ctx, ui, prefs, store, thumbs),
        }

        // Allow Left/Right/Home/End keyboard stepping after segmented controls / inputs
        // have had priority to consume navigation keys, so navigating a focused widget
        // never accidentally jumps steps.
        if !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
                self.next_step();
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
            {
                self.prev_step();
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Home)) {
                self.go_to_step(0);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::End)) {
                self.go_to_step(STEP_TITLES.len().saturating_sub(1));
            }
        }

        ui.add_space(18.0);

        // Responsive footer navigation bar (never overlaps at narrow window widths).
        let footer_w = ui.available_width();
        let last_step = self.step + 1 >= STEP_TITLES.len();
        if last_step && footer_w < 380.0 {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if self.step > 0 && theme::secondary_button(ui, "← Back").clicked() {
                        self.prev_step();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Step {} of {}",
                                self.step + 1,
                                STEP_TITLES.len()
                            ))
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                    if theme::accent_button(ui, "Start Pointing Now").clicked() {
                        actions.push(TutorialAction::MarkSeen);
                        actions.push(TutorialAction::StartPointing);
                    }
                    if theme::secondary_button(ui, "Browse Pointers").clicked() {
                        actions.push(TutorialAction::MarkSeen);
                        actions.push(TutorialAction::JumpToPointers);
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                if self.step > 0 {
                    if theme::secondary_button(ui, "← Back").clicked() {
                        self.prev_step();
                    }
                } else if !prefs.tutorial_seen
                    && theme::secondary_button(ui, "Skip for now").clicked()
                {
                    actions.push(TutorialAction::MarkSeen);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !last_step {
                        if theme::accent_button(ui, "Next →").clicked() {
                            self.next_step();
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Step {} of {}",
                                self.step + 1,
                                STEP_TITLES.len()
                            ))
                            .size(12.0)
                            .color(theme::TEXT_MUTED),
                        );
                    } else {
                        if theme::accent_button(ui, "Start Pointing Now").clicked() {
                            actions.push(TutorialAction::MarkSeen);
                            actions.push(TutorialAction::StartPointing);
                        }
                        ui.add_space(6.0);
                        if theme::secondary_button(ui, "Browse Pointers").clicked() {
                            actions.push(TutorialAction::MarkSeen);
                            actions.push(TutorialAction::JumpToPointers);
                        }
                    }
                });
            });
        }

        actions
    }

    fn draw_stepper(&mut self, ui: &mut Ui) {
        let count = STEP_TITLES.len();
        let spacing = 6.0;
        let avail_w = ui.available_width();
        let pill_w = ((avail_w - spacing * (count as f32 - 1.0)) / count as f32)
            .floor()
            .max(28.0);
        let compact = pill_w < 106.0;
        let tight = pill_w < 74.0;
        let badge_only = pill_w < 54.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for (idx, title) in STEP_TITLES.iter().enumerate() {
                let active = idx == self.step;
                let completed = idx < self.step;
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(pill_w, 32.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let painter = ui.painter_at(rect);

                let bg = if active {
                    theme::ACCENT_SOFT
                } else if resp.is_pointer_button_down_on() {
                    theme::BG_SURFACE_HOVER
                } else if resp.hovered() {
                    theme::BG_SURFACE
                } else {
                    theme::BG_CARD
                };
                let stroke = if active {
                    Stroke::new(1.25_f32, theme::ACCENT_BRIGHT)
                } else if completed {
                    Stroke::new(1.0_f32, theme::rgba_premul(139, 92, 246, 75))
                } else {
                    Stroke::new(1.0_f32, theme::BORDER_CARD)
                };

                painter.rect_filled(rect, CornerRadius::same(8), bg);
                painter.rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);
                if resp.has_focus() {
                    theme::draw_focus_ring(ui.painter(), rect, 8);
                }

                let badge_col = if active {
                    theme::ACCENT_FILL
                } else if completed {
                    theme::SUCCESS
                } else {
                    theme::BG_SURFACE_HOVER
                };
                let badge_r = if badge_only {
                    8.0
                } else if tight {
                    6.5
                } else if compact {
                    7.0
                } else {
                    8.0
                };
                let badge_x = if badge_only {
                    rect.center().x
                } else {
                    rect.left()
                        + if tight {
                            10.5
                        } else if compact {
                            12.5
                        } else {
                            15.0
                        }
                };
                let badge_center = Pos2::new(badge_x, rect.center().y);
                painter.circle_filled(badge_center, badge_r, badge_col);
                if completed {
                    // Paint a crisp vector checkmark instead of U+2713 (`✓`), which is absent
                    // from Windows Segoe UI and egui's default fonts.
                    let s = badge_r * 0.48;
                    let p0 = Pos2::new(badge_center.x - s, badge_center.y + s * 0.05);
                    let p1 = Pos2::new(badge_center.x - s * 0.2, badge_center.y + s * 0.85);
                    let p2 = Pos2::new(badge_center.x + s * 1.05, badge_center.y - s * 0.75);
                    let check_stroke = Stroke::new(1.6_f32, theme::DARK_ON_BRIGHT);
                    painter.line_segment([p0, p1], check_stroke);
                    painter.line_segment([p1, p2], check_stroke);
                } else {
                    painter.text(
                        badge_center,
                        egui::Align2::CENTER_CENTER,
                        format!("{}", idx + 1),
                        FontId::proportional(if tight && !badge_only {
                            9.0
                        } else if compact {
                            9.5
                        } else {
                            10.0
                        }),
                        if active {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    );
                }

                if !badge_only {
                    let label = if compact {
                        STEP_SHORT_TITLES[idx]
                    } else {
                        *title
                    };
                    let text_x = badge_x + badge_r + if tight { 3.5 } else { 5.0 };
                    let label_font = FontId::proportional(if tight {
                        10.0
                    } else if compact {
                        10.5
                    } else {
                        11.5
                    });
                    let max_label_w = (rect.right() - 5.0 - text_x).max(12.0);
                    let fitted =
                        theme::truncate_text_to_width(&painter, label, &label_font, max_label_w);
                    painter.text(
                        Pos2::new(text_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &fitted,
                        label_font,
                        if active {
                            Color32::WHITE
                        } else if completed {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    );
                }

                let kb_act = theme::is_keyboard_activated(ui, &resp);
                if resp
                    .on_hover_text(format!("Step {}: {title}", idx + 1))
                    .clicked()
                    || kb_act
                {
                    self.go_to_step(idx);
                }
            }
        });
    }

    // ── Step 1: Welcome & Activation ─────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_step_welcome(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &mut AssetStore,
        thumbs: &mut ThumbCache,
        has_permission: bool,
        actions: &mut Vec<TutorialAction>,
    ) {
        theme::card(ui, |ui| {
            let avail = ui.available_width();
            let draw_hero_badge = |ui: &mut Ui, store: &mut AssetStore, thumbs: &mut ThumbCache| {
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(16),
                    theme::ACCENT_SOFT,
                );
                ui.painter().rect_stroke(
                    icon_rect,
                    CornerRadius::same(16),
                    Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                    StrokeKind::Inside,
                );
                paint_thumb(
                    ctx,
                    ui.painter(),
                    store,
                    thumbs,
                    &prefs.selected_style,
                    icon_rect.shrink(6.0),
                );
            };
            if avail < 340.0 {
                ui.vertical(|ui| {
                    draw_hero_badge(ui, store, thumbs);
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Welcome to Tappy")
                            .size(18.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "A tiny hand on a stick that floats over any window so you can point, tap, sketch, spotlight, and type live during demos, recordings, and calls.",
                        )
                        .size(13.0)
                        .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(10.0);
                    if theme::accent_button(ui, "Watch 11s Live Showcase").clicked() {
                        actions.push(TutorialAction::PlayIntro);
                    }
                });
            } else {
                let text_max = (avail - 76.0 - 16.0).max(160.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    draw_hero_badge(ui, store, thumbs);

                    ui.vertical(|ui| {
                        ui.set_max_width(text_max);
                        ui.label(
                            RichText::new("Welcome to Tappy")
                                .size(18.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "A tiny hand on a stick that floats over any window so you can point, tap, sketch, spotlight, and type live during demos, recordings, and calls.",
                            )
                            .size(13.0)
                            .color(theme::TEXT_SECONDARY),
                        );
                        ui.add_space(10.0);
                        if theme::accent_button(ui, "Watch 11s Live Showcase").clicked() {
                            actions.push(TutorialAction::PlayIntro);
                        }
                    });
                });
            }
        });

        ui.add_space(14.0);

        if !has_permission {
            if theme::warning_banner(
                ui,
                "First: Grant Accessibility Permission",
                "Required so Tappy can intercept clicks, draw strokes, and hide the OS cursor.",
                "Grant Permission…",
            ) {
                actions.push(TutorialAction::RequestPermission);
            }
            ui.add_space(14.0);
        }

        theme::card_label(ui, "How to Turn It On & Off");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Toggle overlay from anywhere",
                Some("Press your global shortcut or left-click the menu bar / tray icon"),
                |ui| theme::keycap_combo(ui, &prefs.toggle_shortcut.display()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Dismiss & clear everything",
                Some("Press Escape to cancel typing, clear ink, or exit the overlay"),
                |ui| theme::keycap_combo(ui, "Esc"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Right-click the tray icon",
                Some("Quickly toggle Hold mode, Spotlight, Sound, Save Board, or Settings"),
                |ui| {
                    theme::pill(
                        ui,
                        "Tray Menu",
                        theme::BG_SURFACE,
                        theme::BORDER_CARD,
                        theme::TEXT_SECONDARY,
                        11.5,
                    );
                },
            );
        });
    }

    // ── Step 2: Point, Tap & Draw (Interactive Mini Canvas) ──────────────────

    fn draw_step_draw(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &AssetStore,
    ) {
        let now = Instant::now();
        let style_rgba = store
            .resolve_style(&prefs.selected_style)
            .map(|s| s.ink)
            .unwrap_or([0.53, 0.33, 0.95, 1.0]);
        let resolved = prefs.ink_choice.resolved(style_rgba);
        let ink_col = Color32::from_rgb(
            (resolved[0] * 255.0) as u8,
            (resolved[1] * 255.0) as u8,
            (resolved[2] * 255.0) as u8,
        );

        theme::card_label(ui, "Try Tapping & Sketching Right Here");
        Frame::NONE
            .fill(theme::BG_CARD)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                let avail = ui.available_width();
                ui.set_width(avail);
                let tool_items = [
                    (PracticeTool::Pen, "Pen"),
                    (PracticeTool::Highlighter, "Highlighter"),
                    (PracticeTool::Arrow, "Arrow"),
                ];
                let seg_w = theme::segmented_control_width(ui, &["Pen", "Highlighter", "Arrow"]);
                let has_strokes = !self.practice_strokes.is_empty();

                if avail < seg_w + 132.0 {
                    ui.vertical(|ui| {
                        theme::segmented_control(ui, &mut self.practice_tool, &tool_items);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled_ui(has_strokes, |ui| theme::secondary_button(ui, "Undo"))
                                .inner
                                .clicked()
                            {
                                self.practice_strokes.pop();
                            }
                            if ui
                                .add_enabled_ui(has_strokes, |ui| {
                                    theme::secondary_button(ui, "Clear")
                                })
                                .inner
                                .clicked()
                            {
                                self.practice_strokes.clear();
                            }
                        });
                    });
                } else {
                    ui.horizontal(|ui| {
                        theme::segmented_control(ui, &mut self.practice_tool, &tool_items);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled_ui(has_strokes, |ui| {
                                    theme::secondary_button(ui, "Clear")
                                })
                                .inner
                                .clicked()
                            {
                                self.practice_strokes.clear();
                            }
                            if ui
                                .add_enabled_ui(has_strokes, |ui| theme::secondary_button(ui, "Undo"))
                                .inner
                                .clicked()
                            {
                                self.practice_strokes.pop();
                            }
                        });
                    });
                }

                ui.add_space(8.0);

                let avail_w = ui.available_width();
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(avail_w, 138.0), Sense::click_and_drag());
                let resp = resp.on_hover_cursor(egui::CursorIcon::Crosshair);
                let painter = ui.painter_at(rect);

                painter.rect_filled(rect, CornerRadius::same(10), theme::BG_INPUT);
                let canvas_stroke = if self.drawing_active {
                    Stroke::new(1.25_f32, theme::ACCENT_BRIGHT)
                } else if resp.hovered() {
                    Stroke::new(1.0_f32, theme::BORDER_STRONG)
                } else {
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
                };
                painter.rect_stroke(rect, CornerRadius::same(10), canvas_stroke, StrokeKind::Inside);

                // Subtle dot grid.
                let mut gx = rect.left() + 16.0;
                while gx < rect.right() - 8.0 {
                    let mut gy = rect.top() + 16.0;
                    while gy < rect.bottom() - 8.0 {
                        painter.circle_filled(
                            Pos2::new(gx, gy),
                            1.0,
                            theme::rgba_premul(255, 255, 255, 16),
                        );
                        gy += 18.0;
                    }
                    gx += 18.0;
                }

                // Right-click a stroke inside the practice canvas to erase it.
                if resp.secondary_clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0),
                        );
                        if let Some(idx) =
                            find_practice_stroke_near(&self.practice_strokes, norm, 0.05)
                        {
                            self.practice_strokes.remove(idx);
                        }
                    }
                }

                // Left-click tap triggers an animated tap ripple demonstrating Tap mode.
                if resp.clicked_by(egui::PointerButton::Primary) {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0),
                        );
                        self.practice_tap = Some((norm, now));
                    }
                }

                // Handle live left-button mouse drawing inside the practice canvas.
                if resp.drag_started_by(egui::PointerButton::Primary) {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0),
                        );
                        let tool = if ui.input(|i| i.modifiers.command || i.modifiers.ctrl) {
                            PracticeTool::Arrow
                        } else {
                            self.practice_tool
                        };
                        self.practice_strokes.push(PracticeStroke {
                            points: vec![norm],
                            tool,
                        });
                        self.drawing_active = true;
                    }
                } else if resp.dragged_by(egui::PointerButton::Primary) && self.drawing_active {
                    if let (Some(pos), Some(last)) =
                        (resp.interact_pointer_pos(), self.practice_strokes.last_mut())
                    {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height().max(1.0)).clamp(0.0, 1.0),
                        );
                        if last
                            .points
                            .last()
                            .is_none_or(|p| (*p - norm).length() > 0.008)
                        {
                            last.points.push(norm);
                        }
                    }
                } else if resp.drag_stopped() {
                    self.drawing_active = false;
                }

                if self.practice_strokes.is_empty() && self.practice_tap.is_none() {
                    let placeholder_font = FontId::proportional(12.5);
                    let placeholder = theme::truncate_text_to_width(
                        &painter,
                        "Click to tap  •  Drag to sketch  •  Right-click a stroke to erase",
                        &placeholder_font,
                        (rect.width() - 24.0).max(80.0),
                    );
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        placeholder,
                        placeholder_font,
                        theme::TEXT_MUTED,
                    );
                }

                for stroke in &self.practice_strokes {
                    let pts: Vec<Pos2> = stroke
                        .points
                        .iter()
                        .map(|n| {
                            Pos2::new(
                                rect.left() + n.x * rect.width(),
                                rect.top() + n.y * rect.height(),
                            )
                        })
                        .collect();
                    if pts.len() < 2 {
                        if let Some(&p) = pts.first() {
                            match stroke.tool {
                                PracticeTool::Highlighter => {
                                    painter.circle_filled(
                                        p,
                                        7.0,
                                        theme::with_alpha_premul(ink_col, 85),
                                    );
                                }
                                _ => {
                                    painter.circle_filled(p, 3.0, ink_col);
                                }
                            }
                        }
                        continue;
                    }
                    match stroke.tool {
                        PracticeTool::Pen => {
                            painter.add(Shape::line(pts, Stroke::new(3.5_f32, ink_col)));
                        }
                        PracticeTool::Highlighter => {
                            painter.add(Shape::line(
                                pts,
                                Stroke::new(14.0_f32, theme::with_alpha_premul(ink_col, 85)),
                            ));
                        }
                        PracticeTool::Arrow => {
                            painter.add(Shape::line(pts.clone(), Stroke::new(3.5_f32, ink_col)));
                            if let (Some(&prev), Some(&tip)) = (pts.get(pts.len() - 2), pts.last())
                            {
                                let dir = (tip - prev).normalized();
                                if dir.length_sq() > 0.01 {
                                    let perp = Vec2::new(-dir.y, dir.x);
                                    let head = vec![
                                        tip + dir * 2.0,
                                        tip - dir * 11.0 + perp * 6.5,
                                        tip - dir * 11.0 - perp * 6.5,
                                    ];
                                    painter.add(Shape::convex_polygon(head, ink_col, Stroke::NONE));
                                }
                            }
                        }
                    }
                }

                // Render animated tap ripple when the user clicks inside the canvas.
                if let Some((tap_norm, tap_at)) = self.practice_tap {
                    let age = now.saturating_duration_since(tap_at).as_secs_f32();
                    if age >= TAP_RIPPLE_SECS {
                        self.practice_tap = None;
                    } else {
                        let t = (age / TAP_RIPPLE_SECS).clamp(0.0, 1.0);
                        let ease = 1.0 - (1.0 - t).powi(3);
                        let p = Pos2::new(
                            rect.left() + tap_norm.x * rect.width(),
                            rect.top() + tap_norm.y * rect.height(),
                        );
                        let ring_alpha = ((1.0 - t) * 210.0) as u8;
                        let fill_alpha = ((1.0 - t) * 55.0) as u8;
                        let ring_col = theme::with_alpha_premul(ink_col, ring_alpha);
                        let fill_col = theme::with_alpha_premul(ink_col, fill_alpha);
                        painter.circle_filled(p, 5.0 + ease * 18.0, fill_col);
                        painter.circle_stroke(
                            p,
                            6.0 + ease * 22.0,
                            Stroke::new(2.0 * (1.0 - t * 0.5), ring_col),
                        );
                        ctx.request_repaint_after(Duration::from_millis(24));
                    }
                }

                // Compact live canvas status indicator in bottom-right corner once active.
                if !self.practice_strokes.is_empty() {
                    let count = self.practice_strokes.len();
                    let status = if count == 1 {
                        "1 stroke • Right-click to erase".to_string()
                    } else {
                        format!("{count} strokes • Right-click to erase")
                    };
                    let status_font = FontId::proportional(10.5);
                    let fitted = theme::truncate_text_to_width(
                        &painter,
                        &status,
                        &status_font,
                        (rect.width() - 20.0).max(60.0),
                    );
                    painter.text(
                        Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
                        egui::Align2::RIGHT_BOTTOM,
                        fitted,
                        status_font,
                        theme::TEXT_MUTED,
                    );
                }
            });

        ui.add_space(14.0);
        theme::card_label(ui, "Drawing Controls");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Tap & highlight a spot",
                Some("Left-click taps the hand with optional sound — apps underneath stay safe"),
                |ui| theme::keycap_combo(ui, "Left Click"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Draw freehand or snap an arrow",
                Some("Drag to sketch; hold the arrow modifier while dragging to add an arrowhead"),
                |ui| theme::keycap_combo(ui, theme::arrow_drag_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Erase a single stroke or label",
                Some("Right-click directly on any ink stroke or typed strip to remove it"),
                |ui| theme::keycap_combo(ui, "Right Click"),
            );
        });
    }

    // ── Step 3: Live Mechanical Typewriter ───────────────────────────────────

    fn draw_step_typewriter(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &AssetStore,
    ) {
        let now = Instant::now();
        self.demo_prune_expired(now);

        let style_rgba = store
            .resolve_style(&prefs.selected_style)
            .map(|s| s.ink)
            .unwrap_or([0.53, 0.33, 0.95, 1.0]);
        let resolved = prefs.ink_choice.resolved(style_rgba);
        let accent = Color32::from_rgb(
            (resolved[0] * 255.0) as u8,
            (resolved[1] * 255.0) as u8,
            (resolved[2] * 255.0) as u8,
        );

        let strike_t = self
            .demo_last_key_at
            .map(|t| {
                let age = now.saturating_duration_since(t).as_secs_f32();
                (1.0 - age / 0.22).clamp(0.0, 1.0)
            })
            .unwrap_or(0.0);
        let has_fading = self.demo_strips.iter().any(|s| !s.pinned);
        if strike_t > 0.0 || has_fading {
            ctx.request_repaint_after(Duration::from_millis(24));
        }

        theme::card_label(ui, "Interactive Typewriter Sandbox");
        theme::card(ui, |ui| {
            // Interactive preview stage showing committed (pinned vs fading) strips + live typing strip.
            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(14, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let preview_max_w = (ui.available_width() - 28.0).max(120.0);
                    ui.vertical_centered(|ui| {
                        // Committed demo strips (pinned vs auto-fading).
                        for strip in &self.demo_strips {
                            let age = now.saturating_duration_since(strip.created_at).as_secs_f32();
                            let remain = if strip.pinned {
                                1.0
                            } else {
                                (1.0 - age / DEMO_FADE_SECS).clamp(0.0, 1.0)
                            };
                            let alpha = if strip.pinned {
                                1.0
                            } else if remain < 0.25 {
                                (remain / 0.25).clamp(0.15, 1.0)
                            } else {
                                1.0
                            };
                            let border_col = if strip.pinned {
                                accent
                            } else {
                                theme::with_alpha_premul(accent, (alpha * 165.0) as u8)
                            };
                            let text_col = theme::rgba_premul(
                                245,
                                245,
                                250,
                                (alpha * 255.0) as u8,
                            );

                            Frame::NONE
                                .fill(theme::rgba_premul(
                                    20,
                                    20,
                                    26,
                                    (alpha * 240.0) as u8,
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(
                                    if strip.pinned { 1.5_f32 } else { 1.0_f32 },
                                    border_col,
                                ))
                                .inner_margin(Margin::symmetric(12, 6))
                                .show(ui, |ui| {
                                    ui.set_max_width(preview_max_w);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let badge_reserve = if strip.pinned { 64.0 } else { 52.0 };
                                        let text_budget = (preview_max_w - badge_reserve).max(60.0);
                                        let (fitted_text, fitted_size) = fit_monospace_text(
                                            ui.painter(),
                                            &strip.text,
                                            14.5,
                                            11.0,
                                            text_budget,
                                        );
                                        ui.label(
                                            RichText::new(fitted_text)
                                                .monospace()
                                                .size(fitted_size)
                                                .strong()
                                                .color(text_col),
                                        );
                                        if strip.pinned {
                                            theme::pill(
                                                ui,
                                                "PINNED",
                                                theme::ACCENT_SOFT,
                                                theme::ACCENT_BORDER,
                                                theme::ACCENT_BRIGHT,
                                                9.5,
                                            );
                                        } else {
                                            // Animated fade progress bar.
                                            let (bar_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(40.0, 6.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                bar_rect,
                                                CornerRadius::same(3),
                                                Color32::from_rgb(44, 44, 56),
                                            );
                                            let fill_rect = Rect::from_min_size(
                                                bar_rect.min,
                                                Vec2::new(bar_rect.width() * remain, bar_rect.height()),
                                            );
                                            ui.painter().rect_filled(
                                                fill_rect,
                                                CornerRadius::same(3),
                                                border_col,
                                            );
                                        }
                                    });
                                });
                            ui.add_space(6.0);
                        }

                        // Active typing strip with character-strike pop on newest glyph.
                        let border_glow = Stroke::new(
                            1.5 + strike_t * 1.2,
                            theme::lerp_color(accent, Color32::WHITE, strike_t * 0.45),
                        );
                        Frame::NONE
                            .fill(Color32::from_rgb(20, 20, 26))
                            .corner_radius(CornerRadius::same(8))
                            .stroke(border_glow)
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.set_max_width(preview_max_w);
                                let text_budget = (preview_max_w - 18.0).max(60.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    if self.demo_text.is_empty() {
                                        let (placeholder, ph_size) = fit_monospace_text(
                                            ui.painter(),
                                            "TYPE A LABEL BELOW…",
                                            16.0,
                                            11.5,
                                            text_budget,
                                        );
                                        ui.label(
                                            RichText::new(placeholder)
                                                .monospace()
                                                .size(ph_size)
                                                .color(theme::TEXT_MUTED),
                                        );
                                    } else {
                                        let (fitted_live, live_size) = fit_monospace_text(
                                            ui.painter(),
                                            &self.demo_text,
                                            18.0,
                                            11.5,
                                            text_budget,
                                        );
                                        let mut chars = fitted_live.chars();
                                        let last_ch = chars.next_back();
                                        let head = chars.as_str();
                                        if !head.is_empty() {
                                            ui.label(
                                                RichText::new(head)
                                                    .monospace()
                                                    .size(live_size)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            );
                                        }
                                        if let Some(ch) = last_ch {
                                            let pop_size = live_size + strike_t * 4.0;
                                            let pop_col = theme::lerp_color(
                                                Color32::WHITE,
                                                accent,
                                                strike_t * 0.65,
                                            );
                                            ui.label(
                                                RichText::new(ch.to_string())
                                                    .monospace()
                                                    .size(pop_size)
                                                    .strong()
                                                    .color(pop_col),
                                            );
                                        }
                                        // Crisp caret bar.
                                        ui.add_space(3.0);
                                        let (caret_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(2.5, live_size),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(
                                            caret_rect,
                                            CornerRadius::same(1),
                                            accent,
                                        );
                                    }
                                });
                            });
                    });
                });

            ui.add_space(10.0);
            let pin_shortcut = theme::pin_label_shortcut();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let input_w = (ui.available_width() - 260.0).clamp(150.0, 230.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.demo_text)
                        .hint_text(format!("Type & press Enter or {pin_shortcut}…"))
                        .desired_width(input_w)
                        .char_limit(40)
                        .margin(Margin::symmetric(10, 6)),
                );
                if edit.changed() {
                    self.demo_last_key_at = Some(now);
                }
                if edit.has_focus()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                {
                    self.demo_text.clear();
                    edit.surrender_focus();
                }
                let enter_pressed = (edit.lost_focus() || edit.has_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if enter_pressed {
                    let shift_or_cmd = ui.input(|i| i.modifiers.shift || i.modifiers.command);
                    if self.demo_commit_at(shift_or_cmd, now) {
                        edit.request_focus();
                    }
                }

                if theme::secondary_button(ui, "Key point!").clicked() {
                    self.demo_set_text("Key point!");
                }
                if theme::secondary_button(ui, "Fade (Enter)")
                    .on_hover_text("Commit as a normal auto-fading strip")
                    .clicked()
                {
                    if self.demo_text.trim().is_empty() {
                        self.demo_set_text("Fades after a moment");
                    }
                    self.demo_commit_at(false, now);
                }
                if theme::accent_button(ui, &format!("Pin ({pin_shortcut})"))
                    .on_hover_text("Pin strip permanently on screen")
                    .clicked()
                {
                    if self.demo_text.trim().is_empty() {
                        self.demo_set_text("Pinned takeaway!");
                    }
                    self.demo_commit_at(true, now);
                }
                if !self.demo_strips.is_empty() && theme::secondary_button(ui, "Clear").clicked() {
                    self.demo_strips.clear();
                }
            });
        });

        ui.add_space(14.0);
        theme::card_label(ui, "How Live Typing Works");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Arm the typewriter at your cursor",
                Some("Right-click empty space while the hand is active to drop a live typing strip"),
                |ui| theme::keycap_combo(ui, "Right Click"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Type, commit, or pin permanently",
                Some("Type your text; press Enter (or left-click) to commit, or hold Shift+Enter to pin it on screen"),
                |ui| theme::keycap_combo(ui, theme::pin_label_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Cancel typing or stamp Quick Phrases",
                Some("Press Esc to cancel the active strip, or stamp preset phrases from the floating toolbar"),
                |ui| theme::keycap_combo(ui, "Esc"),
            );
        });
    }

    // ── Step 4: Presentation Superpowers ─────────────────────────────────────

    fn draw_step_presentation(&mut self, ui: &mut Ui, actions: &mut Vec<TutorialAction>) {
        theme::card_label(ui, "Built for Live Demos & Talks");

        let spacing = 10.0;
        let avail_w = ui.available_width();
        let undo_redo_badge = format!("{} / {}", theme::undo_shortcut(), theme::redo_shortcut());
        let cards: [(&str, &str, &str); 4] = [
            (
                "Hold / Pin Mode",
                "Keep all drawings and typed labels pinned on screen until you explicitly clear them — even across hide/show toggles.",
                "Toolbar / Tray",
            ),
            (
                "Cursor Spotlight & Stage",
                "Dim the rest of the screen in a Circle, Reading Slit, or Box — or drop Focus Stops and press Tab to glide between them.",
                "Toolbar / Tab",
            ),
            (
                "Saved Boards",
                "Snapshot your current strokes and notes into named boards, then switch between slides or diagrams on demand.",
                theme::save_board_shortcut(),
            ),
            (
                "Undo, Redo & Eraser",
                "Step backward/forward cleanly, or switch to the Eraser tool to sweep away individual strokes and labels.",
                &undo_redo_badge,
            ),
        ];

        if avail_w < 460.0 {
            for (i, (title, body, badge)) in cards.iter().enumerate() {
                if i > 0 {
                    ui.add_space(spacing);
                }
                feature_card(ui, avail_w, title, body, badge);
            }
        } else {
            let card_w = ((avail_w - spacing) * 0.5).floor();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                feature_card(ui, card_w, cards[0].0, cards[0].1, cards[0].2);
                feature_card(ui, card_w, cards[1].0, cards[1].1, cards[1].2);
            });
            ui.add_space(spacing);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                feature_card(ui, card_w, cards[2].0, cards[2].1, cards[2].2);
                feature_card(ui, card_w, cards[3].0, cards[3].1, cards[3].2);
            });
        }

        ui.add_space(14.0);
        theme::card(ui, |ui| {
            theme::setting_row_reserved(
                ui,
                "Customize Spotlight, Hold & Quick Phrases",
                Some("Tune spotlight radius, dim opacity, and reusable phrase buttons anytime"),
                220.0,
                |ui| {
                    if theme::secondary_button(ui, "Open Presentation Settings →").clicked() {
                        actions.push(TutorialAction::JumpToPresentation);
                    }
                },
            );
        });
    }

    // ── Step 5: Click-Through Mode ───────────────────────────────────────────

    fn draw_step_click_through(&mut self, ctx: &egui::Context, ui: &mut Ui, prefs: &Preferences) {
        let now = Instant::now();
        let flash_t = self
            .demo_sandbox_feedback
            .map(|(_, at)| {
                let age = now.saturating_duration_since(at).as_secs_f32();
                (1.0 - age / 0.45).clamp(0.0, 1.0)
            })
            .unwrap_or(0.0);
        if flash_t > 0.0 {
            ctx.request_repaint_after(Duration::from_millis(24));
        }

        theme::card_label(ui, "Try Intercepted vs Click-Through");
        theme::card(ui, |ui| {
            let avail = ui.available_width();
            let mode_items = [(false, "Tap & Draw"), (true, "Click-Through")];
            let seg_w = theme::segmented_control_width(ui, &["Tap & Draw", "Click-Through"]);
            let badge_label = if self.demo_click_through {
                "CLICK-THROUGH"
            } else {
                "INTERCEPTED"
            };
            let badge_bg = if self.demo_click_through {
                theme::WARNING
            } else {
                theme::ACCENT_BRIGHT
            };

            if avail < seg_w + 132.0 {
                ui.vertical(|ui| {
                    theme::segmented_control(ui, &mut self.demo_click_through, &mode_items);
                    ui.add_space(6.0);
                    theme::pill(
                        ui,
                        badge_label,
                        badge_bg,
                        Color32::TRANSPARENT,
                        theme::DARK_ON_BRIGHT,
                        10.0,
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    theme::segmented_control(ui, &mut self.demo_click_through, &mode_items);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        theme::pill(
                            ui,
                            badge_label,
                            badge_bg,
                            Color32::TRANSPARENT,
                            theme::DARK_ON_BRIGHT,
                            10.0,
                        );
                    });
                });
            }

            ui.add_space(10.0);

            // Simulated underlying app window with live border feedback mirroring the real toolbar.
            let base_border = if self.demo_click_through {
                theme::WARNING
            } else {
                theme::ACCENT_BORDER
            };
            let flash_border = if flash_t > 0.0 {
                let flash_target = if self.demo_sandbox_feedback.is_some_and(|(passed, _)| passed) {
                    theme::SUCCESS
                } else {
                    theme::ACCENT_BRIGHT
                };
                theme::lerp_color(base_border, flash_target, flash_t * 0.75)
            } else {
                base_border
            };

            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(
                    if self.demo_click_through { 1.4_f32 } else { 1.0_f32 },
                    flash_border,
                ))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);
                        let target_label = if self.demo_under_clicks == 0 {
                            "Test App Button".to_string()
                        } else {
                            format!("Test App Button ({})", self.demo_under_clicks)
                        };
                        let clicked = if self.demo_click_through {
                            theme::accent_button(ui, &target_label).clicked()
                        } else {
                            theme::secondary_button(ui, &target_label).clicked()
                        };
                        if clicked {
                            self.record_demo_click_target(now);
                        }

                        let (status_text, status_col) = match self.demo_sandbox_feedback {
                            Some((true, _)) => (
                                format!(
                                    "Click passed through! App clicked {} time{}.",
                                    self.demo_under_clicks,
                                    if self.demo_under_clicks == 1 { "" } else { "s" }
                                ),
                                theme::SUCCESS,
                            ),
                            Some((false, _)) => (
                                format!(
                                    "Blocked by overlay — app stays safe ({} tap{} intercepted).",
                                    self.demo_intercepted_clicks,
                                    if self.demo_intercepted_clicks == 1 {
                                        ""
                                    } else {
                                        "s"
                                    }
                                ),
                                theme::ACCENT_BRIGHT,
                            ),
                            None => (
                                if self.demo_click_through {
                                    "Click-through active: clicking hits the app button underneath."
                                        .to_string()
                                } else {
                                    "Try clicking the button — then switch to Click-Through!"
                                        .to_string()
                                },
                                theme::TEXT_SECONDARY,
                            ),
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(status_text).size(12.0).color(status_col),
                            )
                            .wrap(),
                        );
                    });
                });
        });

        ui.add_space(14.0);
        theme::card_label(ui, "Passing Clicks Through When You Need To");
        theme::card(ui, |ui| {
            let interact_sub = if prefs.interact_key == InteractKey::Off {
                "Currently disabled — choose an Interact key in Settings → General to use hold-to-click"
            } else {
                "Hold your configured Interact key while clicking or scrolling apps underneath"
            };
            theme::setting_row(ui, "Temporary click-through", Some(interact_sub), |ui| {
                if prefs.interact_key == InteractKey::Off {
                    status_pill(ui, "Disabled", theme::TEXT_MUTED);
                } else {
                    theme::keycap_combo(ui, prefs.interact_key.title());
                }
            });
            theme::card_divider(ui);
            let shift_sub = if prefs.double_shift_click_through {
                "Double-tap Shift to unlock normal clicking; double-tap Shift again to return to tap/draw mode"
            } else {
                "Currently disabled — enable \"Double-tap Shift\" in Settings → General"
            };
            theme::setting_row(ui, "Toggle persistent click-through lock", Some(shift_sub), |ui| {
                if prefs.double_shift_click_through {
                    theme::keycap_combo(ui, "Shift+Shift");
                } else {
                    status_pill(ui, "Disabled", theme::TEXT_MUTED);
                }
            });
        });

        ui.add_space(14.0);
        Frame::NONE
            .fill(theme::WARNING_CARD_SOFT)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(1.0_f32, theme::WARNING_CARD_BORDER))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Visual cue: The floating toolbar outline turns amber while click-through lock is active so you always know which mode you're in.",
                    )
                    .size(12.5)
                    .color(theme::WARNING),
                );
            });
    }

    // ── Step 6: Floating Toolbar & Ready ─────────────────────────────────────

    fn draw_step_toolbar(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &mut AssetStore,
        thumbs: &mut ThumbCache,
    ) {
        theme::card_label(ui, "The Floating Bottom Toolbar");
        theme::card(ui, |ui| {
            ui.label(
                RichText::new(
                    "Move your cursor toward the bottom center of the screen while active to reveal the dark-glass toolbar.",
                )
                .size(13.0)
                .color(theme::TEXT_SECONDARY),
            );
            ui.add_space(14.0);

            // Visual mock of the floating dark-glass pill using the user's real pinned hands.
            let card_inner_w = ui.available_width();
            let max_icons = if card_inner_w < 430.0 {
                2
            } else if card_inner_w < 500.0 {
                3
            } else {
                5
            };
            let mock_wrap = card_inner_w < 410.0;
            ui.vertical_centered(|ui| {
                Frame::NONE
                    .fill(Color32::from_rgb(20, 20, 25))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0_f32, theme::GLASS_BORDER))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        let mut draw_mock_items = |ui: &mut Ui| {
                            for style_id in prefs.pinned_styles.iter().take(max_icons) {
                                let selected = *style_id == prefs.selected_style;
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                if selected {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(8),
                                        theme::ACCENT_SOFT,
                                    );
                                }
                                paint_thumb(
                                    ctx,
                                    ui.painter(),
                                    store,
                                    thumbs,
                                    style_id,
                                    r.shrink(3.0),
                                );
                            }
                            if !mock_wrap && !prefs.pinned_styles.is_empty() {
                                ui.separator();
                            }
                            for chip in ["Ink", "Tools", "Boards", "Phrases", "Settings"] {
                                theme::pill(
                                    ui,
                                    chip,
                                    theme::BG_SURFACE,
                                    Color32::TRANSPARENT,
                                    theme::TEXT_PRIMARY,
                                    10.5,
                                );
                            }
                        };
                        if mock_wrap {
                            ui.set_max_width((card_inner_w - 22.0).max(160.0));
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                draw_mock_items(ui);
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                draw_mock_items(ui);
                            });
                        }
                    });
            });

            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(
                        "Switch pinned hands, pick ink colors, toggle Highlighter / Eraser / Hold / Spotlight, load Saved Boards, or stamp Quick Phrases — all in one click.",
                    )
                    .size(12.5)
                    .color(theme::TEXT_SECONDARY),
                );
            });
        });

        ui.add_space(14.0);
        Frame::NONE
            .fill(theme::ACCENT_SOFT)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0_f32, theme::ACCENT_SOFT_BORDER))
            .inner_margin(Margin::symmetric(16, 14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("You're ready to go!")
                            .size(15.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.label(
                        RichText::new(
                            "You can reopen this guide anytime from the Tray Menu → Tutorial & Controls or Settings → Tutorial.",
                        )
                        .size(12.0)
                        .color(theme::TEXT_SECONDARY),
                    );
                });
            });
    }

    // ── Quick Controls Cheat Sheet ───────────────────────────────────────────

    fn draw_cheat_sheet(
        &mut self,
        ui: &mut Ui,
        prefs: &Preferences,
        actions: &mut Vec<TutorialAction>,
    ) {
        let clear_sub = match theme::overlay_clear_shortcut() {
            Some(local) => {
                format!("Remove all ink strokes and typed strips (or press {local} while active)")
            }
            None => "Remove all ink strokes and typed strips".to_string(),
        };

        theme::card_label(ui, "Core Controls");
        theme::card(ui, |ui| {
            let rows: Vec<(&str, &str, String)> = vec![
                (
                    "Toggle pointer on / off",
                    "Global shortcut or click tray icon",
                    prefs.toggle_shortcut.display(),
                ),
                ("Tap", "Press hand animation + optional sound", "Left Click".into()),
                ("Draw ink / highlighter", "Sketch smooth curves on screen", "Drag".into()),
                (
                    "Draw arrow",
                    "Snap an arrowhead onto your stroke",
                    theme::arrow_drag_shortcut().into(),
                ),
                (
                    "Arm live typewriter",
                    "Right-click empty space to drop a typing strip at cursor",
                    "Right Click".into(),
                ),
                (
                    "Commit typed label",
                    "Finish typing a strip (or left-click anywhere)",
                    "Enter".into(),
                ),
                (
                    "Pin typed label permanently",
                    "Keep the current typed strip on screen without auto-fading",
                    theme::pin_label_shortcut().into(),
                ),
                (
                    "Erase single stroke or label",
                    "Right-click directly on any stroke or label to remove it",
                    "Right Click".into(),
                ),
                (
                    "Clear all annotations",
                    &clear_sub,
                    prefs.clear_shortcut.display(),
                ),
                (
                    "Cancel typing / Exit overlay",
                    "Close trays, cancel typing, dismiss strips, or exit overlay",
                    "Esc".into(),
                ),
            ];
            for (i, (title, sub, key)) in rows.iter().enumerate() {
                if i > 0 {
                    theme::card_divider(ui);
                }
                theme::setting_row(ui, title, Some(sub), |ui| theme::keycap_combo(ui, key));
            }
        });

        ui.add_space(16.0);
        theme::card_label(ui, "Presentation & Click-Through");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Undo last annotation",
                Some("Undo stroke, erase, or typed strip"),
                |ui| theme::keycap_combo(ui, theme::undo_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row_reserved(
                ui,
                "Redo annotation",
                Some("Restore undone stroke or strip"),
                156.0,
                |ui| theme::keycap_combo(ui, theme::redo_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Save current board",
                Some("Snapshot drawings & notes to a named board"),
                |ui| theme::keycap_combo(ui, theme::save_board_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Temporary click-through",
                Some(if prefs.interact_key == InteractKey::Off {
                    "Disabled in Settings → General"
                } else {
                    "Hold to click windows underneath"
                }),
                |ui| {
                    if prefs.interact_key == InteractKey::Off {
                        status_pill(ui, "Disabled", theme::TEXT_MUTED);
                    } else {
                        theme::keycap_combo(ui, prefs.interact_key.title());
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Toggle click-through lock",
                Some(if prefs.double_shift_click_through {
                    "Double-tap Shift to lock/unlock clicking through"
                } else {
                    "Disabled in Settings → General"
                }),
                |ui| {
                    if prefs.double_shift_click_through {
                        theme::keycap_combo(ui, "Shift+Shift");
                    } else {
                        status_pill(ui, "Disabled", theme::TEXT_MUTED);
                    }
                },
            );
        });

        ui.add_space(16.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::accent_button(ui, "Start Pointing Now").clicked() {
                actions.push(TutorialAction::MarkSeen);
                actions.push(TutorialAction::StartPointing);
            }
        });
    }
}

fn point_segment_dist_sq(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= 1e-8 {
        return (p - a).length_sq();
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = a + ab * t;
    (p - proj).length_sq()
}

fn find_practice_stroke_near(
    strokes: &[PracticeStroke],
    norm_pos: Vec2,
    radius: f32,
) -> Option<usize> {
    let r2 = radius * radius;
    for (idx, stroke) in strokes.iter().enumerate().rev() {
        if stroke.points.len() == 1 {
            if (stroke.points[0] - norm_pos).length_sq() <= r2 {
                return Some(idx);
            }
        } else if stroke
            .points
            .windows(2)
            .any(|seg| point_segment_dist_sq(norm_pos, seg[0], seg[1]) <= r2)
        {
            return Some(idx);
        }
    }
    None
}

/// Scales monospace text down within `[min_size, base_size]` to fit `max_width`,
/// truncating cleanly with `"…"` only if it still exceeds `max_width` at `min_size`.
fn fit_monospace_text(
    painter: &egui::Painter,
    text: &str,
    base_size: f32,
    min_size: f32,
    max_width: f32,
) -> (String, f32) {
    let full = painter.layout_no_wrap(
        text.to_string(),
        FontId::monospace(base_size),
        theme::TEXT_PRIMARY,
    );
    if full.size().x <= max_width || full.size().x <= 1.0 {
        return (text.to_string(), base_size);
    }
    let scaled = (base_size * (max_width / full.size().x)).clamp(min_size, base_size);
    let font = FontId::monospace(scaled);
    let fitted = theme::truncate_text_to_width(painter, text, &font, max_width);
    (fitted, scaled)
}

fn status_pill(ui: &mut Ui, label: &str, color: Color32) {
    theme::pill(
        ui,
        label,
        theme::BG_SURFACE,
        theme::BORDER_CARD,
        color,
        11.5,
    );
}

fn feature_card(ui: &mut Ui, width: f32, title: &str, body: &str, badge: &str) {
    Frame::NONE
        .fill(theme::BG_CARD)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            let inner_w = (width - 28.0).max(120.0);
            // Always establish a vertical layout inside the card so body copy wraps
            // even when `feature_card` is placed inside a `ui.horizontal(...)` row.
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                ui.set_min_height(if width < 380.0 { 118.0 } else { 106.0 });
                let badge_g = ui.painter().layout_no_wrap(
                    badge.to_string(),
                    FontId::proportional(10.5),
                    theme::ACCENT_BRIGHT,
                );
                let title_g = ui.painter().layout_no_wrap(
                    title.to_string(),
                    FontId::proportional(14.0),
                    theme::TEXT_PRIMARY,
                );
                let badge_w = (badge_g.size().x + 16.0).ceil();
                if title_g.size().x + badge_w + 10.0 <= inner_w {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(14.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            theme::pill(
                                ui,
                                badge,
                                theme::ACCENT_SOFT,
                                theme::rgba_premul(167, 139, 250, 55),
                                theme::ACCENT_BRIGHT,
                                10.5,
                            );
                        });
                    });
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(title)
                                .size(14.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    theme::pill(
                        ui,
                        badge,
                        theme::ACCENT_SOFT,
                        theme::rgba_premul(167, 139, 250, 55),
                        theme::ACCENT_BRIGHT,
                        10.5,
                    );
                }
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(RichText::new(body).size(12.0).color(theme::TEXT_SECONDARY))
                        .wrap(),
                );
            });
        });
}

fn paint_thumb(
    ctx: &egui::Context,
    painter: &egui::Painter,
    store: &mut AssetStore,
    thumbs: &mut ThumbCache,
    style_id: &str,
    rect: Rect,
) {
    if style_id == "laser" {
        let r = rect.width().min(rect.height()) * 0.25;
        painter.circle_filled(
            rect.center(),
            r * 1.45,
            theme::rgba_premul(255, 40, 30, 75),
        );
        painter.circle_filled(rect.center(), r * 0.9, Color32::from_rgb(255, 40, 30));
        painter.circle_filled(rect.center(), r * 0.36, Color32::from_rgb(255, 220, 210));
    } else if let Some(tex) = thumbs.get_or_load(ctx, store, style_id) {
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let title = store
            .resolve_style(style_id)
            .map(|d| d.title)
            .unwrap_or_else(|| style_id.to_string());
        theme::paint_style_fallback_monogram(painter, rect, &title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutorial_step_titles_and_short_titles_match() {
        assert_eq!(STEP_TITLES.len(), STEP_SHORT_TITLES.len());
        assert_eq!(TutorialState::step_count(), 6);
    }

    #[test]
    fn tutorial_navigation_respects_bounds() {
        let mut tut = TutorialState::default();
        assert_eq!(tut.step(), 0);
        assert!(!tut.prev_step());
        assert_eq!(tut.step(), 0);

        for expected in 1..TutorialState::step_count() {
            assert!(tut.next_step());
            assert_eq!(tut.step(), expected);
        }
        // Clamped at last step.
        assert!(!tut.next_step());
        assert_eq!(tut.step(), TutorialState::step_count() - 1);

        // Out-of-bounds jump clamps safely.
        tut.go_to_step(999);
        assert_eq!(tut.step(), TutorialState::step_count() - 1);

        // Cheat sheet toggle and reset.
        tut.set_cheat_sheet(true);
        assert!(tut.is_cheat_sheet());
        tut.reset_to_start();
        assert_eq!(tut.step(), 0);
        assert!(!tut.is_cheat_sheet());
    }

    #[test]
    fn practice_canvas_hit_test_finds_topmost_stroke() {
        let strokes = vec![
            PracticeStroke {
                points: vec![Vec2::new(0.2, 0.2), Vec2::new(0.5, 0.5)],
                tool: PracticeTool::Pen,
            },
            PracticeStroke {
                points: vec![Vec2::new(0.5, 0.5), Vec2::new(0.8, 0.2)],
                tool: PracticeTool::Arrow,
            },
        ];
        assert_eq!(find_practice_stroke_near(&strokes, Vec2::new(0.51, 0.5), 0.05), Some(1));
        assert_eq!(find_practice_stroke_near(&strokes, Vec2::new(0.2, 0.21), 0.05), Some(0));
        // Midpoint along the straight segment from (0.2, 0.2) to (0.5, 0.5) is (0.35, 0.35).
        assert_eq!(find_practice_stroke_near(&strokes, Vec2::new(0.35, 0.35), 0.03), Some(0));
        // Midpoint along second stroke (0.5, 0.5) -> (0.8, 0.2) is (0.65, 0.35).
        assert_eq!(find_practice_stroke_near(&strokes, Vec2::new(0.65, 0.35), 0.03), Some(1));
        assert_eq!(find_practice_stroke_near(&strokes, Vec2::new(0.95, 0.95), 0.05), None);
    }

    #[test]
    fn tutorial_step3_typewriter_sandbox_commits_pins_and_prunes() {
        let mut tut = TutorialState::new();
        let t0 = Instant::now();

        // Commits initial text as fading strip.
        assert!(tut.demo_commit_at(false, t0));
        assert_eq!(tut.demo_strip_count(), 1);
        assert_eq!(tut.demo_pinned_count(), 0);
        // Empty text cannot be committed.
        assert!(!tut.demo_commit_at(true, t0));

        // Commit a pinned strip.
        tut.demo_set_text("Key point!");
        assert!(tut.demo_commit_at(true, t0));
        assert_eq!(tut.demo_strip_count(), 2);
        assert_eq!(tut.demo_pinned_count(), 1);

        // After fade duration elapses, fading strip expires while pinned strip persists.
        let t_later = t0 + Duration::from_secs_f32(DEMO_FADE_SECS + 1.0);
        tut.demo_prune_expired(t_later);
        assert_eq!(tut.demo_strip_count(), 1);
        assert_eq!(tut.demo_pinned_count(), 1);

        // Cap at MAX_DEMO_STRIPS.
        for i in 0..5 {
            tut.demo_set_text(format!("Line {i}"));
            assert!(tut.demo_commit_at(true, t_later));
        }
        assert_eq!(tut.demo_strip_count(), MAX_DEMO_STRIPS);

        tut.demo_clear();
        assert_eq!(tut.demo_strip_count(), 0);
    }

    #[test]
    fn tutorial_all_steps_and_cheat_sheet_fit_without_horizontal_clipping() {
        let prefs = Preferences::default();
        let mut store = AssetStore::new();

        for viewport_w in [340.0_f32, 480.0_f32, 760.0_f32] {
            for mode in 0..=TutorialState::step_count() {
                let ctx = egui::Context::default();
                theme::configure_context(&ctx);
                let mut thumbs = ThumbCache::new();
                let mut tut = TutorialState::new();
                if mode == TutorialState::step_count() {
                    tut.set_cheat_sheet(true);
                } else {
                    tut.go_to_step(mode);
                }
                // Populate realistic stress data on interactive sandboxes.
                tut.practice_strokes.push(PracticeStroke {
                    points: vec![Vec2::new(0.15, 0.25), Vec2::new(0.85, 0.75)],
                    tool: PracticeTool::Arrow,
                });
                tut.demo_set_text("A forty-character live typewriter banner!");
                tut.demo_commit_current(true);
                tut.demo_set_text("Another long forty-character active text");

                let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(viewport_w, 900.0));
                let mut out = None;
                for _ in 0..2 {
                    out = Some(ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default()
                                .frame(
                                    Frame::NONE
                                        .fill(theme::BG_CANVAS)
                                        .inner_margin(Margin::same(12)),
                                )
                                .show(ctx, |ui| {
                                    tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, false);
                                });
                        },
                    ));
                }
                let out = out.unwrap();
                for cs in &out.shapes {
                    if let Shape::Text(ts) = &cs.shape {
                        let bb = ts.visual_bounding_rect();
                        let txt = ts.galley.text();
                        if txt.is_empty() || !bb.is_finite() {
                            continue;
                        }
                        // Single-line `TextEdit` scrolls horizontally within its own clip rect;
                        // verify its clip box stays inside the viewport, and verify every other
                        // label/widget text fits strictly inside both its clip rect and viewport.
                        let is_demo_input_text =
                            txt == "Another long forty-character active text";
                        if is_demo_input_text {
                            assert!(
                                cs.clip_rect.left() >= 0.0
                                    && cs.clip_rect.right() <= viewport_w + 1.5,
                                "[tutorial mode={mode} @ w={viewport_w}] TextEdit clip rect overflowed: clip={:?}",
                                cs.clip_rect
                            );
                            continue;
                        }
                        assert!(
                            bb.right() <= cs.clip_rect.right() + 2.5
                                && bb.left() >= cs.clip_rect.left() - 2.5
                                && bb.right() <= viewport_w + 1.5,
                            "[tutorial mode={mode} @ w={viewport_w}] text clipped horizontally: {txt:?} bb={bb:?} clip={:?}",
                            cs.clip_rect
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn tutorial_keyboard_shortcuts_step_and_exit_cheat_sheet_cleanly() {
        let ctx = egui::Context::default();
        theme::configure_context(&ctx);
        let prefs = Preferences::default();
        let mut store = AssetStore::new();
        let mut thumbs = ThumbCache::new();
        let mut tut = TutorialState::new();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 720.0));

        let press = |key: egui::Key| egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };

        // ArrowRight steps from 0 -> 1.
        let _ = ctx.run(press(egui::Key::ArrowRight), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
            });
        });
        assert_eq!(tut.step(), 1);

        // ArrowLeft steps back from 1 -> 0.
        let _ = ctx.run(press(egui::Key::ArrowLeft), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
            });
        });
        assert_eq!(tut.step(), 0);

        // End jumps to last step; Home jumps back to step 0.
        let _ = ctx.run(press(egui::Key::End), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
            });
        });
        assert_eq!(tut.step(), TutorialState::step_count() - 1);

        let _ = ctx.run(press(egui::Key::Home), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
            });
        });
        assert_eq!(tut.step(), 0);

        // Esc in Cheat Sheet returns cleanly to Walkthrough.
        tut.set_cheat_sheet(true);
        let _ = ctx.run(press(egui::Key::Escape), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
            });
        });
        assert!(!tut.is_cheat_sheet());
    }

    #[test]
    fn tutorial_step5_click_through_sandbox_simulates_intercept_and_pass_through() {
        let ctx = egui::Context::default();
        theme::configure_context(&ctx);
        let prefs = Preferences::default();
        let mut store = AssetStore::new();
        let mut thumbs = ThumbCache::new();
        let mut tut = TutorialState::new();
        tut.go_to_step(4);

        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 720.0));
        let find_button_center = |out: &egui::FullOutput, needle: &str| -> Pos2 {
            out.shapes
                .iter()
                .find_map(|cs| match &cs.shape {
                    Shape::Text(ts) if ts.galley.text().starts_with(needle) => {
                        Some(ts.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing button text starting with {needle:?}"))
        };

        let click_at = |ctx: &egui::Context,
                        tut: &mut TutorialState,
                        store: &mut AssetStore,
                        thumbs: &mut ThumbCache,
                        pos: Pos2| {
            for pressed in [true, false] {
                let raw = egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        tut.draw(ctx, ui, &prefs, store, thumbs, true);
                    });
                });
            }
        };

        // Initial render in Intercepted mode (default).
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    tut.draw(ctx, ui, &prefs, &mut store, &mut thumbs, true);
                });
            },
        );
        let target_pos = find_button_center(&out, "Test App Button");
        assert!(!tut.demo_click_through());

        // Clicking in Intercepted mode blocks the underlying button.
        click_at(&ctx, &mut tut, &mut store, &mut thumbs, target_pos);
        assert_eq!(tut.demo_intercepted_clicks(), 1);
        assert_eq!(tut.demo_under_clicks(), 0);

        // Toggle to Click-Through mode via UI and click again -> passes through to app.
        let ct_toggle_pos = find_button_center(&out, "Click-Through");
        click_at(&ctx, &mut tut, &mut store, &mut thumbs, ct_toggle_pos);
        assert!(tut.demo_click_through());

        click_at(&ctx, &mut tut, &mut store, &mut thumbs, target_pos);
        assert_eq!(tut.demo_under_clicks(), 1);
        assert_eq!(tut.demo_intercepted_clicks(), 1);

        // Reset clears all sandbox counters and returns to Intercepted mode.
        tut.reset_to_start();
        assert!(!tut.demo_click_through());
        assert_eq!(tut.demo_under_clicks(), 0);
        assert_eq!(tut.demo_intercepted_clicks(), 0);
    }
}
