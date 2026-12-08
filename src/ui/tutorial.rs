use crate::pointer_style::AssetStore;
use crate::preferences::Preferences;
use crate::ui::theme;
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialAction {
    RequestPermission,
    StartPointing,
    JumpToPointers,
    JumpToPresentation,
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

const STEP_TITLES: &[&str] = &[
    "Welcome",
    "Tap & Draw",
    "Typewriter",
    "Presentation",
    "Click-Through",
    "Toolbar",
];

pub struct TutorialState {
    step: usize,
    cheat_sheet: bool,
    practice_tool: PracticeTool,
    practice_strokes: Vec<PracticeStroke>,
    drawing_active: bool,
    demo_text: String,
}

impl TutorialState {
    pub fn new() -> Self {
        Self {
            step: 0,
            cheat_sheet: false,
            practice_tool: PracticeTool::Pen,
            practice_strokes: Vec::new(),
            drawing_active: false,
            demo_text: "LOOK HERE ↓".to_string(),
        }
    }

    pub fn reset_to_start(&mut self) {
        self.step = 0;
        self.cheat_sheet = false;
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

        // Header with Walkthrough / Cheat Sheet segmented switcher.
        ui.horizontal(|ui| {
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
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut mode = if self.cheat_sheet { 1usize } else { 0usize };
                if theme::segmented_control(ui, &mut mode, &[(0, "Walkthrough"), (1, "Cheat Sheet")])
                {
                    self.cheat_sheet = mode == 1;
                }
            });
        });

        ui.add_space(16.0);

        if self.cheat_sheet {
            self.draw_cheat_sheet(ui, prefs, &mut actions);
            return actions;
        }

        // Clickable progress stepper.
        self.draw_stepper(ui);
        ui.add_space(16.0);

        match self.step {
            0 => self.draw_step_welcome(ctx, ui, prefs, store, thumbs, has_permission, &mut actions),
            1 => self.draw_step_draw(ui, prefs, store),
            2 => self.draw_step_typewriter(ui, prefs, store),
            3 => self.draw_step_presentation(ui, &mut actions),
            4 => self.draw_step_click_through(ui, prefs),
            _ => self.draw_step_toolbar(ctx, ui, prefs, store, thumbs),
        }

        ui.add_space(18.0);

        // Footer navigation bar.
        ui.horizontal(|ui| {
            if self.step > 0 {
                if theme::secondary_button(ui, "← Back").clicked() {
                    self.step -= 1;
                }
            } else if !prefs.tutorial_seen && theme::secondary_button(ui, "Skip for now").clicked()
            {
                actions.push(TutorialAction::MarkSeen);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.step + 1 < STEP_TITLES.len() {
                    if theme::accent_button(ui, "Next →").clicked() {
                        self.step += 1;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Step {} of {}", self.step + 1, STEP_TITLES.len()))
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

        actions
    }

    fn draw_stepper(&mut self, ui: &mut Ui) {
        let count = STEP_TITLES.len();
        let spacing = 6.0;
        let avail_w = ui.available_width();
        let pill_w = ((avail_w - spacing * (count as f32 - 1.0)) / count as f32).floor();

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            for (idx, title) in STEP_TITLES.iter().enumerate() {
                let active = idx == self.step;
                let completed = idx < self.step;
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(pill_w, 32.0), Sense::click());
                let painter = ui.painter();

                let bg = if active {
                    theme::ACCENT_SOFT
                } else if resp.hovered() {
                    theme::BG_SURFACE
                } else {
                    theme::BG_CARD
                };
                let stroke = if active {
                    Stroke::new(1.25_f32, theme::ACCENT_BRIGHT)
                } else if completed {
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(139, 92, 246, 75),
                    )
                } else {
                    Stroke::new(1.0_f32, theme::BORDER_CARD)
                };

                painter.rect_filled(rect, CornerRadius::same(8), bg);
                painter.rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);

                let badge_col = if active {
                    theme::ACCENT
                } else if completed {
                    theme::SUCCESS
                } else {
                    theme::BG_SURFACE_HOVER
                };
                let badge_center = Pos2::new(rect.left() + 15.0, rect.center().y);
                painter.circle_filled(badge_center, 8.0, badge_col);
                painter.text(
                    badge_center,
                    egui::Align2::CENTER_CENTER,
                    if completed {
                        "✓".to_string()
                    } else {
                        format!("{}", idx + 1)
                    },
                    FontId::proportional(10.0),
                    if active || completed {
                        Color32::WHITE
                    } else {
                        theme::TEXT_SECONDARY
                    },
                );

                painter.text(
                    Pos2::new(rect.left() + 28.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    *title,
                    FontId::proportional(11.5),
                    if active {
                        Color32::WHITE
                    } else if completed {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    },
                );

                if resp.clicked() {
                    self.step = idx;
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
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(16),
                    Color32::from_rgba_unmultiplied(139, 92, 246, 38),
                );
                ui.painter().rect_stroke(
                    icon_rect,
                    CornerRadius::same(16),
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(167, 139, 250, 90),
                    ),
                    StrokeKind::Inside,
                );
                paint_thumb(ctx, ui.painter(), store, thumbs, &prefs.selected_style, icon_rect.shrink(6.0));

                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Welcome to TinyTypeHand")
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
                });
            });
        });

        ui.add_space(14.0);

        if !has_permission {
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(255, 159, 10, 26))
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 159, 10, 110),
                ))
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("First: Grant Accessibility Permission")
                                    .size(13.5)
                                    .strong()
                                    .color(theme::WARNING),
                            );
                            ui.label(
                                RichText::new(
                                    "Required so TinyTypeHand can intercept clicks, draw strokes, and hide the OS cursor.",
                                )
                                .size(12.0)
                                .color(theme::TEXT_SECONDARY),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let btn = egui::Button::new(
                                RichText::new("Grant Permission…")
                                    .size(12.5)
                                    .strong()
                                    .color(Color32::from_rgb(20, 16, 10)),
                            )
                            .fill(theme::WARNING)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(0.0, 30.0));
                            if ui.add(btn).clicked() {
                                actions.push(TutorialAction::RequestPermission);
                            }
                        });
                    });
                });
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
                    Frame::NONE
                        .fill(theme::BG_SURFACE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("Tray Menu")
                                    .size(11.5)
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                },
            );
        });
    }

    // ── Step 2: Point, Tap & Draw (Interactive Mini Canvas) ──────────────────

    fn draw_step_draw(&mut self, ui: &mut Ui, prefs: &Preferences, store: &AssetStore) {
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

        theme::card_label(ui, "Try Sketching Right Here");
        Frame::NONE
            .fill(theme::BG_CARD)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::segmented_control(
                        ui,
                        &mut self.practice_tool,
                        &[
                            (PracticeTool::Pen, "Pen"),
                            (PracticeTool::Highlighter, "Highlighter"),
                            (PracticeTool::Arrow, "Arrow"),
                        ],
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::secondary_button(ui, "Clear Canvas").clicked() {
                            self.practice_strokes.clear();
                        }
                    });
                });

                ui.add_space(8.0);

                let avail_w = ui.available_width();
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(avail_w, 138.0), Sense::click_and_drag());
                let painter = ui.painter_at(rect);

                painter.rect_filled(rect, CornerRadius::same(10), theme::BG_INPUT);
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                    StrokeKind::Inside,
                );

                // Subtle dot grid.
                let mut gx = rect.left() + 16.0;
                while gx < rect.right() - 8.0 {
                    let mut gy = rect.top() + 16.0;
                    while gy < rect.bottom() - 8.0 {
                        painter.circle_filled(
                            Pos2::new(gx, gy),
                            1.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                        );
                        gy += 18.0;
                    }
                    gx += 18.0;
                }

                // Handle live mouse drawing inside the practice canvas.
                if resp.drag_started() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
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
                } else if resp.dragged() && self.drawing_active {
                    if let (Some(pos), Some(last)) =
                        (resp.interact_pointer_pos(), self.practice_strokes.last_mut())
                    {
                        let norm = Vec2::new(
                            ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                            ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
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

                if self.practice_strokes.is_empty() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Click & drag here to test ink, highlighter, or arrows",
                        FontId::proportional(13.0),
                        theme::TEXT_MUTED,
                    );
                }

                for stroke in &self.practice_strokes {
                    let pts: Vec<Pos2> = stroke
                        .points
                        .iter()
                        .map(|n| {
                            Pos2::new(rect.left() + n.x * rect.width(), rect.top() + n.y * rect.height())
                        })
                        .collect();
                    if pts.len() < 2 {
                        if let Some(&p) = pts.first() {
                            painter.circle_filled(p, 3.0, ink_col);
                        }
                        continue;
                    }
                    match stroke.tool {
                        PracticeTool::Pen => {
                            painter.add(Shape::line(pts, Stroke::new(3.5_f32, ink_col)));
                        }
                        PracticeTool::Highlighter => {
                            let hi = Color32::from_rgba_unmultiplied(
                                ink_col.r(),
                                ink_col.g(),
                                ink_col.b(),
                                85,
                            );
                            painter.add(Shape::line(pts, Stroke::new(14.0_f32, hi)));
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
                |ui| {
                    theme::keycap_combo(
                        ui,
                        if cfg!(target_os = "macos") {
                            "⌘+Drag"
                        } else {
                            "Ctrl+Drag"
                        },
                    )
                },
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

    fn draw_step_typewriter(&mut self, ui: &mut Ui, prefs: &Preferences, store: &AssetStore) {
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

        theme::card_label(ui, "Live Typewriter Preview");
        theme::card(ui, |ui| {
            // Styled preview of how a mechanical typewriter strip looks on screen.
            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(16, 18))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let shown = if self.demo_text.trim().is_empty() {
                            "TYPE ANYTHING…"
                        } else {
                            self.demo_text.as_str()
                        };
                        Frame::NONE
                            .fill(Color32::from_rgb(20, 20, 26))
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.5_f32, accent))
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(shown)
                                        .monospace()
                                        .size(18.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                            });
                    });
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.demo_text)
                        .hint_text("Type a sample label…")
                        .desired_width(240.0)
                        .margin(Margin::symmetric(10, 6)),
                );
                if theme::secondary_button(ui, "Sample: IMPORTANT").clicked() {
                    self.demo_text = "IMPORTANT".to_string();
                }
                if theme::secondary_button(ui, "Sample: Q&A").clicked() {
                    self.demo_text = "Q&A".to_string();
                }
            });
        });

        ui.add_space(14.0);
        theme::card_label(ui, "How Live Typing Works");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Just start typing anywhere",
                Some("While the hand is active, typing stamps a mechanical text strip at your cursor"),
                |ui| theme::keycap_combo(ui, "A–Z"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Place a label at a specific spot",
                Some("Right-click empty space to drop a fresh typewriter cursor right there"),
                |ui| theme::keycap_combo(ui, "Right Click"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Finish typing or stamp Quick Phrases",
                Some("Press Esc to commit/dismiss, or click preset phrases from the floating toolbar"),
                |ui| theme::keycap_combo(ui, "Esc"),
            );
        });
    }

    // ── Step 4: Presentation Superpowers ─────────────────────────────────────

    fn draw_step_presentation(&mut self, ui: &mut Ui, actions: &mut Vec<TutorialAction>) {
        theme::card_label(ui, "Built for Live Demos & Talks");

        // 2x2 grid of crisp presentation feature cards.
        let spacing = 10.0;
        let card_w = ((ui.available_width() - spacing) * 0.5).floor();

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            feature_card(
                ui,
                card_w,
                "Hold / Pin Mode",
                "Keep all drawings and typed labels pinned on screen until you explicitly clear them — even across hide/show toggles.",
                "Toolbar / Tray",
            );
            feature_card(
                ui,
                card_w,
                "Cursor Spotlight",
                "Softly dim the rest of the screen around your cursor so your audience's eyes stay locked on what matters.",
                "Toolbar / Tray",
            );
        });

        ui.add_space(spacing);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = spacing;
            feature_card(
                ui,
                card_w,
                "Saved Boards",
                "Snapshot your current strokes and notes into named boards, then switch between slides or diagrams on demand.",
                if cfg!(target_os = "macos") {
                    "⌘S"
                } else {
                    "Ctrl+S"
                },
            );
            feature_card(
                ui,
                card_w,
                "Undo, Redo & Eraser",
                "Step backward/forward cleanly, or switch to the Eraser tool to sweep away individual strokes and labels.",
                if cfg!(target_os = "macos") {
                    "⌘Z / ⇧⌘Z"
                } else {
                    "Ctrl+Z"
                },
            );
        });

        ui.add_space(14.0);
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Customize Spotlight, Hold & Quick Phrases",
                Some("Tune spotlight radius, dim opacity, and reusable phrase buttons anytime"),
                |ui| {
                    if theme::secondary_button(ui, "Open Presentation Settings →").clicked() {
                        actions.push(TutorialAction::JumpToPresentation);
                    }
                },
            );
        });
    }

    // ── Step 5: Click-Through Mode ───────────────────────────────────────────

    fn draw_step_click_through(&mut self, ui: &mut Ui, prefs: &Preferences) {
        theme::card(ui, |ui| {
            ui.label(
                RichText::new("Why clicks don't hit windows underneath")
                    .size(15.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "When TinyTypeHand is active, clicks are intercepted so you can tap and draw on top of slides, code, or browsers without accidentally pressing buttons underneath.",
                )
                .size(13.0)
                .color(theme::TEXT_SECONDARY),
            );
        });

        ui.add_space(14.0);
        theme::card_label(ui, "Passing Clicks Through When You Need To");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Temporary click-through",
                Some("Hold your configured Interact key while clicking or scrolling apps underneath"),
                |ui| theme::keycap_combo(ui, prefs.interact_key.title()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Toggle persistent click-through lock",
                Some("Double-tap Shift to unlock normal clicking; double-tap Shift again to return to tap/draw mode"),
                |ui| theme::keycap_combo(ui, "Shift+Shift"),
            );
        });

        ui.add_space(14.0);
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(255, 159, 10, 22))
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(255, 159, 10, 85),
            ))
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
            ui.vertical_centered(|ui| {
                Frame::NONE
                    .fill(Color32::from_rgb(20, 20, 25))
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                    ))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for style_id in prefs.pinned_styles.iter().take(5) {
                                let selected = *style_id == prefs.selected_style;
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                                if selected {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(8),
                                        theme::ACCENT_SOFT,
                                    );
                                }
                                paint_thumb(ctx, ui.painter(), store, thumbs, style_id, r.shrink(3.0));
                            }
                            ui.separator();
                            for chip in ["Ink", "Tools", "Boards", "Phrases", "⚙"] {
                                Frame::NONE
                                    .fill(theme::BG_SURFACE)
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::symmetric(7, 5))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(chip)
                                                .size(11.0)
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                    });
                            }
                        });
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
            .stroke(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(167, 139, 250, 75),
            ))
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
        let arrow_mod = if cfg!(target_os = "macos") {
            "⌘+Drag"
        } else {
            "Ctrl+Drag"
        };
        let undo_key = if cfg!(target_os = "macos") {
            "⌘Z"
        } else {
            "Ctrl+Z"
        };
        let redo_key = if cfg!(target_os = "macos") {
            "⇧⌘Z"
        } else {
            "Ctrl+Shift+Z"
        };
        let save_key = if cfg!(target_os = "macos") {
            "⌘S"
        } else {
            "Ctrl+S"
        };

        theme::card_label(ui, "Core Controls");
        theme::card(ui, |ui| {
            let rows: &[(&str, &str, String)] = &[
                (
                    "Toggle pointer on / off",
                    "Global shortcut or click tray icon",
                    prefs.toggle_shortcut.display(),
                ),
                ("Tap", "Press hand animation + optional sound", "Left Click".into()),
                ("Draw ink / highlighter", "Sketch smooth curves on screen", "Drag".into()),
                ("Draw arrow", "Snap an arrowhead onto your stroke", arrow_mod.into()),
                ("Live typewriter", "Just start typing or right-click empty space", "A–Z".into()),
                ("Erase single stroke or label", "Delete one item without clearing the rest", "Right Click".into()),
                ("Clear all annotations", "Remove all ink strokes and typed strips", prefs.clear_shortcut.display()),
                ("Cancel typing / Exit overlay", "Step out of typing or dismiss TinyTypeHand", "Esc".into()),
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
            let rows: &[(&str, &str, &str)] = &[
                ("Undo last annotation", "Undo stroke, erase, or typed strip", undo_key),
                ("Redo annotation", "Restore undone stroke or strip", redo_key),
                ("Save current board", "Snapshot drawings & notes to a named board", save_key),
                ("Temporary click-through", "Hold to click windows underneath", prefs.interact_key.title()),
                ("Toggle click-through lock", "Double-tap Shift to lock/unlock clicking through", "Shift+Shift"),
            ];
            for (i, (title, sub, key)) in rows.iter().enumerate() {
                if i > 0 {
                    theme::card_divider(ui);
                }
                theme::setting_row(ui, title, Some(sub), |ui| theme::keycap_combo(ui, key));
            }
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

fn feature_card(ui: &mut Ui, width: f32, title: &str, body: &str, badge: &str) {
    Frame::NONE
        .fill(theme::BG_CARD)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(width - 28.0);
            ui.set_min_height(96.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::NONE
                        .fill(theme::ACCENT_SOFT)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(badge)
                                    .size(10.5)
                                    .strong()
                                    .color(theme::ACCENT_BRIGHT),
                            );
                        });
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new(body).size(12.0).color(theme::TEXT_SECONDARY));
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
            Color32::from_rgba_unmultiplied(255, 40, 30, 75),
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
    }
}
