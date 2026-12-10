use crate::intro::{IntroHudSnapshot, INTRO_CHAPTERS};
use crate::pointer_style::AssetStore;
use crate::preferences::Preferences;
use crate::ui::theme;
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroHudAction {
    TogglePause,
    ToggleMute,
    SeekChapter(usize),
    Replay,
    Skip,
    StartPointing,
    OpenGuide,
    RequestPermission,
}

pub struct IntroHudUi {
    pub thumbs: ThumbCache,
    pub interactive_rects: Vec<Rect>,
    theme_applied: bool,
}

impl Default for IntroHudUi {
    fn default() -> Self {
        Self::new()
    }
}

impl IntroHudUi {
    pub fn new() -> Self {
        Self {
            thumbs: ThumbCache::new(),
            interactive_rects: Vec::new(),
            theme_applied: false,
        }
    }

    pub fn desired_size_for_viewport(
        &self,
        snap: &IntroHudSnapshot,
        has_permission: bool,
        max_viewport_w: f32,
    ) -> [f32; 2] {
        let base_w: f32 = if snap.finished {
            if has_permission {
                720.0
            } else {
                840.0
            }
        } else {
            690.0
        };
        let cap = if max_viewport_w.is_finite() && max_viewport_w >= 320.0 {
            max_viewport_w
        } else {
            720.0
        };
        let w = base_w.min(cap).max(360.0);
        let h = if w < 540.0 { 164.0 } else { 148.0 };
        [w, h]
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        snap: &IntroHudSnapshot,
        prefs: &Preferences,
        store: &mut AssetStore,
        has_permission: bool,
    ) -> Vec<IntroHudAction> {
        if !self.theme_applied {
            theme::configure_context(ctx);
            self.theme_applied = true;
        }
        let mut actions = Vec::new();
        self.interactive_rects.clear();

        let accent_rgb = snap.chapter.accent_rgb;
        let accent = Color32::from_rgb(accent_rgb[0], accent_rgb[1], accent_rgb[2]);
        let accent_soft = theme::rgba_premul(accent_rgb[0], accent_rgb[1], accent_rgb[2], 42);
        let accent_border = theme::rgba_premul(accent_rgb[0], accent_rgb[1], accent_rgb[2], 140);

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::TRANSPARENT).inner_margin(Margin::same(6)))
            .show(ctx, |ui| {
                let card_resp = Frame::NONE
                    .fill(theme::GLASS_BG)
                    .corner_radius(CornerRadius::same(18))
                    .stroke(Stroke::new(1.25_f32, theme::GLASS_BORDER))
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        let avail_w = ui.available_width();
                        ui.set_width(avail_w);

                        // ── Top Stories-style 5-segment interactive chapter timeline ──
                        self.draw_chapter_bars(ui, snap, &mut actions);
                        ui.add_space(10.0);

                        if snap.finished {
                            self.draw_finale_row(
                                ctx,
                                ui,
                                prefs,
                                store,
                                has_permission,
                                &mut actions,
                            );
                        } else {
                            self.draw_playing_row(
                                ctx,
                                ui,
                                snap,
                                store,
                                accent,
                                accent_soft,
                                accent_border,
                                &mut actions,
                            );
                        }
                    })
                    .response;

                // Subtle luminous accent hairline along the top edge of the glass card.
                let card_rect = card_resp.rect;
                let glow_bar = Rect::from_min_size(
                    Pos2::new(card_rect.left() + 22.0, card_rect.top() + 0.5),
                    Vec2::new((card_rect.width() - 44.0).max(0.0), 1.5),
                );
                let glow_col = if snap.finished {
                    theme::rgba_premul(167, 139, 250, 140)
                } else {
                    theme::rgba_premul(accent_rgb[0], accent_rgb[1], accent_rgb[2], 150)
                };
                ui.painter().rect_filled(glow_bar, CornerRadius::same(1), glow_col);

                self.interactive_rects.push(card_rect);
            });

        actions
    }

    fn draw_chapter_bars(
        &self,
        ui: &mut Ui,
        snap: &IntroHudSnapshot,
        actions: &mut Vec<IntroHudAction>,
    ) {
        let count = INTRO_CHAPTERS.len();
        let gap = 6.0;
        let avail_w = ui.available_width();
        let seg_w = ((avail_w - gap * (count as f32 - 1.0)) / count as f32).max(24.0);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for ch in INTRO_CHAPTERS {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(seg_w, 12.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let painter = ui.painter();

                let track_h = if resp.hovered() { 5.0 } else { 3.5 };
                let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), track_h));
                let radius = CornerRadius::same(2);

                painter.rect_filled(track, radius, theme::rgba_premul(255, 255, 255, 34));

                let fill_frac = if snap.finished || ch.index < snap.chapter_index {
                    1.0
                } else if ch.index == snap.chapter_index {
                    snap.chapter_progress.clamp(0.0, 1.0)
                } else {
                    0.0
                };

                if fill_frac > 0.001 {
                    let [r, g, b] = ch.accent_rgb;
                    let fill_col = if !snap.finished && ch.index == snap.chapter_index {
                        Color32::from_rgb(r, g, b)
                    } else {
                        theme::rgba_premul(r, g, b, 190)
                    };
                    let fill_w = (track.width() * fill_frac).max(track_h);
                    let fill_rect =
                        Rect::from_min_size(track.min, Vec2::new(fill_w.min(track.width()), track_h));
                    painter.rect_filled(fill_rect, radius, fill_col);

                    // Bright leading spark dot on the actively advancing segment.
                    if !snap.finished && ch.index == snap.chapter_index && fill_frac < 0.99 {
                        let tip = Pos2::new(fill_rect.right(), track.center().y);
                        painter.circle_filled(tip, 3.2, Color32::WHITE);
                    }
                }

                if resp
                    .on_hover_text(format!("{} — {}", ch.badge, ch.title))
                    .clicked()
                {
                    actions.push(IntroHudAction::SeekChapter(ch.index));
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_playing_row(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        snap: &IntroHudSnapshot,
        store: &mut AssetStore,
        accent: Color32,
        accent_soft: Color32,
        accent_border: Color32,
        actions: &mut Vec<IntroHudAction>,
    ) {
        let avail_w = ui.available_width();
        let compact = avail_w < 520.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;

            // Live pointer thumbnail badge.
            let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(badge_rect, CornerRadius::same(12), accent_soft);
            painter.rect_stroke(
                badge_rect,
                CornerRadius::same(12),
                Stroke::new(1.1_f32, accent_border),
                StrokeKind::Inside,
            );
            self.paint_pointer_badge(ctx, painter, store, &snap.active_style_id, badge_rect.shrink(5.0));

            // Center editorial title + chapter pill + subtitle.
            let controls_w = if compact { 132.0 } else { 154.0 };
            let text_w = (avail_w - 46.0 - controls_w - 24.0).max(120.0);
            ui.vertical(|ui| {
                ui.set_max_width(text_w);
                ui.spacing_mut().item_spacing.y = 3.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Glowing chapter badge pill.
                    Frame::NONE
                        .fill(accent_soft)
                        .corner_radius(CornerRadius::same(6))
                        .stroke(Stroke::new(0.8_f32, accent_border))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(snap.chapter.badge)
                                    .size(9.5)
                                    .strong()
                                    .color(accent),
                            );
                        });

                    if !compact {
                        Frame::NONE
                            .fill(theme::rgba_premul(255, 255, 255, 16))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&snap.live_chip)
                                        .size(9.5)
                                        .color(theme::TEXT_SECONDARY),
                                );
                            });
                    }

                    ui.label(
                        RichText::new(format!(
                            "{:.1}s / {:.0}s",
                            snap.elapsed, snap.total_duration
                        ))
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                    );
                });

                let title_font = FontId::proportional(15.0);
                let title_fit =
                    theme::truncate_text_to_width(ui.painter(), snap.chapter.title, &title_font, text_w);
                ui.label(
                    RichText::new(title_fit)
                        .size(15.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );

                let sub_font = FontId::proportional(11.8);
                let sub_fit = theme::truncate_text_to_width(
                    ui.painter(),
                    snap.chapter.subtitle,
                    &sub_font,
                    text_w,
                );
                ui.label(
                    RichText::new(sub_fit)
                        .size(11.8)
                        .color(theme::TEXT_SECONDARY),
                );
            });

            // Right playback controls (Pause/Play, Sound, Skip).
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if self.draw_pill_button(ui, "Skip", Some("Esc"), false).clicked() {
                    actions.push(IntroHudAction::Skip);
                }
                if self
                    .draw_icon_button(ui, IconKind::Sound(!snap.muted), if snap.muted { "Unmute (M)" } else { "Mute (M)" })
                    .clicked()
                {
                    actions.push(IntroHudAction::ToggleMute);
                }
                if self
                    .draw_icon_button(
                        ui,
                        if snap.paused { IconKind::Play } else { IconKind::Pause },
                        if snap.paused { "Resume (Space)" } else { "Pause (Space)" },
                    )
                    .clicked()
                {
                    actions.push(IntroHudAction::TogglePause);
                }
            });
        });
    }

    fn draw_finale_cta_buttons(
        &self,
        ui: &mut Ui,
        has_permission: bool,
        actions: &mut Vec<IntroHudAction>,
    ) {
        ui.spacing_mut().item_spacing.x = 6.0;
        if self
            .draw_icon_button(ui, IconKind::Close, "Close (Esc)")
            .clicked()
        {
            actions.push(IntroHudAction::Skip);
        }
        if self
            .draw_pill_button(ui, "Guide", None, false)
            .on_hover_text("Open interactive step-by-step tutorial & cheat sheet")
            .clicked()
        {
            actions.push(IntroHudAction::OpenGuide);
        }
        if self
            .draw_icon_button(ui, IconKind::Replay, "Replay showcase (R)")
            .clicked()
        {
            actions.push(IntroHudAction::Replay);
        }
        if !has_permission && self.draw_amber_button(ui, "Grant Permission").clicked() {
            actions.push(IntroHudAction::RequestPermission);
        }
        if self
            .draw_pill_button(ui, "Start Pointing", None, true)
            .on_hover_text("Activate Tappy overlay right now (Enter)")
            .clicked()
        {
            actions.push(IntroHudAction::StartPointing);
        }
    }

    fn draw_finale_row(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        prefs: &Preferences,
        store: &mut AssetStore,
        has_permission: bool,
        actions: &mut Vec<IntroHudAction>,
    ) {
        let avail_w = ui.available_width();
        let compact = avail_w < 540.0;

        if compact {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
                    ui.painter()
                        .rect_filled(badge_rect, CornerRadius::same(10), theme::ACCENT_SOFT);
                    ui.painter().rect_stroke(
                        badge_rect,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                        StrokeKind::Inside,
                    );
                    self.paint_pointer_badge(
                        ctx,
                        ui.painter(),
                        store,
                        "lavender",
                        badge_rect.shrink(4.0),
                    );
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Meet Tappy — Ready to Present")
                                .size(14.5)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Press {} anytime or click the tray icon",
                                prefs.toggle_shortcut.display()
                            ))
                            .size(11.5)
                            .color(theme::TEXT_SECONDARY),
                        );
                    });
                });
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.draw_finale_cta_buttons(ui, has_permission, actions);
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(46.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(badge_rect, CornerRadius::same(12), theme::ACCENT_SOFT);
                painter.rect_stroke(
                    badge_rect,
                    CornerRadius::same(12),
                    Stroke::new(1.1_f32, theme::ACCENT_BORDER),
                    StrokeKind::Inside,
                );
                self.paint_pointer_badge(ctx, painter, store, "lavender", badge_rect.shrink(5.0));

                let cta_reserve = if has_permission { 286.0 } else { 422.0 };
                let text_w = (avail_w - 46.0 - cta_reserve - 24.0).max(120.0);
                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(
                        RichText::new("Meet Tappy")
                            .size(16.0)
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    let hint = format!(
                        "Toggle anytime with {} or your tray icon",
                        prefs.toggle_shortcut.display()
                    );
                    let fitted = theme::truncate_text_to_width(
                        ui.painter(),
                        &hint,
                        &FontId::proportional(12.0),
                        text_w,
                    );
                    ui.label(RichText::new(fitted).size(12.0).color(theme::TEXT_SECONDARY));
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    self.draw_finale_cta_buttons(ui, has_permission, actions);
                });
            });
        }
    }

    fn paint_pointer_badge(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        store: &mut AssetStore,
        style_id: &str,
        rect: Rect,
    ) {
        if style_id == "laser" {
            let c = rect.center();
            let r = rect.width().min(rect.height()) * 0.38;
            painter.circle_filled(c, r, theme::rgba_premul(255, 48, 36, 70));
            painter.circle_filled(c, r * 0.56, Color32::from_rgb(255, 52, 40));
            painter.circle_filled(c, r * 0.24, Color32::WHITE);
            return;
        }
        if let Some(tex) = self.thumbs.get_or_load(ctx, store, style_id) {
            let sz = tex.size_vec2();
            if sz.x > 0.0 && sz.y > 0.0 {
                let scale = (rect.width() / sz.x).min(rect.height() / sz.y);
                let draw_sz = sz * scale;
                let dst = Rect::from_center_size(rect.center(), draw_sz);
                painter.image(
                    tex.id(),
                    dst,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        }
    }

    fn draw_pill_button(
        &self,
        ui: &mut Ui,
        label: &str,
        hint: Option<&str>,
        primary: bool,
    ) -> egui::Response {
        let font = FontId::proportional(12.5);
        let hint_font = FontId::proportional(10.0);
        let text_w = ui
            .painter()
            .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x;
        let hint_w = hint
            .map(|h| {
                ui.painter()
                    .layout_no_wrap(h.to_string(), hint_font.clone(), theme::TEXT_MUTED)
                    .size()
                    .x
                    + 8.0
            })
            .unwrap_or(0.0);
        let w = (text_w + hint_w + 22.0).max(56.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();

        let (bg, border, fg) = if primary {
            let bg = if resp.is_pointer_button_down_on() {
                theme::ACCENT_FILL_ACTIVE
            } else if resp.hovered() {
                theme::ACCENT_FILL_HOVER
            } else {
                theme::ACCENT_FILL
            };
            (bg, theme::ACCENT_BRIGHT, Color32::WHITE)
        } else {
            let bg = if resp.is_pointer_button_down_on() {
                theme::GLASS_ACTIVE_FILL
            } else if resp.hovered() {
                theme::GLASS_HOVER_FILL
            } else {
                theme::rgba_premul(255, 255, 255, 14)
            };
            (bg, theme::BORDER_CARD, theme::TEXT_PRIMARY)
        };

        painter.rect_filled(rect, CornerRadius::same(10), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );

        if let Some(h) = hint {
            let start_x = rect.left() + 11.0;
            painter.text(
                Pos2::new(start_x, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                font,
                fg,
            );
            painter.text(
                Pos2::new(rect.right() - 10.0, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                h,
                hint_font,
                theme::TEXT_MUTED,
            );
        } else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, label, font, fg);
        }
        resp
    }

    fn draw_amber_button(&self, ui: &mut Ui, label: &str) -> egui::Response {
        let font = FontId::proportional(12.0);
        let text_w = ui
            .painter()
            .layout_no_wrap(label.to_string(), font.clone(), theme::DARK_ON_BRIGHT)
            .size()
            .x;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(text_w + 20.0, 32.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let bg = if resp.is_pointer_button_down_on() {
            theme::WARNING_ACTIVE
        } else if resp.hovered() {
            theme::WARNING_HOVER
        } else {
            theme::WARNING
        };
        ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            theme::DARK_ON_BRIGHT,
        );
        resp
    }

    fn draw_icon_button(&self, ui: &mut Ui, icon: IconKind, tooltip: &str) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip);
        let painter = ui.painter();

        let bg = if resp.is_pointer_button_down_on() {
            theme::GLASS_ACTIVE_FILL
        } else if resp.hovered() {
            theme::GLASS_HOVER_FILL
        } else {
            theme::rgba_premul(255, 255, 255, 12)
        };
        painter.rect_filled(rect, CornerRadius::same(10), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
            StrokeKind::Inside,
        );

        let fg = if resp.hovered() {
            theme::TEXT_PRIMARY
        } else {
            theme::TEXT_SECONDARY
        };
        paint_hud_icon(painter, rect.center(), icon, fg);
        resp
    }
}

#[derive(Debug, Clone, Copy)]
enum IconKind {
    Pause,
    Play,
    Sound(bool),
    Replay,
    Close,
}

fn paint_hud_icon(painter: &egui::Painter, c: Pos2, kind: IconKind, col: Color32) {
    let st = Stroke::new(1.6_f32, col);
    match kind {
        IconKind::Pause => {
            let b1 = Rect::from_center_size(Pos2::new(c.x - 3.0, c.y), Vec2::new(2.4, 10.5));
            let b2 = Rect::from_center_size(Pos2::new(c.x + 3.0, c.y), Vec2::new(2.4, 10.5));
            painter.rect_filled(b1, CornerRadius::same(1), col);
            painter.rect_filled(b2, CornerRadius::same(1), col);
        }
        IconKind::Play => {
            let pts = vec![
                Pos2::new(c.x - 3.5, c.y - 5.2),
                Pos2::new(c.x + 5.2, c.y),
                Pos2::new(c.x - 3.5, c.y + 5.2),
            ];
            painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        IconKind::Sound(on) => {
            let body = vec![
                Pos2::new(c.x - 6.0, c.y - 2.4),
                Pos2::new(c.x - 2.6, c.y - 2.4),
                Pos2::new(c.x + 0.8, c.y - 5.4),
                Pos2::new(c.x + 0.8, c.y + 5.4),
                Pos2::new(c.x - 2.6, c.y + 2.4),
                Pos2::new(c.x - 6.0, c.y + 2.4),
            ];
            painter.add(Shape::convex_polygon(body, col, Stroke::NONE));
            if on {
                painter.line_segment(
                    [Pos2::new(c.x + 3.4, c.y - 2.6), Pos2::new(c.x + 3.4, c.y + 2.6)],
                    st,
                );
                painter.line_segment(
                    [Pos2::new(c.x + 6.0, c.y - 4.5), Pos2::new(c.x + 6.0, c.y + 4.5)],
                    st,
                );
            } else {
                let xst = Stroke::new(1.5_f32, theme::DANGER);
                painter.line_segment(
                    [Pos2::new(c.x + 2.6, c.y - 2.8), Pos2::new(c.x + 6.8, c.y + 2.8)],
                    xst,
                );
                painter.line_segment(
                    [Pos2::new(c.x + 6.8, c.y - 2.8), Pos2::new(c.x + 2.6, c.y + 2.8)],
                    xst,
                );
            }
        }
        IconKind::Replay => {
            // Circular arrow arc painted with smooth polyline segments.
            let r = 5.4;
            let steps = 14;
            let mut pts = Vec::with_capacity(steps + 1);
            let start_a = -0.35_f32;
            let end_a = 4.55_f32;
            for i in 0..=steps {
                let a = start_a + (end_a - start_a) * (i as f32 / steps as f32);
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(Shape::line(pts, st));
            // Arrowhead at top-right pointing counter-clockwise.
            let tip = Pos2::new(c.x + start_a.cos() * r, c.y + start_a.sin() * r);
            painter.line_segment(
                [tip, Pos2::new(tip.x - 3.6, tip.y - 1.2)],
                st,
            );
            painter.line_segment(
                [tip, Pos2::new(tip.x + 0.6, tip.y - 3.8)],
                st,
            );
        }
        IconKind::Close => {
            let d = 4.4;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                st,
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                st,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intro::IntroShowcase;
    use std::time::Instant;

    #[test]
    fn hud_renders_playing_and_finale_states_with_interactive_rect() {
        let now = Instant::now();
        let intro = IntroShowcase::new(1440.0, 900.0, false, now);
        let snap = intro.hud_snapshot();
        let prefs = Preferences::default();
        let mut store = AssetStore::new();
        let mut hud = IntroHudUi::new();
        let ctx = egui::Context::default();

        for &(finished, has_perm, viewport_w) in &[
            (false, true, 1440.0_f32),
            (false, true, 460.0_f32),
            (true, true, 1440.0_f32),
            (true, false, 1440.0_f32),
            (true, false, 460.0_f32),
        ] {
            let mut s = snap.clone();
            s.finished = finished;
            let sz = hud.desired_size_for_viewport(&s, has_perm, viewport_w);
            assert!(sz[0] >= 360.0 && sz[1] >= 120.0);

            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(sz[0], sz[1]))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                let _ = hud.draw(ctx, &s, &prefs, &mut store, has_perm);
            });
            assert_eq!(hud.interactive_rects.len(), 1);
            let card = hud.interactive_rects[0];
            assert!(card.width() > 300.0);
            assert!(
                card.right() <= sz[0] + 0.5,
                "Intro HUD clipped horizontally (finished={finished}, perm={has_perm}, vw={viewport_w}): card.right={} > {}",
                card.right(),
                sz[0]
            );
            assert!(
                card.bottom() <= sz[1] + 0.5,
                "Intro HUD clipped vertically (finished={finished}, perm={has_perm}, vw={viewport_w}): card.bottom={} > {}",
                card.bottom(),
                sz[1]
            );
        }
    }
}
