use crate::pointer_style::{AssetStore, StyleKind};
use crate::preferences::{
    default_quick_phrases, InkChoice, InteractKey, Preferences, Shortcut, TapSoundChoice,
    MAX_PINNED, POINTER_SIZE_MAX, POINTER_SIZE_MIN, SPOTLIGHT_DIM_MAX, SPOTLIGHT_DIM_MIN,
    SPOTLIGHT_RADIUS_MAX, SPOTLIGHT_RADIUS_MIN,
};
use crate::ui::theme::{self, NavIcon};
use crate::ui::tutorial::{TutorialAction, TutorialState};
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_QUICK_PHRASES: usize = 24;
const MAX_QUICK_PHRASE_LEN: usize = 64;
const MAX_CUSTOM_HAND_NAME_LEN: usize = 40;
const FADE_SECONDS_MIN: f64 = 0.5;
const FADE_SECONDS_MAX: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PointerFilter {
    All,
    Pinned,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Tutorial,
    General,
    Presentation,
    Pointers,
    Appearance,
    Drawing,
    Sound,
    About,
}

impl SettingsSection {
    const ALL: &'static [Self] = &[
        Self::Tutorial,
        Self::General,
        Self::Presentation,
        Self::Pointers,
        Self::Appearance,
        Self::Drawing,
        Self::Sound,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::Tutorial => "Tutorial",
            Self::General => "General",
            Self::Presentation => "Presentation",
            Self::Pointers => "Pointers",
            Self::Appearance => "Appearance",
            Self::Drawing => "Drawing",
            Self::Sound => "Sound",
            Self::About => "About",
        }
    }

    fn nav_icon(self) -> Option<NavIcon> {
        match self {
            Self::Tutorial => Some(NavIcon::Tutorial),
            Self::General => Some(NavIcon::General),
            Self::Presentation => None,
            Self::Pointers => Some(NavIcon::Pointers),
            Self::Appearance => Some(NavIcon::Appearance),
            Self::Drawing => Some(NavIcon::Drawing),
            Self::Sound => Some(NavIcon::Sound),
            Self::About => Some(NavIcon::About),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SettingsAction {
    PreferencesChanged,
    PreviewSound(TapSoundChoice),
    SelectStyle(String),
    ImportCustomHand { path: PathBuf, name: String },
    RemoveCustomHand(String),
    RequestPermission,
    StartPointing,
    MarkTutorialSeen,
    ResetAll,
}

pub struct SettingsUi {
    section: SettingsSection,
    tutorial: TutorialState,
    thumbs: ThumbCache,
    custom_name: String,
    pointer_search: String,
    pointer_filter: PointerFilter,
    new_phrase: String,
    phrase_error: Option<String>,
    confirm_reset: bool,
    copied_cli_at: Option<Instant>,
    theme_applied: bool,
    pub status_message: Option<String>,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsUi {
    pub fn new() -> Self {
        Self {
            section: SettingsSection::General,
            tutorial: TutorialState::new(),
            thumbs: ThumbCache::new(),
            custom_name: String::new(),
            pointer_search: String::new(),
            pointer_filter: PointerFilter::All,
            new_phrase: String::new(),
            phrase_error: None,
            confirm_reset: false,
            copied_cli_at: None,
            theme_applied: false,
            status_message: None,
        }
    }

    pub fn open_section(&mut self, section: SettingsSection) {
        self.section = section;
        if section == SettingsSection::Tutorial {
            self.tutorial.reset_to_start();
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        prefs: &mut Preferences,
        store: &mut AssetStore,
        has_permission: bool,
    ) -> Vec<SettingsAction> {
        if !self.theme_applied {
            theme::configure_context(ctx);
            self.theme_applied = true;
        }

        let mut actions = Vec::new();

        self.draw_sidebar(ctx, prefs, store);

        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(theme::BG_CANVAS)
                    .inner_margin(Margin {
                        left: 28,
                        right: 28,
                        top: 24,
                        bottom: 24,
                    }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.section {
                            SettingsSection::Tutorial => {
                                let t_actions = self.tutorial.draw(
                                    ctx,
                                    ui,
                                    prefs,
                                    store,
                                    &mut self.thumbs,
                                    has_permission,
                                );
                                for ta in t_actions {
                                    match ta {
                                        TutorialAction::RequestPermission => {
                                            actions.push(SettingsAction::RequestPermission);
                                        }
                                        TutorialAction::StartPointing => {
                                            actions.push(SettingsAction::StartPointing);
                                        }
                                        TutorialAction::JumpToPointers => {
                                            self.section = SettingsSection::Pointers;
                                        }
                                        TutorialAction::JumpToPresentation => {
                                            self.section = SettingsSection::Presentation;
                                        }
                                        TutorialAction::MarkSeen => {
                                            actions.push(SettingsAction::MarkTutorialSeen);
                                        }
                                    }
                                }
                            }
                            SettingsSection::General => {
                                self.draw_general(ui, prefs, has_permission, &mut actions);
                            }
                            SettingsSection::Presentation => {
                                self.draw_presentation(ui, prefs, &mut actions);
                            }
                            SettingsSection::Pointers => {
                                self.draw_pointers(ctx, ui, prefs, store, &mut actions);
                            }
                            SettingsSection::Appearance => {
                                self.draw_appearance(ctx, ui, prefs, store, &mut actions);
                            }
                            SettingsSection::Drawing => {
                                self.draw_drawing(ui, prefs, store, &mut actions);
                            }
                            SettingsSection::Sound => {
                                self.draw_sound(ui, prefs, &mut actions);
                            }
                            SettingsSection::About => {
                                self.draw_about(ctx, ui, prefs, store);
                            }
                        }
                        ui.add_space(12.0);
                    });
            });

        actions
    }

    fn draw_sidebar(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        store: &mut AssetStore,
    ) {
        egui::SidePanel::left("settings_sidebar")
            .resizable(false)
            .exact_width(206.0)
            .frame(
                Frame::NONE
                    .fill(theme::BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(12, 16)),
            )
            .show(ctx, |ui| {
                // Draw subtle 1px right border along the sidebar edge.
                let panel_rect = ui.max_rect().expand2(Vec2::new(12.0, 16.0));
                ui.painter().line_segment(
                    [
                        Pos2::new(panel_rect.right(), panel_rect.top()),
                        Pos2::new(panel_rect.right(), panel_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                );

                // Brand header with live preview of the active pointer.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter().rect_filled(
                        badge_rect,
                        CornerRadius::same(10),
                        Color32::from_rgba_unmultiplied(139, 92, 246, 36),
                    );
                    ui.painter().rect_stroke(
                        badge_rect,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 70)),
                        StrokeKind::Inside,
                    );
                    self.paint_style_thumb(ctx, ui.painter(), store, &prefs.selected_style, badge_rect.shrink(4.0));

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("TinyTypeHand")
                                .size(14.5)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    });
                });

                ui.add_space(16.0);

                // Navigation items.
                for &sec in SettingsSection::ALL {
                    let selected = self.section == sec;
                    let width = ui.available_width();
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());

                    if selected {
                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(8), theme::ACCENT_SOFT);
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 65)),
                            StrokeKind::Inside,
                        );
                        // Crisp left accent bar.
                        let bar = Rect::from_min_size(
                            Pos2::new(rect.left() + 3.0, rect.top() + 8.0),
                            Vec2::new(3.0, rect.height() - 16.0),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(2), theme::ACCENT_BRIGHT);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(8),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                        );
                    }

                    let icon_color = if selected {
                        theme::ACCENT_BRIGHT
                    } else if resp.hovered() {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    };
                    let text_color = if selected || resp.hovered() {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    };

                    let icon_center = Pos2::new(rect.left() + 21.0, rect.center().y);
                    if let Some(nav_icon) = sec.nav_icon() {
                        theme::paint_nav_icon(ui.painter(), icon_center, nav_icon, icon_color);
                    } else {
                        // Presentation easel / spotlight icon.
                        let s = Stroke::new(1.45_f32, icon_color);
                        let board = Rect::from_center_size(
                            icon_center + Vec2::new(0.0, -1.2),
                            Vec2::new(12.0, 8.5),
                        );
                        ui.painter()
                            .rect_stroke(board, CornerRadius::same(2), s, StrokeKind::Inside);
                        ui.painter().line_segment(
                            [
                                icon_center + Vec2::new(-3.2, 3.2),
                                icon_center + Vec2::new(-4.8, 6.5),
                            ],
                            s,
                        );
                        ui.painter().line_segment(
                            [
                                icon_center + Vec2::new(3.2, 3.2),
                                icon_center + Vec2::new(4.8, 6.5),
                            ],
                            s,
                        );
                        ui.painter().circle_filled(
                            icon_center + Vec2::new(0.0, -1.2),
                            1.8,
                            icon_color,
                        );
                    }

                    ui.painter().text(
                        Pos2::new(rect.left() + 38.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        sec.title(),
                        FontId::proportional(13.5),
                        text_color,
                    );

                    if resp.clicked() {
                        self.section = sec;
                        self.confirm_reset = false;
                    }
                    ui.add_space(2.0);
                }

                // Bottom active-pointer status summary.
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    let active_title = store
                        .resolve_style(&prefs.selected_style)
                        .map(|d| d.title)
                        .unwrap_or_else(|| prefs.selected_style.clone());
                    Frame::NONE
                        .fill(theme::BG_CARD)
                        .corner_radius(CornerRadius::same(10))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("ACTIVE POINTER")
                                    .size(9.5)
                                    .strong()
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(active_title)
                                    .size(12.5)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{}/{} pinned to toolbar",
                                    prefs.pinned_styles.len(),
                                    MAX_PINNED
                                ))
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                            );
                        });
                });
            });
    }

    fn draw_general(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        has_permission: bool,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "General",
            "Global shortcuts, click-through behavior, and system permissions.",
        );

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
                                RichText::new("Accessibility permission required")
                                    .size(13.5)
                                    .strong()
                                    .color(theme::WARNING),
                            );
                            ui.label(
                                RichText::new(
                                    "Needed to intercept clicks, draw on screen, and type.",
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
                                actions.push(SettingsAction::RequestPermission);
                            }
                        });
                    });
                });
            ui.add_space(16.0);
        }

        theme::card_label(ui, "Keyboard Shortcuts");
        let shortcut_warnings = validate_shortcuts(&prefs.toggle_shortcut, &prefs.clear_shortcut);
        if !shortcut_warnings.is_empty() {
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(255, 159, 10, 22))
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 159, 10, 95),
                ))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    for w in &shortcut_warnings {
                        ui.label(RichText::new(w).size(12.0).color(theme::WARNING));
                    }
                });
            ui.add_space(8.0);
        }
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Toggle pointer overlay",
                Some("Show or hide the hand pointer from anywhere"),
                |ui| theme::keycap_combo(ui, &prefs.toggle_shortcut.display()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Clear drawings",
                Some("Erase all ink strokes and typewriter strips"),
                |ui| theme::keycap_combo(ui, &prefs.clear_shortcut.display()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Clear & exit overlay",
                Some("Dismiss the overlay and clear the screen"),
                |ui| theme::keycap_combo(ui, "Esc"),
            );
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Click-Through & Interact");
        theme::card(ui, |ui| {
            theme::setting_row_wide(
                ui,
                "Hold to click through",
                Some("Pass clicks directly to apps underneath while held"),
                520.0,
                |ui| {
                    let items: Vec<(InteractKey, &str)> = InteractKey::ALL
                        .iter()
                        .map(|&k| (k, k.title()))
                        .collect();
                    if theme::segmented_control(ui, &mut prefs.interact_key, &items) {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Keep hand visible while clicking through",
                Some("Stay on screen instead of hiding the hand during click-through"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.interact_keeps_hand).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Double-tap Shift to toggle click-through",
                Some("Quickly switch between tapping and interacting with windows"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.double_shift_click_through).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Maintenance");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Reset all settings",
                Some("Restore default pointer, ink, sound, and behavior preferences"),
                |ui| {
                    if self.confirm_reset {
                        if theme::danger_button(ui, "Confirm Reset").clicked() {
                            self.confirm_reset = false;
                            actions.push(SettingsAction::ResetAll);
                        }
                        if theme::secondary_button(ui, "Cancel").clicked() {
                            self.confirm_reset = false;
                        }
                    } else if theme::danger_button(ui, "Reset Defaults…").clicked() {
                        self.confirm_reset = true;
                    }
                },
            );
        });
    }

    fn draw_presentation(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "Presentation",
            "Pin annotations, tune cursor spotlight, manage quick phrases, and view shortcuts.",
        );

        theme::card_label(ui, "Annotation Persistence");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Hold drawings & typed text by default",
                Some("Keep strokes and mechanical typewriter strips pinned until manually cleared"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.hold_annotations).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Keep drawings & typed text when hiding overlay",
                Some("Preserve your annotations when toggling the pointer overlay off and back on"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.keep_annotations_on_hide).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Highlighter mode by default",
                Some("Draw wide translucent highlighter strokes instead of solid ink"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.highlighter_mode).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Cursor Spotlight");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Enable cursor spotlight by default",
                Some("Dim the rest of the screen around the cursor for laser-focused presentations"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.spotlight_enabled).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            let slider_w = (ui.available_width() * 0.34).clamp(130.0, 175.0);
            theme::setting_row_wide(
                ui,
                "Spotlight radius",
                Some("Size of the illuminated focus circle around your pointer"),
                460.0,
                |ui| {
                    Frame::NONE
                        .fill(theme::BG_SURFACE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{:.0} px", prefs.spotlight_radius))
                                    .monospace()
                                    .size(12.0)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });
                    ui.add_space(6.0);
                    if theme::styled_slider(
                        ui,
                        &mut prefs.spotlight_radius,
                        SPOTLIGHT_RADIUS_MIN..=SPOTLIGHT_RADIUS_MAX,
                        slider_w,
                    )
                    .changed()
                    {
                        prefs.spotlight_radius = clamp_spotlight_radius(prefs.spotlight_radius);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row_wide(
                ui,
                "Dim opacity",
                Some("How dark the surrounding screen becomes outside the spotlight"),
                460.0,
                |ui| {
                    Frame::NONE
                        .fill(theme::BG_SURFACE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{:.0}%",
                                    prefs.spotlight_dim_opacity * 100.0
                                ))
                                .monospace()
                                .size(12.0)
                                .color(theme::TEXT_PRIMARY),
                            );
                        });
                    ui.add_space(6.0);
                    if theme::styled_slider(
                        ui,
                        &mut prefs.spotlight_dim_opacity,
                        SPOTLIGHT_DIM_MIN..=SPOTLIGHT_DIM_MAX,
                        slider_w,
                    )
                    .changed()
                    {
                        prefs.spotlight_dim_opacity =
                            clamp_spotlight_dim(prefs.spotlight_dim_opacity);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });

        ui.add_space(18.0);
        theme::card_label(
            ui,
            &format!(
                "Quick Phrases ({}/{MAX_QUICK_PHRASES})  —  One-click live typewriter stamps",
                prefs.quick_phrases.len()
            ),
        );
        theme::card(ui, |ui| {
            let input_w = (ui.available_width() - 210.0).clamp(130.0, 260.0);
            ui.horizontal(|ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.new_phrase)
                        .hint_text("Add a quick phrase (e.g. KEY TAKEAWAY)…")
                        .desired_width(input_w)
                        .char_limit(MAX_QUICK_PHRASE_LEN)
                        .margin(Margin::symmetric(10, 6)),
                );
                if edit.changed() {
                    self.phrase_error = None;
                }
                let enter_pressed =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                let add_clicked = theme::accent_button(ui, "+ Add").clicked();
                if add_clicked || enter_pressed {
                    match validate_new_phrase(&self.new_phrase, &prefs.quick_phrases) {
                        Ok(phrase) => {
                            prefs.quick_phrases.push(phrase);
                            self.new_phrase.clear();
                            self.phrase_error = None;
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                        Err(err) => {
                            self.phrase_error = Some(err.to_string());
                        }
                    }
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::secondary_button(ui, "Restore Defaults").clicked() {
                        prefs.quick_phrases = default_quick_phrases();
                        self.phrase_error = None;
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                });
            });

            if let Some(ref err) = self.phrase_error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(11.5).color(theme::WARNING));
            }

            ui.add_space(10.0);

            if prefs.quick_phrases.is_empty() {
                ui.label(
                    RichText::new("No quick phrases configured yet.")
                        .size(12.5)
                        .color(theme::TEXT_MUTED),
                );
            } else {
                let mut remove_idx: Option<usize> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for (idx, phrase) in prefs.quick_phrases.iter().enumerate() {
                        Frame::NONE
                            .fill(theme::BG_SURFACE)
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
                            .inner_margin(Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(
                                        RichText::new(phrase)
                                            .size(12.5)
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    let del = ui.add(
                                        egui::Button::new(
                                            RichText::new("×")
                                                .size(13.0)
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .frame(false),
                                    );
                                    if del.on_hover_text("Remove phrase").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                    }
                });
                if let Some(idx) = remove_idx {
                    prefs.quick_phrases.remove(idx);
                    actions.push(SettingsAction::PreferencesChanged);
                }
            }
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Presentation Shortcuts Cheat Sheet");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Undo last stroke or typed strip",
                Some("Step backward through your live annotations"),
                |ui| theme::keycap_combo(ui, theme::undo_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Redo",
                Some("Restore the most recently undone annotation"),
                |ui| theme::keycap_combo(ui, theme::redo_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Save current board",
                Some("Snapshot all visible ink strokes and typed text for later recall"),
                |ui| theme::keycap_combo(ui, theme::save_board_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Draw arrow",
                Some("Hold while dragging to attach an arrowhead to your stroke"),
                |ui| theme::keycap_combo(ui, theme::arrow_drag_shortcut()),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Erase individual stroke or text",
                Some("Right-click directly on any ink stroke or typed strip to remove it"),
                |ui| theme::keycap_combo(ui, "Right Click"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Arm live mechanical typewriter",
                Some("Right-click empty space to drop a typing strip, then type and press Enter"),
                |ui| theme::keycap_combo(ui, "Right Click"),
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Pin typed label permanently",
                Some("Keep the active typewriter strip pinned on screen without auto-fading"),
                |ui| theme::keycap_combo(ui, theme::pin_label_shortcut()),
            );
        });
    }

    fn draw_pointers(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        store: &mut AssetStore,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Pointers")
                        .size(22.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!(
                        "Pick your active pointer or star up to {MAX_PINNED} favorites for the floating toolbar."
                    ))
                    .size(13.0)
                    .color(theme::TEXT_SECONDARY),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                Frame::NONE
                    .fill(theme::ACCENT_SOFT)
                    .corner_radius(CornerRadius::same(12))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(167, 139, 250, 75),
                    ))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}/{} pinned",
                                prefs.pinned_styles.len(),
                                MAX_PINNED
                            ))
                            .size(12.0)
                            .strong()
                            .color(theme::ACCENT_BRIGHT),
                        );
                    });
            });
        });
        ui.add_space(14.0);

        if let Some(msg) = self.status_message.clone() {
            let is_err = is_warning_status(&msg);
            let accent = if is_err { theme::WARNING } else { theme::SUCCESS };
            Frame::NONE
                .fill(Color32::from_rgba_unmultiplied(
                    accent.r(),
                    accent.g(),
                    accent.b(),
                    26,
                ))
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 90),
                ))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&msg).size(12.5).color(accent));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×").size(14.0).color(theme::TEXT_SECONDARY),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                self.status_message = None;
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }

        // Responsive Search, Filter & Custom PNG Import Bar.
        theme::card(ui, |ui| {
            let avail = ui.available_width();
            // Row 1: search + category filter.
            ui.horizontal(|ui| {
                let search_w = (avail - 230.0).clamp(115.0, 220.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.pointer_search)
                        .hint_text("Search pointers…")
                        .desired_width(search_w)
                        .margin(Margin::symmetric(10, 6)),
                );
                if !self.pointer_search.is_empty() && theme::secondary_button(ui, "Clear").clicked()
                {
                    self.pointer_search.clear();
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::segmented_control(
                        ui,
                        &mut self.pointer_filter,
                        &[
                            (PointerFilter::All, "All"),
                            (PointerFilter::Pinned, "Pinned"),
                            (PointerFilter::Custom, "Custom"),
                        ],
                    );
                });
            });

            theme::card_divider(ui);

            // Row 2: custom PNG/WebP hand importer.
            ui.horizontal(|ui| {
                let name_w = (avail - 160.0).clamp(130.0, 220.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom_name)
                        .hint_text("Custom hand name (optional)")
                        .desired_width(name_w)
                        .char_limit(MAX_CUSTOM_HAND_NAME_LEN)
                        .margin(Margin::symmetric(10, 6)),
                );
                if avail >= 520.0 {
                    ui.label(
                        RichText::new("Transparent PNG/WebP on a stick")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::accent_button(ui, "+ Import PNG…")
                        .on_hover_text("Import a transparent PNG or WebP hand on a stick")
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "webp"])
                            .pick_file()
                        {
                            let clean_name = sanitize_custom_hand_name(&self.custom_name);
                            actions.push(SettingsAction::ImportCustomHand {
                                path,
                                name: clean_name,
                            });
                            self.custom_name.clear();
                        }
                    }
                });
            });
        });

        ui.add_space(12.0);

        let all_styles = store.all_styles();
        let total_count = all_styles.len();
        let query = self.pointer_search.trim().to_lowercase();
        let styles: Vec<_> = all_styles
            .into_iter()
            .filter(|d| {
                let matches_filter = match self.pointer_filter {
                    PointerFilter::All => true,
                    PointerFilter::Pinned => prefs.pinned_styles.iter().any(|p| p == &d.id),
                    PointerFilter::Custom => d.kind == StyleKind::Custom,
                };
                let matches_query = query.is_empty()
                    || d.title.to_lowercase().contains(&query)
                    || d.id.to_lowercase().contains(&query);
                matches_filter && matches_query
            })
            .collect();

        if !query.is_empty() || self.pointer_filter != PointerFilter::All {
            ui.label(
                RichText::new(format!("Showing {} of {total_count} pointers", styles.len()))
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(6.0);
        }

        if styles.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                let msg = if self.pointer_filter == PointerFilter::Custom && query.is_empty() {
                    "No custom hands imported yet. Use \"+ Import PNG…\" above to add one."
                } else {
                    "No pointers match your filter."
                };
                ui.label(RichText::new(msg).size(13.5).color(theme::TEXT_SECONDARY));
                ui.add_space(8.0);
                if (!self.pointer_search.is_empty() || self.pointer_filter != PointerFilter::All)
                    && theme::secondary_button(ui, "Show All Pointers").clicked()
                {
                    self.pointer_search.clear();
                    self.pointer_filter = PointerFilter::All;
                }
            });
            return;
        }

        let spacing = 12.0;
        let avail_w = ui.available_width();
        let cols = ((avail_w + spacing) / (128.0 + spacing))
            .floor()
            .max(2.0) as usize;
        let card_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32).floor();
        let card_h = 132.0;

        for row in styles.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for desc in row {
                    let selected = prefs.selected_style == desc.id;
                    let pinned = prefs.pinned_styles.iter().any(|p| p == &desc.id);

                    let (rect, card_resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());

                    let pin_rect = Rect::from_min_size(
                        Pos2::new(rect.right() - 28.0, rect.top() + 6.0),
                        Vec2::splat(22.0),
                    );
                    let pin_resp = ui.interact(
                        pin_rect,
                        ui.make_persistent_id(("pin", &desc.id)),
                        Sense::click(),
                    );

                    let del_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 6.0, rect.top() + 6.0),
                        Vec2::splat(22.0),
                    );
                    let del_resp = if desc.kind == StyleKind::Custom {
                        Some(ui.interact(
                            del_rect,
                            ui.make_persistent_id(("del", &desc.id)),
                            Sense::click(),
                        ))
                    } else {
                        None
                    };

                    let hovered = card_resp.hovered()
                        || pin_resp.hovered()
                        || del_resp.as_ref().is_some_and(|r| r.hovered());

                    let bg = if selected {
                        Color32::from_rgb(42, 34, 62)
                    } else if hovered {
                        theme::BG_SURFACE
                    } else {
                        theme::BG_CARD
                    };
                    let border = if selected {
                        Stroke::new(1.5_f32, theme::ACCENT_BRIGHT)
                    } else if hovered {
                        Stroke::new(1.0_f32, theme::BORDER_STRONG)
                    } else {
                        Stroke::new(1.0_f32, theme::BORDER_CARD)
                    };

                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, CornerRadius::same(12), bg);
                    painter.rect_stroke(rect, CornerRadius::same(12), border, StrokeKind::Inside);

                    // Subtle backdrop disc behind the hand thumbnail.
                    let thumb_center = Pos2::new(rect.center().x, rect.top() + 56.0);
                    painter.circle_filled(
                        thumb_center,
                        31.0,
                        if selected {
                            Color32::from_rgba_unmultiplied(139, 92, 246, 38)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 8)
                        },
                    );

                    let thumb_rect = Rect::from_center_size(thumb_center, Vec2::splat(64.0));
                    self.paint_style_thumb(ctx, &painter, store, &desc.id, thumb_rect);

                    // Selected status dot (top-left, unless custom delete occupies it).
                    if selected && desc.kind != StyleKind::Custom {
                        painter.circle_filled(
                            Pos2::new(rect.left() + 14.0, rect.top() + 14.0),
                            4.0,
                            theme::ACCENT_BRIGHT,
                        );
                    }

                    // Pin star button (top-right).
                    if pinned || hovered {
                        if pin_resp.hovered() {
                            painter.circle_filled(
                                pin_rect.center(),
                                11.0,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 22),
                            );
                        }
                        let star_col = if pinned {
                            theme::WARNING
                        } else {
                            theme::TEXT_MUTED
                        };
                        theme::paint_star(&painter, pin_rect.center(), 6.5, pinned, star_col);
                    }

                    // Delete button for custom hands (top-left).
                    if let Some(ref dresp) = del_resp {
                        if hovered {
                            painter.circle_filled(
                                del_rect.center(),
                                10.0,
                                if dresp.hovered() {
                                    theme::DANGER_BG
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 16)
                                },
                            );
                            painter.text(
                                del_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "×",
                                FontId::proportional(13.0),
                                if dresp.hovered() {
                                    theme::DANGER
                                } else {
                                    theme::TEXT_SECONDARY
                                },
                            );
                        }
                    }

                    // Pointer title at bottom (gracefully ellipsized for long custom names).
                    let display_title = truncate_card_title(&desc.title, 16);
                    painter.text(
                        Pos2::new(rect.center().x, rect.bottom() - 20.0),
                        egui::Align2::CENTER_CENTER,
                        &display_title,
                        FontId::proportional(12.5),
                        if selected {
                            Color32::WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        },
                    );

                    // Handle clicks (priority: delete -> pin -> select).
                    let delete_clicked = del_resp
                        .map(|r| r.on_hover_text("Remove custom hand").clicked())
                        .unwrap_or(false);
                    let pin_clicked = pin_resp
                        .on_hover_text(if pinned {
                            "Unpin from toolbar"
                        } else {
                            "Pin to toolbar"
                        })
                        .clicked();
                    let card_resp = if display_title != desc.title {
                        card_resp.on_hover_text(&desc.title)
                    } else {
                        card_resp
                    };

                    if delete_clicked {
                        self.thumbs.invalidate(&desc.id);
                        actions.push(SettingsAction::RemoveCustomHand(desc.id.clone()));
                    } else if pin_clicked {
                        if pinned {
                            if prefs.pinned_styles.len() > 1 {
                                prefs.pinned_styles.retain(|p| p != &desc.id);
                                actions.push(SettingsAction::PreferencesChanged);
                            } else {
                                self.status_message =
                                    Some("Keep at least one pointer pinned to the toolbar.".into());
                            }
                        } else if prefs.pinned_styles.len() < MAX_PINNED {
                            prefs.pinned_styles.push(desc.id.clone());
                            actions.push(SettingsAction::PreferencesChanged);
                        } else {
                            self.status_message =
                                Some(format!("You can pin at most {MAX_PINNED} pointers."));
                        }
                    } else if card_resp.clicked() {
                        actions.push(SettingsAction::SelectStyle(desc.id.clone()));
                    }
                }
            });
            ui.add_space(spacing);
        }
    }

    fn draw_appearance(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        store: &mut AssetStore,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "Appearance",
            "Tune pointer size, drop shadow, and floating toolbar controls.",
        );

        // Live preview card.
        let pct = prefs.pointer_size / 0.13 * 100.0;
        let style_title = store
            .resolve_style(&prefs.selected_style)
            .map(|d| d.title)
            .unwrap_or_else(|| prefs.selected_style.clone());

        Frame::NONE
            .fill(theme::BG_INPUT)
            .corner_radius(CornerRadius::same(14))
            .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 152.0), Sense::hover());
                let painter = ui.painter();

                // Subtle dot-grid canvas background.
                let step = 18.0;
                let mut x = rect.left() + 14.0;
                while x < rect.right() - 8.0 {
                    let mut y = rect.top() + 14.0;
                    while y < rect.bottom() - 8.0 {
                        painter.circle_filled(
                            Pos2::new(x, y),
                            1.0,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                        );
                        y += step;
                    }
                    x += step;
                }

                // Scale preview smoothly with pointer_size.
                let norm = ((prefs.pointer_size - POINTER_SIZE_MIN)
                    / (POINTER_SIZE_MAX - POINTER_SIZE_MIN))
                    .clamp(0.0, 1.0);
                let preview_sz = 56.0 + norm * 56.0;
                let center = rect.center() + Vec2::new(0.0, -2.0);

                if prefs.show_shadow {
                    painter.circle_filled(
                        center + Vec2::new(4.0, preview_sz * 0.24),
                        preview_sz * 0.34,
                        Color32::from_black_alpha(95),
                    );
                }

                let thumb_rect = Rect::from_center_size(center, Vec2::splat(preview_sz));
                self.paint_style_thumb(ctx, painter, store, &prefs.selected_style, thumb_rect);

                // Top-left "LIVE PREVIEW" pill.
                painter.text(
                    Pos2::new(rect.left() + 14.0, rect.top() + 14.0),
                    egui::Align2::LEFT_TOP,
                    "LIVE PREVIEW",
                    FontId::proportional(10.0),
                    theme::TEXT_MUTED,
                );
                // Bottom-right size & style label.
                painter.text(
                    Pos2::new(rect.right() - 14.0, rect.bottom() - 12.0),
                    egui::Align2::RIGHT_BOTTOM,
                    format!("{style_title}  •  {pct:.0}%"),
                    FontId::proportional(11.5),
                    theme::TEXT_SECONDARY,
                );
            });

        ui.add_space(18.0);
        theme::card_label(ui, "Pointer");
        theme::card(ui, |ui| {
            let slider_w = (ui.available_width() * 0.36).clamp(130.0, 180.0);
            theme::setting_row_wide(
                ui,
                "Pointer size",
                Some("Adjust how large the hand or laser dot appears on screen"),
                460.0,
                |ui| {
                    Frame::NONE
                        .fill(theme::BG_SURFACE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{pct:.0}%"))
                                    .monospace()
                                    .size(12.0)
                                    .color(theme::TEXT_PRIMARY),
                            );
                        });
                    ui.add_space(6.0);
                    if theme::styled_slider(
                        ui,
                        &mut prefs.pointer_size,
                        POINTER_SIZE_MIN..=POINTER_SIZE_MAX,
                        slider_w,
                    )
                    .changed()
                    {
                        prefs.pointer_size = clamp_pointer_size(prefs.pointer_size);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Drop shadow",
                Some("Render a soft depth shadow beneath hand pointers"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.show_shadow).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Opposite-side stick",
                Some("When pointing near the bottom of the screen, swing the stick to the top edge across the screen"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.opposite_side_stick).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Floating Toolbar");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Show floating bottom toolbar",
                Some("Display quick pointer switcher at the bottom edge of your screen"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.show_toolbar).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Show ink color button",
                Some("Include an ink color picker directly in the floating toolbar"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.show_ink_button).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });
    }

    fn draw_drawing(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        store: &AssetStore,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "Drawing",
            "Customize ink color and how long freehand strokes stay on screen.",
        );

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

        theme::card_label(ui, "Ink Color");
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Stroke color").size(13.5).color(theme::TEXT_PRIMARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(prefs.ink_choice.title())
                            .size(12.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
            });
            ui.add_space(10.0);

            // Visual circular swatches.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for &choice in InkChoice::ALL {
                    let selected = prefs.ink_choice == choice;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    let painter = ui.painter();

                    if selected {
                        painter.circle_stroke(
                            rect.center(),
                            14.0,
                            Stroke::new(2.0_f32, Color32::WHITE),
                        );
                    } else if resp.hovered() {
                        painter.circle_stroke(
                            rect.center(),
                            14.0,
                            Stroke::new(1.5_f32, theme::BORDER_STRONG),
                        );
                    }

                    match choice.rgba() {
                        Some(c) => {
                            let col = Color32::from_rgb(
                                (c[0] * 255.0) as u8,
                                (c[1] * 255.0) as u8,
                                (c[2] * 255.0) as u8,
                            );
                            painter.circle_filled(rect.center(), 10.5, col);
                            if choice == InkChoice::Black {
                                painter.circle_stroke(
                                    rect.center(),
                                    10.5,
                                    Stroke::new(1.0_f32, theme::BORDER_STRONG),
                                );
                            }
                        }
                        None => {
                            theme::paint_ink_match_emblem(painter, rect.center(), 10.5);
                        }
                    }

                    if resp.on_hover_text(choice.title()).clicked() && !selected {
                        prefs.ink_choice = choice;
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                }
            });

            ui.add_space(12.0);

            // Live ink stroke preview strip.
            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .show(ui, |ui| {
                    let w = ui.available_width();
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::hover());
                    let painter = ui.painter();
                    let mut pts = Vec::with_capacity(28);
                    let x0 = rect.left() + 24.0;
                    let x1 = rect.right() - 28.0;
                    for i in 0..=26 {
                        let t = i as f32 / 26.0;
                        let x = x0 + (x1 - x0) * t;
                        let y = rect.center().y + (t * std::f32::consts::TAU * 1.15).sin() * 9.0;
                        pts.push(Pos2::new(x, y));
                    }
                    // Soft glow behind the stroke.
                    painter.add(Shape::line(
                        pts.clone(),
                        Stroke::new(
                            9.0_f32,
                            Color32::from_rgba_unmultiplied(
                                ink_col.r(),
                                ink_col.g(),
                                ink_col.b(),
                                42,
                            ),
                        ),
                    ));
                    painter.add(Shape::line(pts.clone(), Stroke::new(3.8_f32, ink_col)));
                    // Arrowhead at the end.
                    if let (Some(&prev), Some(&tip)) = (pts.get(pts.len() - 2), pts.last()) {
                        let dir = (tip - prev).normalized();
                        let perp = Vec2::new(-dir.y, dir.x);
                        let head = vec![
                            tip + dir * 2.0,
                            tip - dir * 10.0 + perp * 6.0,
                            tip - dir * 10.0 - perp * 6.0,
                        ];
                        painter.add(Shape::convex_polygon(head, ink_col, Stroke::NONE));
                    }
                });
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Fade Behavior");
        theme::card(ui, |ui| {
            let mut keep = prefs.fade_seconds <= 0.0;
            theme::setting_row(
                ui,
                "Keep drawings until manually cleared",
                Some("Leave strokes on screen until you press the clear shortcut or Esc"),
                |ui| {
                    if theme::toggle_switch(ui, &mut keep).changed() {
                        prefs.fade_seconds = if keep { 0.0 } else { 3.0 };
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            if !keep {
                theme::card_divider(ui);
                let mut fade_f32 = (prefs.fade_seconds as f32)
                    .clamp(FADE_SECONDS_MIN as f32, FADE_SECONDS_MAX as f32);
                let slider_w = (ui.available_width() * 0.34).clamp(130.0, 175.0);
                theme::setting_row_wide(
                    ui,
                    "Fade duration",
                    Some("How long strokes remain visible after you finish drawing"),
                    460.0,
                    |ui| {
                        Frame::NONE
                            .fill(theme::BG_SURFACE)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("{:.1} s", fade_f32))
                                        .monospace()
                                        .size(12.0)
                                        .color(theme::TEXT_PRIMARY),
                                );
                            });
                        ui.add_space(6.0);
                        if theme::styled_slider(
                            ui,
                            &mut fade_f32,
                            FADE_SECONDS_MIN as f32..=FADE_SECONDS_MAX as f32,
                            slider_w,
                        )
                        .changed()
                        {
                            prefs.fade_seconds = clamp_fade_seconds(fade_f32);
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    },
                );
            }
            if prefs.hold_annotations {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Note: \"Hold drawings & typed text\" is enabled in Presentation, so strokes currently stay pinned regardless of fade duration.",
                    )
                    .size(11.5)
                    .color(theme::WARNING),
                );
            }
        });

        ui.add_space(14.0);
        Frame::NONE
            .fill(theme::ACCENT_SOFT)
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(167, 139, 250, 55),
            ))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!(
                        "Tip: Use {} to attach an arrowhead to the end of your stroke.",
                        theme::arrow_drag_shortcut()
                    ))
                    .size(12.5)
                    .color(theme::ACCENT_BRIGHT),
                );
            });
    }

    fn draw_sound(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "Sound",
            "Choose when tap audio plays and pick your favorite mechanical sound.",
        );

        theme::card_label(ui, "Sound Triggers");
        theme::card(ui, |ui| {
            theme::setting_row(
                ui,
                "Hand pointer tap sound",
                Some("Play a tactile sound effect whenever a hand pointer taps"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.hand_sound).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Laser dot tap sound",
                Some("Play a sound effect when clicking with the laser dot"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.laser_sound).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Tap Sound Effect  —  Click any tile to select & preview");

        let spacing = 10.0;
        let avail_w = ui.available_width();
        let cols = if avail_w < 430.0 { 2 } else { 3 };
        let tile_w = ((avail_w - spacing * (cols as f32 - 1.0)) / cols as f32).floor();
        let tile_h = 44.0;

        for row in TapSoundChoice::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for &choice in row {
                    let selected = prefs.tap_sound == choice;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click());

                    let bg = if selected {
                        Color32::from_rgb(42, 34, 62)
                    } else if resp.hovered() {
                        theme::BG_SURFACE
                    } else {
                        theme::BG_CARD
                    };
                    let stroke = if selected {
                        Stroke::new(1.5_f32, theme::ACCENT_BRIGHT)
                    } else if resp.hovered() {
                        Stroke::new(1.0_f32, theme::BORDER_STRONG)
                    } else {
                        Stroke::new(1.0_f32, theme::BORDER_CARD)
                    };

                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(10), bg);
                    painter.rect_stroke(rect, CornerRadius::same(10), stroke, StrokeKind::Inside);

                    // Left active indicator dot.
                    if selected {
                        painter.circle_filled(
                            Pos2::new(rect.left() + 14.0, rect.center().y),
                            3.5,
                            theme::ACCENT_BRIGHT,
                        );
                    }

                    let text_x = if selected {
                        rect.left() + 25.0
                    } else {
                        rect.left() + 14.0
                    };
                    painter.text(
                        Pos2::new(text_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        choice.title(),
                        FontId::proportional(13.0),
                        if selected {
                            Color32::WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        },
                    );

                    // Right play circle icon.
                    let play_center = Pos2::new(rect.right() - 20.0, rect.center().y);
                    painter.circle_filled(
                        play_center,
                        11.0,
                        if selected {
                            theme::ACCENT
                        } else if resp.hovered() {
                            theme::BG_SURFACE_HOVER
                        } else {
                            theme::BG_SURFACE
                        },
                    );
                    theme::paint_play_triangle(
                        painter,
                        play_center + Vec2::new(1.0, 0.0),
                        7.0,
                        if selected || resp.hovered() {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    );

                    if resp.clicked() {
                        if !selected {
                            prefs.tap_sound = choice;
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                        actions.push(SettingsAction::PreviewSound(choice));
                    }
                }
            });
            ui.add_space(spacing);
        }
    }

    fn draw_about(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        prefs: &Preferences,
        store: &mut AssetStore,
    ) {
        theme::section_header(ui, "About", "Version info, credits, and CLI automation.");

        // Hero card.
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(68.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_rect,
                    CornerRadius::same(16),
                    Color32::from_rgba_unmultiplied(139, 92, 246, 36),
                );
                ui.painter().rect_stroke(
                    icon_rect,
                    CornerRadius::same(16),
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 80)),
                    StrokeKind::Inside,
                );
                self.paint_style_thumb(ctx, ui.painter(), store, &prefs.selected_style, icon_rect.shrink(6.0));

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("TinyTypeHand")
                                .size(19.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        Frame::NONE
                            .fill(theme::ACCENT_SOFT)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                        .size(11.5)
                                        .strong()
                                        .color(theme::ACCENT_BRIGHT),
                                );
                            });
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "A multiplatform Rust screen pointer, annotation, and live mechanical typewriter overlay — a tiny hand on a stick that points, taps, draws, and types on your screen.",
                        )
                        .size(13.0)
                        .color(theme::TEXT_SECONDARY),
                    );
                });
            });
        });

        ui.add_space(16.0);
        theme::card_label(ui, "CLI & Automation");
        let cli_cmd = "tinytypehand toggle | on | off | clear | hold [on|off] | spotlight [on|off] | eraser [on|off] | undo | redo | save-board [name] | load-board <name> | delete-board <name> | style <id> | sound <on|off|toggle> | type <text> | settings";
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Control TinyTypeHand from scripts or Stream Deck")
                        .size(12.5)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let copied = self
                        .copied_cli_at
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
                    let lbl = if copied { "Copied!" } else { "Copy" };
                    if theme::secondary_button(ui, lbl).clicked() {
                        ctx.copy_text(cli_cmd.to_string());
                        self.copied_cli_at = Some(Instant::now());
                    }
                });
            });
            ui.add_space(8.0);
            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(8))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(cli_cmd)
                            .monospace()
                            .size(12.0)
                            .color(theme::ACCENT_BRIGHT),
                    );
                });
        });

        ui.add_space(16.0);
        theme::card_label(ui, "Credits & License");
        theme::card(ui, |ui| {
            ui.label(
                RichText::new(
                    "Original artwork, sounds, and design from nilbuild/tinyhand (MIT License, Copyright © 2026 Kamran Ahmed).",
                )
                .size(12.5)
                .color(theme::TEXT_SECONDARY),
            );
        });
    }

    fn paint_style_thumb(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        store: &mut AssetStore,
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
        } else if let Some(tex) = self.thumbs.get_or_load(ctx, store, style_id) {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}

/// Validates and normalizes a new quick phrase before adding it to preferences.
pub fn validate_new_phrase(raw: &str, existing: &[String]) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a phrase before adding.");
    }
    if trimmed.chars().count() > MAX_QUICK_PHRASE_LEN {
        return Err("Quick phrases must be 64 characters or fewer.");
    }
    if existing.len() >= MAX_QUICK_PHRASES {
        return Err("You can save at most 24 quick phrases.");
    }
    if existing.iter().any(|p| p.eq_ignore_ascii_case(trimmed)) {
        return Err("That phrase is already in your list.");
    }
    Ok(trimmed.to_string())
}

/// Checks toggle and clear shortcuts for misconfigurations (empty key, missing
/// modifier, or conflicting duplicates).
pub fn validate_shortcuts(toggle: &Shortcut, clear: &Shortcut) -> Vec<String> {
    let mut warnings = Vec::new();
    let check_single = |label: &str, sc: &Shortcut, out: &mut Vec<String>| {
        if sc.key.trim().is_empty() {
            out.push(format!("{label} shortcut has no key assigned."));
        } else if !(sc.ctrl || sc.alt || sc.shift || sc.meta) {
            out.push(format!(
                "{label} shortcut ({}) should include at least one modifier key.",
                sc.key
            ));
        }
    };
    check_single("Toggle", toggle, &mut warnings);
    check_single("Clear", clear, &mut warnings);

    if toggle.ctrl == clear.ctrl
        && toggle.alt == clear.alt
        && toggle.shift == clear.shift
        && toggle.meta == clear.meta
        && !toggle.key.trim().is_empty()
        && toggle.key.trim().eq_ignore_ascii_case(clear.key.trim())
    {
        warnings.push(
            "Toggle and Clear shortcuts are identical — one will shadow the other.".to_string(),
        );
    }
    warnings
}

/// Normalizes an optional custom hand name (trims, collapses whitespace, caps length).
pub fn sanitize_custom_hand_name(raw: &str) -> String {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(MAX_CUSTOM_HAND_NAME_LEN)
        .collect()
}

/// Classifies whether a status banner message should display as a warning/error.
pub fn is_warning_status(msg: &str) -> bool {
    let lower = msg.to_lowercase();
    lower.contains("could not")
        || lower.contains("needs")
        || lower.contains("at most")
        || lower.contains("at least")
        || lower.contains("failed")
        || lower.contains("error")
        || lower.contains("invalid")
        || lower.contains("permission")
}

fn clamp_pointer_size(val: f32) -> f32 {
    val.clamp(POINTER_SIZE_MIN, POINTER_SIZE_MAX)
}

fn clamp_spotlight_radius(val: f32) -> f32 {
    ((val / 5.0).round() * 5.0).clamp(SPOTLIGHT_RADIUS_MIN, SPOTLIGHT_RADIUS_MAX)
}

fn clamp_spotlight_dim(val: f32) -> f32 {
    ((val * 20.0).round() / 20.0).clamp(SPOTLIGHT_DIM_MIN, SPOTLIGHT_DIM_MAX)
}

fn clamp_fade_seconds(val: f32) -> f64 {
    ((val * 2.0).round() as f64 / 2.0).clamp(FADE_SECONDS_MIN, FADE_SECONDS_MAX)
}

fn truncate_card_title(title: &str, max_chars: usize) -> String {
    let count = title.chars().count();
    if count <= max_chars {
        title.to_string()
    } else {
        let mut out: String = title.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_ui_default_initializes_cleanly() {
        let ui = SettingsUi::default();
        assert_eq!(ui.section, SettingsSection::General);
        assert!(ui.status_message.is_none());
    }

    #[test]
    fn validate_new_phrase_rejects_empty_duplicates_and_overflow() {
        let existing = vec!["TODO".to_string(), "Q&A".to_string()];

        assert!(validate_new_phrase("", &existing).is_err());
        assert!(validate_new_phrase("   \t  ", &existing).is_err());
        assert!(validate_new_phrase("todo", &existing).is_err());
        assert!(validate_new_phrase("  Q&A ", &existing).is_err());

        let too_long = "a".repeat(MAX_QUICK_PHRASE_LEN + 1);
        assert!(validate_new_phrase(&too_long, &existing).is_err());

        let full: Vec<String> = (0..MAX_QUICK_PHRASES).map(|i| format!("P{i}")).collect();
        assert!(validate_new_phrase("NEW", &full).is_err());

        assert_eq!(
            validate_new_phrase("  KEY TAKEAWAY  ", &existing),
            Ok("KEY TAKEAWAY".to_string())
        );
    }

    #[test]
    fn validate_shortcuts_catches_duplicates_empty_and_unmodified() {
        let toggle = Shortcut::toggle_default();
        let clear = Shortcut::clear_default();
        assert!(validate_shortcuts(&toggle, &clear).is_empty());

        // Duplicate shortcuts (even with different key case).
        let mut dup = toggle.clone();
        dup.key = "h".to_string();
        let warns = validate_shortcuts(&toggle, &dup);
        assert_eq!(warns.len(), 1);
        assert!(warns[0].contains("identical"));

        // Empty key.
        let empty = Shortcut {
            ctrl: true,
            alt: false,
            shift: false,
            meta: false,
            key: "  ".into(),
        };
        assert!(validate_shortcuts(&empty, &clear)
            .iter()
            .any(|w| w.contains("no key")));

        // No modifiers.
        let bare = Shortcut {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            key: "H".into(),
        };
        assert!(validate_shortcuts(&bare, &clear)
            .iter()
            .any(|w| w.contains("modifier")));
    }

    #[test]
    fn sanitize_custom_hand_name_trims_collapses_and_caps() {
        assert_eq!(sanitize_custom_hand_name("   "), "");
        assert_eq!(
            sanitize_custom_hand_name("  My   Neon   Hand  "),
            "My Neon Hand"
        );
        let long = "x".repeat(80);
        assert_eq!(
            sanitize_custom_hand_name(&long).chars().count(),
            MAX_CUSTOM_HAND_NAME_LEN
        );
    }

    #[test]
    fn is_warning_status_classifies_messages_accurately() {
        assert!(is_warning_status("Could not read that image file."));
        assert!(is_warning_status(
            "Image needs a transparent background with a hand on a thin stick."
        ));
        assert!(is_warning_status("You can pin at most 8 pointers."));
        assert!(is_warning_status(
            "Keep at least one pointer pinned to the toolbar."
        ));
        assert!(!is_warning_status("Custom hand imported!"));
    }

    #[test]
    fn slider_clamp_helpers_respect_bounds() {
        assert_eq!(clamp_pointer_size(0.01), POINTER_SIZE_MIN);
        assert_eq!(clamp_pointer_size(9.0), POINTER_SIZE_MAX);

        assert_eq!(clamp_spotlight_radius(10.0), SPOTLIGHT_RADIUS_MIN);
        assert_eq!(clamp_spotlight_radius(999.0), SPOTLIGHT_RADIUS_MAX);
        assert_eq!(clamp_spotlight_radius(183.0), 185.0);

        assert_eq!(clamp_spotlight_dim(0.0), SPOTLIGHT_DIM_MIN);
        assert_eq!(clamp_spotlight_dim(1.5), SPOTLIGHT_DIM_MAX);
        assert!((clamp_spotlight_dim(0.54) - 0.55).abs() < 1e-6);

        assert_eq!(clamp_fade_seconds(0.0), FADE_SECONDS_MIN);
        assert_eq!(clamp_fade_seconds(50.0), FADE_SECONDS_MAX);
        assert_eq!(clamp_fade_seconds(3.3), 3.5);
    }

    #[test]
    fn truncate_card_title_adds_ellipsis_when_needed() {
        assert_eq!(truncate_card_title("Robot", 16), "Robot");
        assert_eq!(
            truncate_card_title("Very Long Custom Hand Name", 12),
            "Very Long C…"
        );
    }
}
