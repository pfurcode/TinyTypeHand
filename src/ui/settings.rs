use crate::hotkeys;
use crate::pointer_style::{AssetStore, StyleKind};
use crate::preferences::{
    default_quick_phrases, InkChoice, InteractKey, Preferences, Shortcut, TapSoundChoice,
    ERASER_RADIUS_MAX, ERASER_RADIUS_MIN, FADE_SECONDS_MIN, MAX_PINNED, MAX_QUICK_PHRASES,
    MAX_QUICK_PHRASE_LEN, PEN_WIDTH_SCALE_MAX, PEN_WIDTH_SCALE_MIN, POINTER_SIZE_MAX,
    POINTER_SIZE_MIN, SPOTLIGHT_DIM_MAX, SPOTLIGHT_DIM_MIN, SPOTLIGHT_RADIUS_MAX,
    SPOTLIGHT_RADIUS_MIN, TYPEWRITER_SCALE_MAX, TYPEWRITER_SCALE_MIN,
};
use crate::spotlight::SpotlightShape;
use crate::ui::theme::{self, NavIcon};
use crate::ui::tutorial::{TutorialAction, TutorialState};
use crate::ui::ThumbCache;
use egui::{
    Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const MAX_CUSTOM_HAND_NAME_LEN: usize = 40;
const FADE_SECONDS_MAX: f64 = 15.0;
const FEEDBACK_TOAST_DURATION: Duration = Duration::from_secs(4);
const POINTER_SIZE_PRESETS: &[(&str, f32, &str)] = &[
    ("S", 0.10, "Small pointer (~77%)"),
    ("M", 0.13, "Medium pointer (100% default)"),
    ("L", 0.17, "Large pointer (~131%)"),
];
const FADE_DURATION_PRESETS: &[(&str, f64)] = &[
    ("1s", 1.0),
    ("3s", 3.0),
    ("5s", 5.0),
    ("10s", 10.0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PointerFilter {
    All,
    Pinned,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutTarget {
    Toggle,
    Clear,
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

    fn nav_icon(self) -> NavIcon {
        match self {
            Self::Tutorial => NavIcon::Tutorial,
            Self::General => NavIcon::General,
            Self::Presentation => NavIcon::Presentation,
            Self::Pointers => NavIcon::Pointers,
            Self::Appearance => NavIcon::Appearance,
            Self::Drawing => NavIcon::Drawing,
            Self::Sound => NavIcon::Sound,
            Self::About => NavIcon::About,
        }
    }
}

#[derive(Debug, Clone)]
pub enum SettingsAction {
    PreferencesChanged,
    PreviewSound(TapSoundChoice),
    SelectStyle(String),
    BrowseCustomHand { name: String },
    ImportCustomHand { path: PathBuf, name: String },
    RemoveCustomHand(String),
    RequestPermission,
    StartPointing,
    PlayIntro,
    MarkTutorialSeen,
    ResetAll,
}

pub struct SettingsUi {
    section: SettingsSection,
    tutorial: TutorialState,
    pub thumbs: ThumbCache,
    custom_name: String,
    pointer_search: String,
    pointer_filter: PointerFilter,
    new_phrase: String,
    phrase_error: Option<String>,
    editing_shortcut: Option<ShortcutTarget>,
    recording_shortcut: bool,
    shortcut_draft: Shortcut,
    shortcut_error: Option<String>,
    confirm_reset: bool,
    confirm_restore_phrases: bool,
    pending_delete_custom: Option<(String, String)>,
    local_feedback: Option<(String, bool, Instant)>,
    copied_cli_target: Option<(Option<usize>, Instant)>,
    theme_applied: bool,
    pub status_message: Option<String>,
    pub hotkey_warning: Option<String>,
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
            editing_shortcut: None,
            recording_shortcut: false,
            shortcut_draft: Shortcut::toggle_default(),
            shortcut_error: None,
            confirm_reset: false,
            confirm_restore_phrases: false,
            pending_delete_custom: None,
            local_feedback: None,
            copied_cli_target: None,
            theme_applied: false,
            status_message: None,
            hotkey_warning: None,
        }
    }

    pub fn open_section(&mut self, section: SettingsSection) {
        self.section = section;
        self.reset_transient_state();
        if section == SettingsSection::Tutorial {
            self.tutorial.reset_to_start();
        }
    }

    fn reset_transient_state(&mut self) {
        self.confirm_reset = false;
        self.confirm_restore_phrases = false;
        self.pending_delete_custom = None;
        self.editing_shortcut = None;
        self.recording_shortcut = false;
        self.shortcut_error = None;
    }

    fn set_feedback(&mut self, msg: impl Into<String>, is_warning: bool) {
        self.local_feedback = Some((msg.into(), is_warning, Instant::now()));
    }

    fn draw_feedback_toast(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        let Some((msg, is_warning, created_at)) = self.local_feedback.clone() else {
            return;
        };
        if created_at.elapsed() >= FEEDBACK_TOAST_DURATION {
            self.local_feedback = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let accent = if is_warning {
            theme::WARNING
        } else {
            theme::SUCCESS
        };
        Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(
                accent.r(),
                accent.g(),
                accent.b(),
                24,
            ))
            .corner_radius(CornerRadius::same(10))
            .stroke(Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 85),
            ))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                let banner_w = ui.available_width();
                ui.set_width(banner_w);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width((banner_w - 30.0).max(120.0));
                        ui.label(RichText::new(&msg).size(12.5).color(accent));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×").size(14.0).color(theme::TEXT_SECONDARY),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Dismiss")
                            .clicked()
                        {
                            self.local_feedback = None;
                        }
                    });
                });
            });
        ui.add_space(12.0);
    }

    fn handle_keyboard_navigation(&mut self, ctx: &egui::Context) {
        if self.recording_shortcut || ctx.wants_keyboard_input() {
            return;
        }
        let (cmd_digit, esc_pressed) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            let digit = if cmd && !i.modifiers.alt && !i.modifiers.shift {
                let keys = [
                    egui::Key::Num1,
                    egui::Key::Num2,
                    egui::Key::Num3,
                    egui::Key::Num4,
                    egui::Key::Num5,
                    egui::Key::Num6,
                    egui::Key::Num7,
                    egui::Key::Num8,
                ];
                keys.iter().position(|&k| i.key_pressed(k))
            } else {
                None
            };
            (digit, i.key_pressed(egui::Key::Escape))
        });

        if let Some(idx) = cmd_digit {
            if let Some(&sec) = SettingsSection::ALL.get(idx) {
                if self.section != sec {
                    self.section = sec;
                    self.reset_transient_state();
                }
            }
            return;
        }

        if esc_pressed {
            if self.pending_delete_custom.is_some() {
                self.pending_delete_custom = None;
            } else if self.confirm_reset {
                self.confirm_reset = false;
            } else if self.confirm_restore_phrases {
                self.confirm_restore_phrases = false;
            } else if self.editing_shortcut.is_some() {
                self.editing_shortcut = None;
                self.shortcut_error = None;
            } else if self.section == SettingsSection::Pointers && !self.pointer_search.is_empty() {
                self.pointer_search.clear();
            }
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

        self.handle_keyboard_navigation(ctx);

        let mut actions = Vec::new();

        self.draw_sidebar(ctx, prefs, store, has_permission);

        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(theme::BG_CANVAS).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                let viewport_w = ui.available_width();
                let content_w = (viewport_w - 56.0).max(200.0);
                egui::ScrollArea::vertical()
                    .id_salt(("settings_scroll", self.section as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 28,
                                right: 28,
                                top: 24,
                                bottom: 28,
                            })
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                ui.set_max_width(content_w);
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
                                                    self.reset_transient_state();
                                                }
                                                TutorialAction::JumpToPresentation => {
                                                    self.section = SettingsSection::Presentation;
                                                    self.reset_transient_state();
                                                }
                                                TutorialAction::PlayIntro => {
                                                    actions.push(SettingsAction::PlayIntro);
                                                }
                                                TutorialAction::MarkSeen => {
                                                    actions.push(SettingsAction::MarkTutorialSeen);
                                                }
                                            }
                                        }
                                    }
                                    SettingsSection::General => {
                                        self.draw_general(
                                            ctx,
                                            ui,
                                            prefs,
                                            has_permission,
                                            &mut actions,
                                        );
                                    }
                                    SettingsSection::Presentation => {
                                        self.draw_presentation(ctx, ui, prefs, &mut actions);
                                    }
                                    SettingsSection::Pointers => {
                                        self.draw_pointers(ctx, ui, prefs, store, &mut actions);
                                    }
                                    SettingsSection::Appearance => {
                                        self.draw_appearance(ctx, ui, prefs, store, &mut actions);
                                    }
                                    SettingsSection::Drawing => {
                                        self.draw_drawing(ctx, ui, prefs, store, &mut actions);
                                    }
                                    SettingsSection::Sound => {
                                        self.draw_sound(ui, prefs, &mut actions);
                                    }
                                    SettingsSection::About => {
                                        self.draw_about(ctx, ui, prefs, store);
                                    }
                                }
                            });
                    });
            });

        actions
    }

    fn draw_sidebar(
        &mut self,
        ctx: &egui::Context,
        prefs: &Preferences,
        store: &mut AssetStore,
        has_permission: bool,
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
                        Pos2::new(panel_rect.right() - 0.5, panel_rect.top()),
                        Pos2::new(panel_rect.right() - 0.5, panel_rect.bottom()),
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
                        theme::ACCENT_SOFT,
                    );
                    ui.painter().rect_stroke(
                        badge_rect,
                        CornerRadius::same(10),
                        Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                        StrokeKind::Inside,
                    );
                    self.paint_style_thumb(ctx, ui.painter(), store, &prefs.selected_style, badge_rect.shrink(4.0));

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("Tappy")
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

                ui.add_space(14.0);

                // Navigation items (compact vertical rhythm so all 8 fit cleanly at min height).
                let general_attention = !has_permission
                    || self.hotkey_warning.is_some()
                    || !validate_shortcuts(&prefs.toggle_shortcut, &prefs.clear_shortcut).is_empty();
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let mut nav_ids = Vec::with_capacity(SettingsSection::ALL.len());
                    let mut arrow_move: Option<(usize, isize)> = None;
                    for (idx, &sec) in SettingsSection::ALL.iter().enumerate() {
                        let selected = self.section == sec;
                        let width = ui.available_width();
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
                        let resp = ui.interact(
                            rect,
                            egui::Id::new(("settings_nav", sec as u8)),
                            Sense::click(),
                        );
                        nav_ids.push(resp.id);
                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::RadioButton,
                                true,
                                selected,
                                sec.title(),
                            )
                        });

                        if selected {
                            ui.painter()
                                .rect_filled(rect, CornerRadius::same(8), theme::ACCENT_SOFT);
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(8),
                                Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                                StrokeKind::Inside,
                            );
                            // Crisp left accent bar.
                            let bar = Rect::from_min_size(
                                Pos2::new(rect.left() + 3.0, rect.top() + 7.0),
                                Vec2::new(3.0, rect.height() - 14.0),
                            );
                            ui.painter()
                                .rect_filled(bar, CornerRadius::same(2), theme::ACCENT_BRIGHT);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(8),
                                theme::GLASS_HOVER_FILL,
                            );
                        }

                        if resp.has_focus() {
                            theme::draw_focus_ring(ui.painter(), rect, 8);
                            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                                arrow_move = Some((idx, -1));
                            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                                arrow_move = Some((idx, 1));
                            }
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
                        theme::paint_nav_icon(ui.painter(), icon_center, sec.nav_icon(), icon_color);

                        ui.painter().text(
                            Pos2::new(rect.left() + 38.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            sec.title(),
                            FontId::proportional(13.5),
                            text_color,
                        );

                        if sec == SettingsSection::General && general_attention {
                            ui.painter().circle_filled(
                                Pos2::new(rect.right() - 12.0, rect.center().y),
                                3.5,
                                theme::WARNING,
                            );
                        }

                        let kb_activate = theme::is_keyboard_activated(ui, &resp);
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let resp = if sec == SettingsSection::General && general_attention {
                            resp.on_hover_text("Needs attention: permissions or shortcut warning")
                        } else {
                            resp
                        };
                        if (resp.clicked() || kb_activate) && self.section != sec {
                            self.section = sec;
                            self.reset_transient_state();
                        }
                    }

                    if let Some((idx, delta)) = arrow_move {
                        let next_idx =
                            theme::step_segment_index(idx, SettingsSection::ALL.len(), delta);
                        if let Some(&next_sec) = SettingsSection::ALL.get(next_idx) {
                            if self.section != next_sec {
                                self.section = next_sec;
                                self.reset_transient_state();
                            }
                        }
                        if let Some(&next_id) = nav_ids.get(next_idx) {
                            ui.memory_mut(|m| m.request_focus(next_id));
                        }
                    }
                });

                // Bottom active-pointer status summary, pushed cleanly to the bottom in top-down
                // order so labels are never reversed and never collide with nav items.
                let footer_h = 64.0;
                let spacer = (ui.available_height() - footer_h).max(12.0);
                ui.add_space(spacer);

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
                        let inner_w = ui.available_width();
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new("ACTIVE POINTER")
                                .size(9.5)
                                .strong()
                                .color(theme::TEXT_MUTED),
                        );
                        let fitted_title = theme::truncate_text_to_width(
                            ui.painter(),
                            &active_title,
                            &FontId::proportional(12.5),
                            inner_w - 2.0,
                        );
                        ui.label(
                            RichText::new(fitted_title)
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
    }

    fn draw_general(
        &mut self,
        ctx: &egui::Context,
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

        self.draw_feedback_toast(ctx, ui);

        if !has_permission {
            if theme::warning_banner(
                ui,
                "Accessibility permission required",
                "Needed to intercept clicks, draw on screen, and type.",
                "Grant Permission…",
            ) {
                actions.push(SettingsAction::RequestPermission);
            }
            ui.add_space(16.0);
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("KEYBOARD SHORTCUTS")
                    .size(11.0)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            let shortcuts_modified = prefs.toggle_shortcut != Shortcut::toggle_default()
                || prefs.clear_shortcut != Shortcut::clear_default();
            if shortcuts_modified {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::secondary_button(ui, "Reset Shortcuts").clicked() {
                        prefs.toggle_shortcut = Shortcut::toggle_default();
                        prefs.clear_shortcut = Shortcut::clear_default();
                        self.editing_shortcut = None;
                        self.recording_shortcut = false;
                        self.shortcut_error = None;
                        self.set_feedback("Global shortcuts restored to defaults.", false);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                });
            }
        });
        ui.add_space(6.0);
        let mut shortcut_warnings =
            validate_shortcuts(&prefs.toggle_shortcut, &prefs.clear_shortcut);
        if let Some(ref reg_warn) = self.hotkey_warning {
            shortcut_warnings.push(reg_warn.clone());
        }
        #[cfg(target_os = "windows")]
        {
            let has_altgr_clash = [&prefs.toggle_shortcut, &prefs.clear_shortcut].iter().any(|s| {
                s.ctrl
                    && s.alt
                    && !s.shift
                    && !s.meta
                    && s.key.len() == 1
                    && s.key.as_bytes()[0].is_ascii_alphabetic()
            });
            if has_altgr_clash {
                shortcut_warnings.push(
                    "Tip: Ctrl+Alt+Letter matches AltGr on European Windows keyboards; add Shift or use F-keys if you type AltGr accents."
                        .into(),
                );
            }
        }
        if !shortcut_warnings.is_empty() {
            Frame::NONE
                .fill(theme::WARNING_SOFT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::WARNING_BORDER))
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
            self.draw_editable_shortcut_row(
                ui,
                ShortcutTarget::Toggle,
                "Toggle pointer overlay",
                "Show or hide the hand pointer from anywhere",
                prefs,
                actions,
            );
            theme::card_divider(ui);
            self.draw_editable_shortcut_row(
                ui,
                ShortcutTarget::Clear,
                "Clear drawings",
                "Erase all ink strokes and typewriter strips",
                prefs,
                actions,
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
            let items: Vec<(InteractKey, &str)> = InteractKey::ALL
                .iter()
                .map(|&k| (k, k.title()))
                .collect();
            let labels: Vec<&str> = items.iter().map(|&(_, l)| l).collect();
            let seg_w = theme::segmented_control_width(ui, &labels);
            theme::setting_row_wide(
                ui,
                "Hold to click through",
                Some("Pass clicks directly to apps underneath while held"),
                seg_w,
                seg_w + 250.0,
                |ui| {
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
            theme::setting_row_reserved(
                ui,
                "Replay interactive tutorial",
                Some("Walk through tapping, drawing, typing, and presentation tools from Step 1"),
                156.0,
                |ui| {
                    if theme::secondary_button(ui, "Replay Tutorial →").clicked() {
                        self.tutorial.go_to_step(0);
                        self.tutorial.set_cheat_sheet(false);
                        self.section = SettingsSection::Tutorial;
                    }
                },
            );
            theme::card_divider(ui);
            let reserve = if self.confirm_reset { 208.0 } else { 142.0 };
            theme::setting_row_reserved(
                ui,
                "Reset all settings",
                Some("Restore default pointer, ink, sound, and behavior preferences"),
                reserve,
                |ui| {
                    if self.confirm_reset {
                        let group_size = Vec2::new(196.0, 28.0);
                        ui.allocate_ui_with_layout(
                            group_size,
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if theme::secondary_button(ui, "Cancel").clicked() {
                                    self.confirm_reset = false;
                                }
                                if theme::danger_button(ui, "Confirm Reset").clicked() {
                                    self.confirm_reset = false;
                                    self.editing_shortcut = None;
                                    self.recording_shortcut = false;
                                    self.shortcut_error = None;
                                    self.set_feedback("All settings restored to defaults.", false);
                                    actions.push(SettingsAction::ResetAll);
                                }
                            },
                        );
                    } else if theme::danger_button(ui, "Reset Defaults…").clicked() {
                        self.confirm_reset = true;
                    }
                },
            );
        });
    }

    fn draw_editable_shortcut_row(
        &mut self,
        ui: &mut egui::Ui,
        target: ShortcutTarget,
        title: &str,
        subtitle: &str,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        let is_editing = self.editing_shortcut == Some(target);
        let current = match target {
            ShortcutTarget::Toggle => &prefs.toggle_shortcut,
            ShortcutTarget::Clear => &prefs.clear_shortcut,
        };
        let display = current.display();

        theme::setting_row_reserved(ui, title, Some(subtitle), 190.0, |ui| {
            let btn_lbl = if is_editing { "Close" } else { "Edit" };
            if theme::secondary_button(ui, btn_lbl).clicked() {
                if is_editing {
                    self.editing_shortcut = None;
                    self.recording_shortcut = false;
                    self.shortcut_error = None;
                } else {
                    self.editing_shortcut = Some(target);
                    self.recording_shortcut = false;
                    self.shortcut_draft = current.clone();
                    self.shortcut_error = None;
                }
            }
            ui.add_space(6.0);
            theme::keycap_combo(ui, &display);
        });

        if !is_editing {
            return;
        }

        // Capture a live key combination when "Record Keys" mode is armed.
        if self.recording_shortcut {
            let captured = ui.input(|i| {
                for ev in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } = ev
                    {
                        if *key == egui::Key::Escape && modifiers.is_none() {
                            return Some(Err(()));
                        }
                        if let Some(key_name) = egui_key_to_hotkey_name(*key) {
                            let meta = if cfg!(target_os = "macos") {
                                modifiers.mac_cmd
                            } else {
                                false
                            };
                            let ctrl = if cfg!(target_os = "macos") {
                                modifiers.ctrl
                            } else {
                                modifiers.ctrl || modifiers.command
                            };
                            return Some(Ok(Shortcut {
                                ctrl,
                                alt: modifiers.alt,
                                shift: modifiers.shift,
                                meta,
                                key: key_name.to_string(),
                            }));
                        }
                    }
                }
                None
            });

            if let Some(result) = captured {
                self.recording_shortcut = false;
                if let Ok(sc) = result {
                    self.shortcut_draft = sc;
                    let other = match target {
                        ShortcutTarget::Toggle => &prefs.clear_shortcut,
                        ShortcutTarget::Clear => &prefs.toggle_shortcut,
                    };
                    self.shortcut_error =
                        validate_shortcut_edit(target, &self.shortcut_draft, other).err();
                }
            }
        }

        ui.add_space(8.0);
        let frame_stroke = if self.recording_shortcut {
            Stroke::new(1.5_f32, theme::ACCENT_BRIGHT)
        } else {
            Stroke::new(1.0_f32, theme::ACCENT_BORDER)
        };
        Frame::NONE
            .fill(theme::BG_INPUT)
            .corner_radius(CornerRadius::same(10))
            .stroke(frame_stroke)
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                if self.recording_shortcut {
                    ui.horizontal_wrapped(|ui| {
                        theme::pill(
                            ui,
                            "LISTENING",
                            theme::ACCENT_SOFT,
                            theme::ACCENT_BRIGHT,
                            theme::ACCENT_BRIGHT,
                            10.5,
                        );
                        ui.label(
                            RichText::new("Press any modifier + key combo now (Esc to cancel)…")
                                .size(12.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        if theme::secondary_button(ui, "Stop").clicked() {
                            self.recording_shortcut = false;
                        }
                    });
                    ui.add_space(8.0);
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    let rec_lbl = if self.recording_shortcut {
                        "Recording…"
                    } else {
                        "Record Keys"
                    };
                    if theme::secondary_button(ui, rec_lbl)
                        .on_hover_text("Press a key combination directly on your keyboard")
                        .clicked()
                    {
                        self.recording_shortcut = !self.recording_shortcut;
                        self.shortcut_error = None;
                    }

                    let (ctrl_lbl, alt_lbl, shift_lbl, meta_lbl) = if cfg!(target_os = "macos") {
                        ("⌃ Ctrl", "⌥ Opt", "⇧ Shift", "⌘ Cmd")
                    } else if cfg!(target_os = "windows") {
                        ("Ctrl", "Alt", "Shift", "Win")
                    } else {
                        ("Ctrl", "Alt", "Shift", "Super")
                    };
                    let mut changed = false;
                    changed |= modifier_pill(ui, ctrl_lbl, &mut self.shortcut_draft.ctrl);
                    changed |= modifier_pill(ui, alt_lbl, &mut self.shortcut_draft.alt);
                    changed |= modifier_pill(ui, shift_lbl, &mut self.shortcut_draft.shift);
                    changed |= modifier_pill(ui, meta_lbl, &mut self.shortcut_draft.meta);

                    let key_edit = ui.add(
                        egui::TextEdit::singleline(&mut self.shortcut_draft.key)
                            .hint_text("Key (H, F8, Space…)")
                            .desired_width(96.0)
                            .char_limit(12)
                            .margin(Margin::symmetric(8, 5)),
                    );
                    if key_edit.gained_focus() {
                        self.recording_shortcut = false;
                    }
                    if key_edit.changed() || changed {
                        self.recording_shortcut = false;
                        self.shortcut_draft.key =
                            self.shortcut_draft.key.trim().to_ascii_uppercase();
                        self.shortcut_error = None;
                    }
                    let enter_pressed =
                        key_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    if theme::accent_button(ui, "Apply").clicked() || enter_pressed {
                        let other = match target {
                            ShortcutTarget::Toggle => &prefs.clear_shortcut,
                            ShortcutTarget::Clear => &prefs.toggle_shortcut,
                        };
                        match validate_shortcut_edit(target, &self.shortcut_draft, other) {
                            Ok(normalized) => {
                                let label = match target {
                                    ShortcutTarget::Toggle => {
                                        prefs.toggle_shortcut = normalized;
                                        "Toggle pointer shortcut updated."
                                    }
                                    ShortcutTarget::Clear => {
                                        prefs.clear_shortcut = normalized;
                                        "Clear drawings shortcut updated."
                                    }
                                };
                                self.editing_shortcut = None;
                                self.recording_shortcut = false;
                                self.shortcut_error = None;
                                self.set_feedback(label, false);
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                            Err(msg) => {
                                self.shortcut_error = Some(msg);
                            }
                        }
                    }
                    if theme::secondary_button(ui, "Cancel").clicked() {
                        self.editing_shortcut = None;
                        self.recording_shortcut = false;
                        self.shortcut_error = None;
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Preview:")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                    if !self.shortcut_draft.key.trim().is_empty() {
                        theme::keycap_combo(ui, &self.shortcut_draft.display());
                    } else {
                        ui.label(
                            RichText::new("Enter a key (A–Z, 0–9, F1–F20, Space…)")
                                .size(11.5)
                                .color(theme::TEXT_SECONDARY),
                        );
                    }
                });

                let other = match target {
                    ShortcutTarget::Toggle => &prefs.clear_shortcut,
                    ShortcutTarget::Clear => &prefs.toggle_shortcut,
                };
                let is_conflict = !self.shortcut_draft.key.trim().is_empty()
                    && (self.shortcut_draft.ctrl
                        || self.shortcut_draft.alt
                        || self.shortcut_draft.shift
                        || self.shortcut_draft.meta)
                    && hotkeys::is_valid_shortcut(&self.shortcut_draft)
                    && hotkeys::shortcuts_conflict(&self.shortcut_draft, other);

                if let Some(err) = self.shortcut_error.clone() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&err).size(11.5).color(theme::WARNING));
                        if is_conflict {
                            let swap_lbl = match target {
                                ShortcutTarget::Toggle => "Swap with Clear",
                                ShortcutTarget::Clear => "Swap with Toggle",
                            };
                            if theme::secondary_button(ui, swap_lbl).clicked() {
                                std::mem::swap(
                                    &mut prefs.toggle_shortcut,
                                    &mut prefs.clear_shortcut,
                                );
                                self.editing_shortcut = None;
                                self.recording_shortcut = false;
                                self.shortcut_error = None;
                                self.set_feedback(
                                    "Swapped Toggle and Clear shortcuts.",
                                    false,
                                );
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                        }
                    });
                }
            });
    }

    fn draw_presentation(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        theme::section_header(
            ui,
            "Presentation",
            "Pin annotations, tune cursor spotlight, manage quick phrases, and view shortcuts.",
        );

        self.draw_feedback_toast(ctx, ui);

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
                Some("Dim the rest of the screen around the cursor (scroll live to resize, Shift+scroll for dim)"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.spotlight_enabled).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            let shape_items: Vec<(SpotlightShape, &str)> = SpotlightShape::ALL
                .iter()
                .map(|&s| (s, s.title()))
                .collect();
            let shape_labels: Vec<&str> = shape_items.iter().map(|&(_, l)| l).collect();
            let shape_seg_w = theme::segmented_control_width(ui, &shape_labels);
            theme::setting_row_wide(
                ui,
                "Spotlight shape",
                Some("Choose a circular beam, horizontal reading slit, or rounded box window"),
                shape_seg_w,
                shape_seg_w + 220.0,
                |ui| {
                    if theme::segmented_control(ui, &mut prefs.spotlight_shape, &shape_items) {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            let slider_w = (ui.available_width() * 0.34).clamp(130.0, 175.0);
            let badge_min_w = 58.0;
            let slider_group_w = slider_w + 10.0 + badge_min_w;
            theme::setting_row_wide(
                ui,
                "Spotlight radius",
                Some("Size of the illuminated focus circle around your pointer"),
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{:.0} px", prefs.spotlight_radius);
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.spotlight_radius,
                        SPOTLIGHT_RADIUS_MIN..=SPOTLIGHT_RADIUS_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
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
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{:.0}%", prefs.spotlight_dim_opacity * 100.0);
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.spotlight_dim_opacity,
                        SPOTLIGHT_DIM_MIN..=SPOTLIGHT_DIM_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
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
            let avail = ui.available_width();
            let phrases_modified = prefs.quick_phrases != default_quick_phrases();
            let restore_reserve = if !phrases_modified {
                0.0
            } else if self.confirm_restore_phrases {
                182.0
            } else {
                136.0
            };
            let stacked_restore = phrases_modified && avail < restore_reserve + 250.0;
            let input_w = if stacked_restore || !phrases_modified {
                (avail - 86.0).max(140.0)
            } else {
                (avail - restore_reserve - 94.0).clamp(140.0, 280.0)
            };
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
                            self.confirm_restore_phrases = false;
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                        Err(err) => {
                            self.phrase_error = Some(err.to_string());
                        }
                    }
                }

                if phrases_modified && !stacked_restore {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.confirm_restore_phrases {
                            if theme::danger_button(ui, "Restore").clicked() {
                                prefs.quick_phrases = default_quick_phrases();
                                self.phrase_error = None;
                                self.confirm_restore_phrases = false;
                                self.set_feedback("Quick phrases restored to defaults.", false);
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                            if theme::secondary_button(ui, "Cancel").clicked() {
                                self.confirm_restore_phrases = false;
                            }
                        } else if theme::secondary_button(ui, "Restore Defaults").clicked() {
                            self.confirm_restore_phrases = true;
                        }
                    });
                }
            });
            if phrases_modified && stacked_restore {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.confirm_restore_phrases {
                        if theme::secondary_button(ui, "Cancel").clicked() {
                            self.confirm_restore_phrases = false;
                        }
                        if theme::danger_button(ui, "Restore Defaults").clicked() {
                            prefs.quick_phrases = default_quick_phrases();
                            self.phrase_error = None;
                            self.confirm_restore_phrases = false;
                            self.set_feedback("Quick phrases restored to defaults.", false);
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    } else if theme::secondary_button(ui, "Restore Defaults").clicked() {
                        self.confirm_restore_phrases = true;
                    }
                });
            }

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
                let max_chip_text_w = (avail - 46.0).max(120.0);
                let gap = 8.0;
                let phrase_font = FontId::proportional(12.5);

                // Greedy row packing so Frame-backed chips wrap strictly inside `avail`
                // (egui's horizontal_wrapped does not wrap nested Frame containers).
                let chip_entries: Vec<(usize, String, String, f32)> = prefs
                    .quick_phrases
                    .iter()
                    .enumerate()
                    .map(|(idx, phrase)| {
                        let fitted = theme::truncate_text_to_width(
                            ui.painter(),
                            phrase,
                            &phrase_font,
                            max_chip_text_w,
                        );
                        let text_w = ui
                            .painter()
                            .layout_no_wrap(fitted.clone(), phrase_font.clone(), theme::TEXT_PRIMARY)
                            .size()
                            .x;
                        let chip_w = (text_w + 46.0).ceil();
                        (idx, phrase.clone(), fitted, chip_w)
                    })
                    .collect();

                let mut rows: Vec<Vec<(usize, String, String)>> = Vec::new();
                let mut cur_row: Vec<(usize, String, String)> = Vec::new();
                let mut cur_w = 0.0_f32;
                for (idx, phrase, fitted, chip_w) in chip_entries {
                    let needed = if cur_row.is_empty() { chip_w } else { gap + chip_w };
                    if !cur_row.is_empty() && cur_w + needed > avail {
                        rows.push(std::mem::take(&mut cur_row));
                        cur_w = 0.0;
                    }
                    cur_w += if cur_row.is_empty() { chip_w } else { gap + chip_w };
                    cur_row.push((idx, phrase, fitted));
                }
                if !cur_row.is_empty() {
                    rows.push(cur_row);
                }

                for (r_idx, row) in rows.into_iter().enumerate() {
                    if r_idx > 0 {
                        ui.add_space(gap);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (idx, phrase, fitted) in row {
                            Frame::NONE
                                .fill(theme::BG_SURFACE)
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_CARD))
                                .inner_margin(Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let lbl = ui.label(
                                            RichText::new(&fitted)
                                                .size(12.5)
                                                .strong()
                                                .color(theme::TEXT_PRIMARY),
                                        );
                                        if fitted != phrase {
                                            lbl.on_hover_text(&phrase);
                                        }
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
                }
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
            theme::setting_row_reserved(
                ui,
                "Redo",
                Some("Restore the most recently undone annotation"),
                156.0,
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
        let header_avail = ui.available_width();
        let pinned_text = format!("{}/{} pinned", prefs.pinned_styles.len(), MAX_PINNED);
        let pill_reserve = 104.0;
        let left_max = (header_avail - pill_reserve - 16.0).max(180.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(left_max);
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
            ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                theme::pill(
                    ui,
                    &pinned_text,
                    theme::ACCENT_SOFT,
                    Color32::from_rgba_unmultiplied(167, 139, 250, 75),
                    theme::ACCENT_BRIGHT,
                    12.0,
                );
            });
        });
        ui.add_space(14.0);

        self.draw_feedback_toast(ctx, ui);

        if let Some(msg) = self.status_message.clone() {
            // Avoid showing a stale global hotkey warning inside Pointers once resolved.
            let is_resolved_hotkey_msg = self.hotkey_warning.is_none()
                && (msg.contains("Could not register")
                    || msg.contains("conflicts with toggle shortcut"));
            if is_resolved_hotkey_msg {
                self.status_message = None;
            } else {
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
                        let banner_w = ui.available_width();
                        ui.set_width(banner_w);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width((banner_w - 30.0).max(120.0));
                                ui.label(RichText::new(&msg).size(12.5).color(accent));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×")
                                                .size(14.0)
                                                .color(theme::TEXT_SECONDARY),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Dismiss")
                                    .clicked()
                                {
                                    self.status_message = None;
                                }
                            });
                        });
                    });
                ui.add_space(10.0);
            }
        }

        if let Some((del_id, del_title)) = self.pending_delete_custom.clone() {
            Frame::NONE
                .fill(theme::DANGER_BG)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::DANGER_BORDER))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    let avail = ui.available_width();
                    ui.set_width(avail);
                    let btn_reserve = 176.0;
                    let stacked = avail < btn_reserve + 200.0;
                    let prompt = format!(
                        "Remove custom hand \"{del_title}\"? This permanently deletes the imported image."
                    );
                    if stacked {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&prompt).size(12.5).color(theme::TEXT_PRIMARY));
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if theme::secondary_button(ui, "Cancel").clicked() {
                                    self.pending_delete_custom = None;
                                }
                                if theme::danger_button(ui, "Remove Hand").clicked() {
                                    self.pending_delete_custom = None;
                                    self.thumbs.invalidate(&del_id);
                                    self.set_feedback(
                                        format!("Removed custom hand \"{del_title}\"."),
                                        false,
                                    );
                                    actions.push(SettingsAction::RemoveCustomHand(del_id.clone()));
                                }
                            });
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_max_width((avail - btn_reserve - 12.0).max(160.0));
                                ui.label(
                                    RichText::new(&prompt).size(12.5).color(theme::TEXT_PRIMARY),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::danger_button(ui, "Remove Hand").clicked() {
                                    self.pending_delete_custom = None;
                                    self.thumbs.invalidate(&del_id);
                                    self.set_feedback(
                                        format!("Removed custom hand \"{del_title}\"."),
                                        false,
                                    );
                                    actions.push(SettingsAction::RemoveCustomHand(del_id.clone()));
                                }
                                if theme::secondary_button(ui, "Cancel").clicked() {
                                    self.pending_delete_custom = None;
                                }
                            });
                        });
                    }
                });
            ui.add_space(10.0);
        }

        // Pinned Toolbar Order Strip (reorder left/right or quick-unpin).
        if !prefs.pinned_styles.is_empty() {
            theme::card_label(ui, "Toolbar Order (Pinned Favorites)");
            theme::card(ui, |ui| {
                let avail = ui.available_width();
                let mut move_op: Option<(usize, isize)> = None;
                let mut remove_idx: Option<usize> = None;
                let pinned_len = prefs.pinned_styles.len();
                let gap = 6.0;
                let title_font = FontId::proportional(12.0);
                let max_chip_title_w = (avail - 110.0).clamp(60.0, 140.0);

                // Greedy row packing so pinned chips wrap strictly within `avail`
                // without pushing sibling cards off the right edge.
                let mut rows: Vec<Vec<(usize, String, String)>> = Vec::new();
                let mut cur_row: Vec<(usize, String, String)> = Vec::new();
                let mut cur_w = 0.0_f32;
                let extra_controls_w = if pinned_len > 1 { 88.0 } else { 70.0 };

                for (idx, style_id) in prefs.pinned_styles.iter().enumerate() {
                    let raw_title = store
                        .resolve_style(style_id)
                        .map(|d| d.title)
                        .unwrap_or_else(|| style_id.clone());
                    let fitted = theme::truncate_text_to_width(
                        ui.painter(),
                        &raw_title,
                        &title_font,
                        max_chip_title_w,
                    );
                    let text_w = ui
                        .painter()
                        .layout_no_wrap(fitted.clone(), title_font.clone(), theme::TEXT_PRIMARY)
                        .size()
                        .x;
                    let chip_w = (text_w + extra_controls_w).ceil();
                    let needed = if cur_row.is_empty() { chip_w } else { gap + chip_w };
                    if !cur_row.is_empty() && cur_w + needed > avail {
                        rows.push(std::mem::take(&mut cur_row));
                        cur_w = 0.0;
                    }
                    cur_w += if cur_row.is_empty() { chip_w } else { gap + chip_w };
                    cur_row.push((idx, style_id.clone(), fitted));
                }
                if !cur_row.is_empty() {
                    rows.push(cur_row);
                }

                for (r_idx, row) in rows.into_iter().enumerate() {
                    if r_idx > 0 {
                        ui.add_space(gap);
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (idx, style_id, title) in row {
                            let is_selected = prefs.selected_style == style_id;
                            Frame::NONE
                                .fill(if is_selected {
                                    Color32::from_rgb(42, 34, 62)
                                } else {
                                    theme::BG_SURFACE
                                })
                                .corner_radius(CornerRadius::same(8))
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if is_selected {
                                        theme::ACCENT_BRIGHT
                                    } else {
                                        theme::BORDER_CARD
                                    },
                                ))
                                .inner_margin(Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let (thumb_rect, _) = ui
                                            .allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                        self.paint_style_thumb(
                                            ctx,
                                            ui.painter(),
                                            store,
                                            &style_id,
                                            thumb_rect,
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(&title)
                                                        .size(12.0)
                                                        .color(theme::TEXT_PRIMARY),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Click to select pointer")
                                            .clicked()
                                        {
                                            actions.push(SettingsAction::SelectStyle(style_id));
                                        }

                                        let left_btn = ui.add_enabled(
                                            idx > 0,
                                            egui::Button::new(
                                                RichText::new("←").size(11.5).color(if idx > 0 {
                                                    theme::TEXT_SECONDARY
                                                } else {
                                                    theme::TEXT_MUTED
                                                }),
                                            )
                                            .frame(false),
                                        );
                                        if left_btn.on_hover_text("Move left in toolbar").clicked()
                                        {
                                            move_op = Some((idx, -1));
                                        }

                                        let right_btn = ui.add_enabled(
                                            idx + 1 < pinned_len,
                                            egui::Button::new(
                                                RichText::new("→").size(11.5).color(
                                                    if idx + 1 < pinned_len {
                                                        theme::TEXT_SECONDARY
                                                    } else {
                                                        theme::TEXT_MUTED
                                                    },
                                                ),
                                            )
                                            .frame(false),
                                        );
                                        if right_btn
                                            .on_hover_text("Move right in toolbar")
                                            .clicked()
                                        {
                                            move_op = Some((idx, 1));
                                        }

                                        if pinned_len > 1 {
                                            let unpin_btn = ui.add(
                                                egui::Button::new(
                                                    RichText::new("×")
                                                        .size(12.0)
                                                        .color(theme::TEXT_MUTED),
                                                )
                                                .frame(false),
                                            );
                                            if unpin_btn
                                                .on_hover_text("Unpin from toolbar")
                                                .clicked()
                                            {
                                                remove_idx = Some(idx);
                                            }
                                        }
                                    });
                                });
                        }
                    });
                }

                if let Some((idx, delta)) = move_op {
                    if move_pinned_style(&mut prefs.pinned_styles, idx, delta) {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                } else if let Some(idx) = remove_idx {
                    if prefs.pinned_styles.len() > 1 && idx < prefs.pinned_styles.len() {
                        prefs.pinned_styles.remove(idx);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                }
            });
            ui.add_space(12.0);
        }

        // Responsive Search, Filter & Custom PNG Import Bar.
        theme::card(ui, |ui| {
            let avail = ui.available_width();
            let filter_items = [
                (PointerFilter::All, "All"),
                (PointerFilter::Pinned, "Pinned"),
                (PointerFilter::Custom, "Custom"),
            ];
            let seg_w = theme::segmented_control_width(ui, &["All", "Pinned", "Custom"]);
            let clear_w = if self.pointer_search.is_empty() { 0.0 } else { 64.0 };
            let stack_filter = avail < seg_w + clear_w + 165.0;

            // Row 1: search + category filter.
            ui.horizontal(|ui| {
                let search_w = if stack_filter {
                    (avail - clear_w - 22.0).max(120.0)
                } else {
                    (avail - seg_w - clear_w - 36.0).clamp(120.0, 260.0)
                };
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

                if !stack_filter {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        theme::segmented_control(ui, &mut self.pointer_filter, &filter_items);
                    });
                }
            });
            if stack_filter {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    theme::segmented_control(ui, &mut self.pointer_filter, &filter_items);
                });
            }

            theme::card_divider(ui);

            // Row 2: custom PNG/WebP hand importer.
            let import_reserve = 136.0;
            let show_inline_hint = avail >= 560.0;
            ui.horizontal(|ui| {
                let name_w = if show_inline_hint {
                    (avail - import_reserve - 210.0).clamp(140.0, 220.0)
                } else {
                    (avail - import_reserve - 26.0).clamp(130.0, 260.0)
                };
                let name_edit = ui.add(
                    egui::TextEdit::singleline(&mut self.custom_name)
                        .hint_text("Custom hand name (optional)")
                        .desired_width(name_w)
                        .char_limit(MAX_CUSTOM_HAND_NAME_LEN)
                        .margin(Margin::symmetric(10, 6)),
                );
                let enter_import =
                    name_edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if show_inline_hint {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Transparent PNG / WebP")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let btn_clicked = theme::accent_button(ui, "+ Import PNG…")
                        .on_hover_text("Import a transparent PNG or WebP hand on a stick")
                        .clicked();
                    if btn_clicked || enter_import {
                        // Defer the OS file picker outside `egui::Context::run` / `WM_PAINT`
                        // to avoid Win32 re-entrant modal message loops.
                        let clean_name = sanitize_custom_hand_name(&self.custom_name);
                        actions.push(SettingsAction::BrowseCustomHand { name: clean_name });
                        self.custom_name.clear();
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
                    card_resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            true,
                            selected,
                            &desc.title,
                        )
                    });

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

                    let pending_delete = self
                        .pending_delete_custom
                        .as_ref()
                        .is_some_and(|(id, _)| id == &desc.id);
                    let hovered = card_resp.hovered()
                        || pin_resp.hovered()
                        || del_resp.as_ref().is_some_and(|r| r.hovered());

                    let bg = if pending_delete {
                        theme::DANGER_BG
                    } else if selected {
                        Color32::from_rgb(42, 34, 62)
                    } else if hovered {
                        theme::BG_SURFACE
                    } else {
                        theme::BG_CARD
                    };
                    let border = if pending_delete {
                        Stroke::new(1.5_f32, theme::DANGER)
                    } else if selected {
                        Stroke::new(1.5_f32, theme::ACCENT_BRIGHT)
                    } else if hovered {
                        Stroke::new(1.0_f32, theme::BORDER_STRONG)
                    } else {
                        Stroke::new(1.0_f32, theme::BORDER_CARD)
                    };

                    if card_resp.has_focus() {
                        theme::draw_focus_ring(ui.painter(), rect, 12);
                    }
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

                    // Dominant ink color swatch dot (shows what "Match the pointer" draws).
                    let swatch_center = Pos2::new(rect.right() - 14.0, rect.top() + 86.0);
                    let swatch_rect = Rect::from_center_size(swatch_center, Vec2::splat(14.0));
                    let swatch_col = Color32::from_rgb(
                        (desc.ink[0] * 255.0).round() as u8,
                        (desc.ink[1] * 255.0).round() as u8,
                        (desc.ink[2] * 255.0).round() as u8,
                    );
                    painter.circle_filled(swatch_center, 4.5, swatch_col);
                    painter.circle_stroke(
                        swatch_center,
                        4.5,
                        Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(255, 255, 255, 110),
                        ),
                    );
                    ui.interact(
                        swatch_rect,
                        ui.make_persistent_id(("ink_swatch", &desc.id)),
                        Sense::hover(),
                    )
                    .on_hover_text("Match-pointer ink color");

                    // Pointer title at bottom (pixel-measured ellipsis so wide names never clip).
                    let title_font = FontId::proportional(12.5);
                    let display_title = theme::truncate_text_to_width(
                        &painter,
                        &desc.title,
                        &title_font,
                        (card_w - 16.0).max(40.0),
                    );
                    painter.text(
                        Pos2::new(rect.center().x, rect.bottom() - 20.0),
                        egui::Align2::CENTER_CENTER,
                        &display_title,
                        title_font,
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
                    let card_kb = theme::is_keyboard_activated(ui, &card_resp);
                    let card_resp = card_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let card_resp = if display_title != desc.title {
                        card_resp.on_hover_text(&desc.title)
                    } else {
                        card_resp
                    };

                    if delete_clicked {
                        self.pending_delete_custom = Some((desc.id.clone(), desc.title.clone()));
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
                    } else if card_resp.clicked() || card_kb {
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
                let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 156.0), Sense::hover());
                let painter = ui.painter_at(rect);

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
                self.paint_style_thumb(ctx, &painter, store, &prefs.selected_style, thumb_rect);

                // Top-left "LIVE PREVIEW" pill (opaque backdrop so dots never bleed behind text).
                let badge_bg = Color32::from_rgba_unmultiplied(20, 20, 26, 220);
                let live_galley = painter.layout_no_wrap(
                    "LIVE PREVIEW".to_string(),
                    FontId::proportional(10.0),
                    theme::TEXT_MUTED,
                );
                let live_pill = Rect::from_min_size(
                    Pos2::new(rect.left() + 10.0, rect.top() + 10.0),
                    Vec2::new(live_galley.size().x + 14.0, 20.0),
                );
                painter.rect_filled(live_pill, CornerRadius::same(6), badge_bg);
                painter.rect_stroke(
                    live_pill,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                    StrokeKind::Inside,
                );
                painter.galley(
                    live_pill.center() - live_galley.size() * 0.5,
                    live_galley,
                    theme::TEXT_MUTED,
                );

                // Bottom-right size & style label pill.
                let caption_font = FontId::proportional(11.5);
                let caption_text = theme::truncate_text_to_width(
                    &painter,
                    &format!("{style_title}  •  {pct:.0}%"),
                    &caption_font,
                    (rect.width() - 36.0).max(80.0),
                );
                let cap_galley =
                    painter.layout_no_wrap(caption_text, caption_font, theme::TEXT_SECONDARY);
                let cap_size = Vec2::new(cap_galley.size().x + 16.0, 22.0);
                let cap_pill = Rect::from_min_size(
                    Pos2::new(rect.right() - 10.0 - cap_size.x, rect.bottom() - 10.0 - cap_size.y),
                    cap_size,
                );
                painter.rect_filled(cap_pill, CornerRadius::same(6), badge_bg);
                painter.rect_stroke(
                    cap_pill,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                    StrokeKind::Inside,
                );
                painter.galley(
                    cap_pill.center() - cap_galley.size() * 0.5,
                    cap_galley,
                    theme::TEXT_SECONDARY,
                );
            });

        ui.add_space(18.0);
        theme::card_label(ui, "Pointer");
        theme::card(ui, |ui| {
            let slider_w = (ui.available_width() * 0.36).clamp(130.0, 180.0);
            let badge_min_w = 58.0;
            let slider_group_w = slider_w + 10.0 + badge_min_w;
            theme::setting_row_wide(
                ui,
                "Pointer size",
                Some("Adjust how large the hand or laser dot appears on screen"),
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{pct:.0}%");
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.pointer_size,
                        POINTER_SIZE_MIN..=POINTER_SIZE_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
                    )
                    .changed()
                    {
                        prefs.pointer_size = clamp_pointer_size(prefs.pointer_size);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                ui.label(
                    RichText::new("Quick sizes:")
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
                for &(label, size_val, tip) in POINTER_SIZE_PRESETS {
                    let selected = (prefs.pointer_size - size_val).abs() < 0.005;
                    if preset_chip(ui, label, selected, tip) && !selected {
                        prefs.pointer_size = clamp_pointer_size(size_val);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                }
            });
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
            ui.add_enabled_ui(prefs.show_toolbar, |ui| {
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
                theme::card_divider(ui);
                theme::setting_row(
                    ui,
                    "Hide toolbar from screen capture",
                    Some("Keep the floating toolbar private during Zoom, Meet, or OBS screen shares (macOS & Windows)"),
                    |ui| {
                        if theme::toggle_switch(ui, &mut prefs.hide_toolbar_from_capture).changed() {
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    },
                );
            });
            #[cfg(target_os = "macos")]
            {
                theme::card_divider(ui);
                theme::setting_row(
                    ui,
                    "Show icon in Dock",
                    Some("Display Tappy in the macOS Dock and Cmd+Tab switcher (turn off to stay menu-bar-only)"),
                    |ui| {
                        if theme::toggle_switch(ui, &mut prefs.show_dock_icon).changed() {
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    },
                );
            }
        });
    }

    fn draw_drawing(
        &mut self,
        ctx: &egui::Context,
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

        self.draw_feedback_toast(ctx, ui);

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
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for &choice in InkChoice::ALL {
                    let selected = prefs.ink_choice == choice;
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            true,
                            selected,
                            choice.title(),
                        )
                    });
                    let painter = ui.painter();

                    if resp.has_focus() {
                        painter.circle_stroke(
                            rect.center(),
                            15.5,
                            Stroke::new(2.0_f32, theme::ACCENT_BRIGHT),
                        );
                    }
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

                    let kb_activate = theme::is_keyboard_activated(ui, &resp);
                    let resp = resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(choice.title());
                    if (resp.clicked() || kb_activate) && !selected {
                        prefs.ink_choice = choice;
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                }
            });

            ui.add_space(12.0);

            // Live ink stroke preview strip reflecting current pen thickness & highlighter mode.
            Frame::NONE
                .fill(theme::BG_INPUT)
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .show(ui, |ui| {
                    let w = ui.available_width();
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 48.0), Sense::hover());
                    let painter = ui.painter_at(rect);
                    let mut pts = Vec::with_capacity(28);
                    let x0 = rect.left() + 24.0;
                    let x1 = rect.right() - 28.0;
                    for i in 0..=26 {
                        let t = i as f32 / 26.0;
                        let x = x0 + (x1 - x0) * t;
                        let y = rect.center().y + (t * std::f32::consts::TAU * 1.15).sin() * 9.0;
                        pts.push(Pos2::new(x, y));
                    }
                    let scale = prefs
                        .pen_width_scale
                        .clamp(PEN_WIDTH_SCALE_MIN, PEN_WIDTH_SCALE_MAX);
                    if prefs.highlighter_mode {
                        let hl_w = (12.0 * scale).clamp(8.0, 22.0);
                        painter.add(Shape::line(
                            pts,
                            Stroke::new(
                                hl_w,
                                Color32::from_rgba_unmultiplied(
                                    ink_col.r(),
                                    ink_col.g(),
                                    ink_col.b(),
                                    105,
                                ),
                            ),
                        ));
                        let tag = painter.layout_no_wrap(
                            "HIGHLIGHTER".to_string(),
                            FontId::proportional(9.5),
                            theme::TEXT_MUTED,
                        );
                        let pill_rect = Rect::from_min_size(
                            Pos2::new(rect.left() + 8.0, rect.top() + 6.0),
                            Vec2::new(tag.size().x + 10.0, 16.0),
                        );
                        painter.rect_filled(
                            pill_rect,
                            CornerRadius::same(5),
                            Color32::from_rgba_unmultiplied(20, 20, 26, 210),
                        );
                        painter.galley(
                            pill_rect.center() - tag.size() * 0.5,
                            tag,
                            theme::TEXT_MUTED,
                        );
                    } else {
                        let core_w = (3.8 * scale).clamp(2.0, 9.5);
                        let glow_w = (core_w * 2.3).clamp(5.0, 18.0);
                        painter.add(Shape::line(
                            pts.clone(),
                            Stroke::new(
                                glow_w,
                                Color32::from_rgba_unmultiplied(
                                    ink_col.r(),
                                    ink_col.g(),
                                    ink_col.b(),
                                    42,
                                ),
                            ),
                        ));
                        painter.add(Shape::line(pts.clone(), Stroke::new(core_w, ink_col)));
                        // Arrowhead scaled with pen thickness.
                        if let (Some(&prev), Some(&tip)) = (pts.get(pts.len() - 2), pts.last()) {
                            let dir = (tip - prev).normalized();
                            let perp = Vec2::new(-dir.y, dir.x);
                            let head_len = (9.5 + core_w * 0.6).clamp(9.0, 15.0);
                            let head_half_w = (5.2 + core_w * 0.35).clamp(5.0, 9.0);
                            let head = vec![
                                tip + dir * 2.0,
                                tip - dir * head_len + perp * head_half_w,
                                tip - dir * head_len - perp * head_half_w,
                            ];
                            painter.add(Shape::convex_polygon(head, ink_col, Stroke::NONE));
                        }
                    }
                });
        });

        ui.add_space(18.0);
        theme::card_label(ui, "Stroke, Eraser & Typewriter Feel");
        theme::card(ui, |ui| {
            let slider_w = (ui.available_width() * 0.34).clamp(130.0, 175.0);
            let badge_min_w = 58.0;
            let slider_group_w = slider_w + 10.0 + badge_min_w;
            theme::setting_row_wide(
                ui,
                "Pen thickness",
                Some("Scale stroke width for dense code or large presentation slides"),
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{:.0}%", prefs.pen_width_scale * 100.0);
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.pen_width_scale,
                        PEN_WIDTH_SCALE_MIN..=PEN_WIDTH_SCALE_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
                    )
                    .changed()
                    {
                        prefs.pen_width_scale = clamp_pen_width_scale(prefs.pen_width_scale);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row_wide(
                ui,
                "Eraser radius",
                Some("Reach of the selective eraser cursor (also resizable with scroll wheel)"),
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{:.0} px", prefs.eraser_radius);
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.eraser_radius,
                        ERASER_RADIUS_MIN..=ERASER_RADIUS_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
                    )
                    .changed()
                    {
                        prefs.eraser_radius = clamp_eraser_radius(prefs.eraser_radius);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row_wide(
                ui,
                "Typewriter text size",
                Some("Scale newly typed strips for compact callouts or big slide banners"),
                slider_group_w,
                440.0,
                |ui| {
                    let label = format!("{:.0}%", prefs.typewriter_scale * 100.0);
                    if theme::slider_with_value(
                        ui,
                        &mut prefs.typewriter_scale,
                        TYPEWRITER_SCALE_MIN..=TYPEWRITER_SCALE_MAX,
                        slider_w,
                        &label,
                        badge_min_w,
                    )
                    .changed()
                    {
                        prefs.typewriter_scale = clamp_typewriter_scale(prefs.typewriter_scale);
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Smart Shapes (hold still to snap)",
                Some("Pause briefly before releasing a rough line, circle, or box to snap it crisp"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.smart_shapes).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
            theme::card_divider(ui);
            theme::setting_row(
                ui,
                "Visual tap ripples",
                Some("Show an expanding colored ring pulse on screen when tapping"),
                |ui| {
                    if theme::toggle_switch(ui, &mut prefs.tap_ripples).changed() {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                },
            );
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
                let badge_min_w = 58.0;
                let slider_group_w = slider_w + 10.0 + badge_min_w;
                theme::setting_row_wide(
                    ui,
                    "Fade duration",
                    Some("How long strokes remain visible after you finish drawing"),
                    slider_group_w,
                    440.0,
                    |ui| {
                        let shown_seconds = if prefs.fade_seconds > FADE_SECONDS_MAX {
                            prefs.fade_seconds
                        } else {
                            fade_f32 as f64
                        };
                        let label = format!("{:.1} s", shown_seconds);
                        if theme::slider_with_value(
                            ui,
                            &mut fade_f32,
                            FADE_SECONDS_MIN as f32..=FADE_SECONDS_MAX as f32,
                            slider_w,
                            &label,
                            badge_min_w,
                        )
                        .changed()
                        {
                            prefs.fade_seconds = clamp_fade_seconds(fade_f32);
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    },
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    ui.label(
                        RichText::new("Presets:")
                            .size(11.5)
                            .color(theme::TEXT_MUTED),
                    );
                    for &(label, secs) in FADE_DURATION_PRESETS {
                        let selected = (prefs.fade_seconds - secs).abs() < 0.05;
                        let tip = format!("Fade strokes after {label}");
                        if preset_chip(ui, label, selected, &tip) && !selected {
                            prefs.fade_seconds = secs;
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    }
                });
            }
            if prefs.hold_annotations {
                ui.add_space(8.0);
                let avail = ui.available_width();
                let btn_reserve = 112.0;
                if avail < btn_reserve + 200.0 {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(
                                "Note: \"Hold drawings & typed text\" is enabled in Presentation, so strokes currently stay pinned regardless of fade duration.",
                            )
                            .size(11.5)
                            .color(theme::WARNING),
                        );
                        ui.add_space(6.0);
                        if theme::secondary_button(ui, "Disable Hold").clicked() {
                            prefs.hold_annotations = false;
                            self.set_feedback("Hold annotations turned off.", false);
                            actions.push(SettingsAction::PreferencesChanged);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_max_width((avail - btn_reserve - 12.0).max(160.0));
                            ui.label(
                                RichText::new(
                                    "Note: \"Hold drawings & typed text\" is enabled in Presentation, so strokes currently stay pinned regardless of fade duration.",
                                )
                                .size(11.5)
                                .color(theme::WARNING),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::secondary_button(ui, "Disable Hold").clicked() {
                                prefs.hold_annotations = false;
                                self.set_feedback("Hold annotations turned off.", false);
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                        });
                    });
                }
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
                        "Tips: {} for arrow · Shift+drag for straight line · Shift+{} for box · Pause mid-stroke for Smart Shapes · {}+drag a typed strip to move it.",
                        theme::arrow_drag_shortcut(),
                        theme::arrow_drag_shortcut(),
                        if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" },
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
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::RadioButton,
                            true,
                            selected,
                            choice.title(),
                        )
                    });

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

                    if resp.has_focus() {
                        theme::draw_focus_ring(ui.painter(), rect, 10);
                    }
                    let painter = ui.painter_at(rect);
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

                    // Right play circle icon.
                    let play_center = Pos2::new(rect.right() - 20.0, rect.center().y);
                    let text_x = if selected {
                        rect.left() + 25.0
                    } else {
                        rect.left() + 14.0
                    };
                    let title_font = FontId::proportional(13.0);
                    let max_text_w = (play_center.x - 16.0 - text_x).max(20.0);
                    let fitted_title = theme::truncate_text_to_width(
                        &painter,
                        choice.title(),
                        &title_font,
                        max_text_w,
                    );
                    painter.text(
                        Pos2::new(text_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &fitted_title,
                        title_font,
                        if selected {
                            Color32::WHITE
                        } else {
                            theme::TEXT_PRIMARY
                        },
                    );
                    painter.circle_filled(
                        play_center,
                        11.0,
                        if selected {
                            theme::ACCENT_FILL
                        } else if resp.hovered() {
                            theme::BG_SURFACE_HOVER
                        } else {
                            theme::BG_SURFACE
                        },
                    );
                    theme::paint_play_triangle(
                        &painter,
                        play_center + Vec2::new(1.0, 0.0),
                        7.0,
                        if selected || resp.hovered() {
                            Color32::WHITE
                        } else {
                            theme::TEXT_SECONDARY
                        },
                    );

                    let kb_activate = theme::is_keyboard_activated(ui, &resp);
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() || kb_activate {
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
                    theme::ACCENT_SOFT,
                );
                ui.painter().rect_stroke(
                    icon_rect,
                    CornerRadius::same(16),
                    Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                    StrokeKind::Inside,
                );
                self.paint_style_thumb(ctx, ui.painter(), store, &prefs.selected_style, icon_rect.shrink(6.0));

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Tappy")
                                .size(19.0)
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        );
                        theme::pill(
                            ui,
                            &format!("v{}", env!("CARGO_PKG_VERSION")),
                            theme::ACCENT_SOFT,
                            theme::ACCENT_BORDER,
                            theme::ACCENT_BRIGHT,
                            11.5,
                        );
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
        let cli_cmd = "tappy toggle | on | off | clear | click-through [on|off|toggle] | hold [on|off] | spotlight [on|off] | spotlight-shape [circle|slit|rect|next] | spotlight-pin [on|off] | add-stop [caption] | next-stop | prev-stop | clear-stops | export-png [path] | eraser [on|off] | undo | redo | save-board [name] | load-board <name> | delete-board <name> | style <id> | sound <on|off|toggle> | type <text> | settings";
        let cli_groups = [
            (
                "Overlay",
                "toggle | on | off | clear | click-through [on|off|toggle] | settings",
            ),
            (
                "Spotlight",
                "spotlight [on|off] | spotlight-shape [circle|slit|rect|next] | spotlight-pin [on|off]",
            ),
            (
                "Annotations",
                "hold [on|off] | eraser [on|off] | undo | redo | type <text> | export-png [path]",
            ),
            (
                "Stage & Boards",
                "add-stop [caption] | next-stop | prev-stop | clear-stops | save-board [name] | load-board <name> | delete-board <name>",
            ),
            ("Style & Sound", "style <id> | sound <on|off|toggle>"),
        ];
        theme::card(ui, |ui| {
            let cli_avail = ui.available_width();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((cli_avail - 108.0).max(160.0));
                    ui.label(
                        RichText::new("Control Tappy from scripts, URLs (tappy://), or Stream Deck")
                            .size(12.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let copied = self
                        .copied_cli_target
                        .is_some_and(|(tgt, t)| tgt.is_none() && t.elapsed() < Duration::from_secs(2));
                    if copied {
                        ctx.request_repaint_after(Duration::from_millis(200));
                    }
                    let lbl = if copied { "Copied!" } else { "Copy All" };
                    if theme::secondary_button(ui, lbl).clicked() {
                        ctx.copy_text(cli_cmd.to_string());
                        self.copied_cli_target = Some((None, Instant::now()));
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
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (idx, (group, cmds)) in cli_groups.iter().enumerate() {
                        if idx > 0 {
                            theme::card_divider(ui);
                        }
                        let full_group_cmd = format!("tappy {cmds}");
                        let group_copied = self.copied_cli_target.is_some_and(|(tgt, t)| {
                            tgt == Some(idx) && t.elapsed() < Duration::from_secs(2)
                        });
                        if group_copied {
                            ctx.request_repaint_after(Duration::from_millis(200));
                        }
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(group.to_uppercase())
                                    .size(10.0)
                                    .strong()
                                    .color(theme::TEXT_MUTED),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let copy_lbl = if group_copied { "Copied!" } else { "Copy" };
                                let btn = egui::Button::new(
                                    RichText::new(copy_lbl)
                                        .size(11.0)
                                        .color(if group_copied {
                                            theme::SUCCESS
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                )
                                .fill(theme::BG_SURFACE)
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if group_copied {
                                        theme::SUCCESS
                                    } else {
                                        theme::BORDER_CARD
                                    },
                                ))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(0.0, 20.0));
                                let resp = ui
                                    .add(btn)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(format!("Copy {group} CLI commands"));
                                if resp.has_focus() {
                                    theme::draw_focus_ring(ui.painter(), resp.rect, 6);
                                }
                                if resp.clicked() {
                                    ctx.copy_text(full_group_cmd.clone());
                                    self.copied_cli_target = Some((Some(idx), Instant::now()));
                                }
                            });
                        });
                        ui.label(
                            RichText::new(&full_group_cmd)
                                .monospace()
                                .size(11.5)
                                .color(theme::ACCENT_BRIGHT),
                        );
                    }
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
        } else {
            let label = store
                .resolve_style(style_id)
                .map(|d| d.title)
                .unwrap_or_else(|| style_id.to_string());
            theme::paint_style_fallback_monogram(painter, rect, &label);
        }
    }
}

/// Moves a pinned toolbar style at `index` left (`delta < 0`) or right (`delta > 0`),
/// returning `true` if the order changed.
pub fn move_pinned_style(pinned: &mut [String], index: usize, delta: isize) -> bool {
    if index >= pinned.len() || delta == 0 {
        return false;
    }
    let target = index as isize + delta;
    if target < 0 || target >= pinned.len() as isize {
        return false;
    }
    pinned.swap(index, target as usize);
    true
}

/// Maps an `egui::Key` captured during live shortcut recording to its canonical hotkey token name.
pub fn egui_key_to_hotkey_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key;
    match key {
        Key::A => Some("A"),
        Key::B => Some("B"),
        Key::C => Some("C"),
        Key::D => Some("D"),
        Key::E => Some("E"),
        Key::F => Some("F"),
        Key::G => Some("G"),
        Key::H => Some("H"),
        Key::I => Some("I"),
        Key::J => Some("J"),
        Key::K => Some("K"),
        Key::L => Some("L"),
        Key::M => Some("M"),
        Key::N => Some("N"),
        Key::O => Some("O"),
        Key::P => Some("P"),
        Key::Q => Some("Q"),
        Key::R => Some("R"),
        Key::S => Some("S"),
        Key::T => Some("T"),
        Key::U => Some("U"),
        Key::V => Some("V"),
        Key::W => Some("W"),
        Key::X => Some("X"),
        Key::Y => Some("Y"),
        Key::Z => Some("Z"),
        Key::Num0 => Some("0"),
        Key::Num1 => Some("1"),
        Key::Num2 => Some("2"),
        Key::Num3 => Some("3"),
        Key::Num4 => Some("4"),
        Key::Num5 => Some("5"),
        Key::Num6 => Some("6"),
        Key::Num7 => Some("7"),
        Key::Num8 => Some("8"),
        Key::Num9 => Some("9"),
        Key::F1 => Some("F1"),
        Key::F2 => Some("F2"),
        Key::F3 => Some("F3"),
        Key::F4 => Some("F4"),
        Key::F5 => Some("F5"),
        Key::F6 => Some("F6"),
        Key::F7 => Some("F7"),
        Key::F8 => Some("F8"),
        Key::F9 => Some("F9"),
        Key::F10 => Some("F10"),
        Key::F11 => Some("F11"),
        Key::F12 => Some("F12"),
        Key::F13 => Some("F13"),
        Key::F14 => Some("F14"),
        Key::F15 => Some("F15"),
        Key::F16 => Some("F16"),
        Key::F17 => Some("F17"),
        Key::F18 => Some("F18"),
        Key::F19 => Some("F19"),
        Key::F20 => Some("F20"),
        Key::Space => Some("SPACE"),
        Key::Enter => Some("ENTER"),
        Key::Tab => Some("TAB"),
        Key::Escape => Some("ESC"),
        Key::Backspace => Some("BACKSPACE"),
        Key::Delete => Some("DELETE"),
        Key::Insert => Some("INSERT"),
        Key::Home => Some("HOME"),
        Key::End => Some("END"),
        Key::PageUp => Some("PAGEUP"),
        Key::PageDown => Some("PAGEDOWN"),
        Key::ArrowUp => Some("UP"),
        Key::ArrowDown => Some("DOWN"),
        Key::ArrowLeft => Some("LEFT"),
        Key::ArrowRight => Some("RIGHT"),
        Key::Minus => Some("-"),
        Key::Equals => Some("="),
        Key::OpenBracket => Some("["),
        Key::CloseBracket => Some("]"),
        Key::Backslash => Some("\\"),
        Key::Semicolon => Some(";"),
        Key::Quote => Some("'"),
        Key::Comma => Some(","),
        Key::Period => Some("."),
        Key::Slash => Some("/"),
        Key::Backtick => Some("`"),
        _ => None,
    }
}

/// Validates a draft shortcut edit against `hotkeys::canonical_key_name`,
/// modifier requirements, and the other shortcut (`other`) to prevent conflicts.
pub fn validate_shortcut_edit(
    target: ShortcutTarget,
    draft: &Shortcut,
    other: &Shortcut,
) -> Result<Shortcut, String> {
    let raw_key = draft.key.trim();
    if raw_key.is_empty() {
        return Err("Enter a key (e.g. H, X, F8, Space).".to_string());
    }
    let Some(canonical) = hotkeys::canonical_key_name(raw_key) else {
        return Err(format!(
            "\"{}\" is not a supported hotkey. Try A–Z, 0–9, F1–F20, or Space.",
            raw_key.to_ascii_uppercase()
        ));
    };
    let normalized = Shortcut {
        ctrl: draft.ctrl,
        alt: draft.alt,
        shift: draft.shift,
        meta: draft.meta,
        key: canonical.to_string(),
    };
    if !(normalized.ctrl || normalized.alt || normalized.shift || normalized.meta) {
        return Err("Select at least one modifier key so normal typing isn't captured.".to_string());
    }
    let (toggle, clear) = match target {
        ShortcutTarget::Toggle => (&normalized, other),
        ShortcutTarget::Clear => (other, &normalized),
    };
    if hotkeys::shortcuts_conflict(toggle, clear) {
        return Err("Shortcut conflicts with the other global shortcut.".to_string());
    }
    Ok(normalized)
}

fn modifier_pill(ui: &mut egui::Ui, label: &str, active: &mut bool) -> bool {
    let bg = if *active {
        theme::ACCENT_FILL
    } else {
        theme::BG_SURFACE
    };
    let text_col = if *active {
        Color32::WHITE
    } else {
        theme::TEXT_SECONDARY
    };
    let stroke = if *active {
        Stroke::new(1.0_f32, theme::ACCENT_BRIGHT)
    } else {
        Stroke::new(1.0_f32, theme::BORDER_CARD)
    };
    let btn = egui::Button::new(RichText::new(label).size(12.0).strong().color(text_col))
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(0.0, 26.0));
    let resp = ui
        .add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.has_focus() {
        theme::draw_focus_ring(ui.painter(), resp.rect, 7);
    }
    let kb = theme::is_keyboard_activated(ui, &resp);
    if resp.clicked() || kb {
        *active = !*active;
        true
    } else {
        false
    }
}

/// Compact 1-click preset chip with consistent WCAG AA contrast, focus ring, and keyboard support.
fn preset_chip(ui: &mut egui::Ui, label: &str, selected: bool, tip: &str) -> bool {
    let bg = if selected {
        theme::ACCENT_FILL
    } else {
        theme::BG_SURFACE
    };
    let text_col = if selected {
        Color32::WHITE
    } else {
        theme::TEXT_SECONDARY
    };
    let stroke = if selected {
        Stroke::new(1.0_f32, theme::ACCENT_BRIGHT)
    } else {
        Stroke::new(1.0_f32, theme::BORDER_CARD)
    };
    let btn = egui::Button::new(RichText::new(label).size(11.5).strong().color(text_col))
        .fill(bg)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .min_size(Vec2::new(32.0, 24.0));
    let resp = ui
        .add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, label)
    });
    if resp.has_focus() {
        theme::draw_focus_ring(ui.painter(), resp.rect, 7);
    }
    let kb = theme::is_keyboard_activated(ui, &resp);
    resp.clicked() || kb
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

/// Checks toggle and clear shortcuts for misconfigurations (empty/unsupported key,
/// missing modifier, or conflicting duplicates including key aliases).
pub fn validate_shortcuts(toggle: &Shortcut, clear: &Shortcut) -> Vec<String> {
    let mut warnings = Vec::new();
    let check_single = |label: &str, sc: &Shortcut, out: &mut Vec<String>| {
        if sc.key.trim().is_empty() {
            out.push(format!("{label} shortcut has no key assigned."));
        } else if !hotkeys::is_valid_shortcut(sc) {
            out.push(format!(
                "{label} shortcut ({}) is not a supported hotkey.",
                sc.key
            ));
        } else if !(sc.ctrl || sc.alt || sc.shift || sc.meta) {
            out.push(format!(
                "{label} shortcut ({}) should include at least one modifier key.",
                sc.key
            ));
        }
    };
    check_single("Toggle", toggle, &mut warnings);
    check_single("Clear", clear, &mut warnings);

    if hotkeys::shortcuts_conflict(toggle, clear) {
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

fn clamp_pen_width_scale(val: f32) -> f32 {
    ((val * 20.0).round() / 20.0).clamp(PEN_WIDTH_SCALE_MIN, PEN_WIDTH_SCALE_MAX)
}

fn clamp_eraser_radius(val: f32) -> f32 {
    ((val / 2.0).round() * 2.0).clamp(ERASER_RADIUS_MIN, ERASER_RADIUS_MAX)
}

fn clamp_typewriter_scale(val: f32) -> f32 {
    ((val * 20.0).round() / 20.0).clamp(TYPEWRITER_SCALE_MIN, TYPEWRITER_SCALE_MAX)
}

#[cfg(test)]
pub fn truncate_card_title(title: &str, max_chars: usize) -> String {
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

        assert_eq!(clamp_pen_width_scale(0.1), PEN_WIDTH_SCALE_MIN);
        assert_eq!(clamp_pen_width_scale(9.0), PEN_WIDTH_SCALE_MAX);
        assert!((clamp_pen_width_scale(1.03) - 1.05).abs() < 1e-6);

        assert_eq!(clamp_eraser_radius(1.0), ERASER_RADIUS_MIN);
        assert_eq!(clamp_eraser_radius(200.0), ERASER_RADIUS_MAX);
        assert_eq!(clamp_eraser_radius(23.1), 24.0);

        assert_eq!(clamp_typewriter_scale(0.1), TYPEWRITER_SCALE_MIN);
        assert_eq!(clamp_typewriter_scale(9.0), TYPEWRITER_SCALE_MAX);
        assert!((clamp_typewriter_scale(0.98) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn egui_key_mapping_and_alias_shortcut_conflicts() {
        assert_eq!(egui_key_to_hotkey_name(egui::Key::H), Some("H"));
        assert_eq!(egui_key_to_hotkey_name(egui::Key::F13), Some("F13"));
        assert_eq!(egui_key_to_hotkey_name(egui::Key::Enter), Some("ENTER"));
        assert_eq!(egui_key_to_hotkey_name(egui::Key::ArrowUp), Some("UP"));
        assert_eq!(egui_key_to_hotkey_name(egui::Key::Space), Some("SPACE"));
        assert_eq!(egui_key_to_hotkey_name(egui::Key::OpenBracket), Some("["));

        // Alias conflict: Return vs Enter must be caught by both validators.
        let toggle = Shortcut {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key: "Return".into(),
        };
        let clear = Shortcut {
            key: "Enter".into(),
            ..toggle.clone()
        };
        assert!(validate_shortcut_edit(ShortcutTarget::Toggle, &toggle, &clear).is_err());
        assert!(validate_shortcuts(&toggle, &clear)
            .iter()
            .any(|w| w.contains("identical")));

        // Unsupported key is surfaced by validate_shortcuts.
        let invalid = Shortcut {
            key: "NOPE_KEY".into(),
            ..toggle.clone()
        };
        assert!(validate_shortcuts(&invalid, &Shortcut::clear_default())
            .iter()
            .any(|w| w.contains("not a supported")));
    }

    #[test]
    fn truncate_card_title_adds_ellipsis_when_needed() {
        assert_eq!(truncate_card_title("Robot", 16), "Robot");
        assert_eq!(
            truncate_card_title("Very Long Custom Hand Name", 12),
            "Very Long C…"
        );
    }

    #[test]
    fn move_pinned_style_reorders_and_respects_bounds() {
        let mut pinned = vec!["lavender".into(), "robot".into(), "laser".into()];
        assert!(!move_pinned_style(&mut pinned, 0, -1));
        assert!(!move_pinned_style(&mut pinned, 2, 1));
        assert!(!move_pinned_style(&mut pinned, 9, -1));
        assert!(!move_pinned_style(&mut pinned, 1, 0));

        assert!(move_pinned_style(&mut pinned, 1, -1));
        assert_eq!(pinned, vec!["robot", "lavender", "laser"]);

        assert!(move_pinned_style(&mut pinned, 1, 1));
        assert_eq!(pinned, vec!["robot", "laser", "lavender"]);
    }

    #[test]
    fn validate_shortcut_edit_checks_key_validity_modifiers_and_conflicts() {
        let toggle = Shortcut::toggle_default();
        let clear = Shortcut::clear_default();

        // Valid custom shortcut normalizes key case.
        let draft = Shortcut {
            ctrl: true,
            alt: false,
            shift: true,
            meta: false,
            key: " f8 ".into(),
        };
        let ok = validate_shortcut_edit(ShortcutTarget::Toggle, &draft, &clear).unwrap();
        assert_eq!(ok.key, "F8");

        // Unsupported key rejected via hotkeys::is_valid_shortcut.
        let bogus = Shortcut {
            key: "NOT_A_KEY".into(),
            ..draft.clone()
        };
        assert!(validate_shortcut_edit(ShortcutTarget::Toggle, &bogus, &clear).is_err());

        // Missing modifier rejected.
        let bare = Shortcut {
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            key: "H".into(),
        };
        assert!(validate_shortcut_edit(ShortcutTarget::Toggle, &bare, &clear).is_err());

        // Duplicate with other shortcut rejected.
        assert!(validate_shortcut_edit(ShortcutTarget::Toggle, &clear, &clear).is_err());
        assert!(validate_shortcut_edit(ShortcutTarget::Clear, &toggle, &toggle).is_err());
    }

    #[test]
    fn keycap_combo_and_segmented_control_keep_ltr_order_inside_rtl_layout() {
        let ctx = egui::Context::default();
        let mut selected = 0usize;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(Vec2::new(80.0, 64.0), Sense::hover());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            theme::keycap_combo(ui, "⌃⌥H");
                            theme::segmented_control(
                                ui,
                                &mut selected,
                                &[(0, "First"), (1, "Second"), (2, "Third")],
                            );
                            theme::pill(
                                ui,
                                "6/8 pinned",
                                theme::ACCENT_SOFT,
                                theme::BORDER_CARD,
                                theme::ACCENT_BRIGHT,
                                12.0,
                            );
                            theme::value_badge(ui, "180 px", 58.0);
                        });
                    });
                });
            },
        );

        let find_x = |needle: &str| -> f32 {
            out.shapes
                .iter()
                .find_map(|cs| match &cs.shape {
                    Shape::Text(ts) if ts.galley.text() == needle => {
                        Some(ts.visual_bounding_rect().left())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing text shape {needle:?}"))
        };

        assert!(
            find_x("⌃") < find_x("⌥") && find_x("⌥") < find_x("H"),
            "keycap_combo tokens reversed inside right_to_left"
        );
        assert!(
            find_x("First") < find_x("Second") && find_x("Second") < find_x("Third"),
            "segmented_control items reversed inside right_to_left"
        );

        // Compact pills/badges must not stretch vertically to match the 64px tall row.
        for cs in &out.shapes {
            if let Shape::Rect(rs) = &cs.shape {
                if rs.fill == theme::ACCENT_SOFT {
                    assert!(
                        rs.rect.height() <= 30.0,
                        "pill stretched vertically to {:.1}px",
                        rs.rect.height()
                    );
                }
            }
        }
    }

    #[test]
    fn all_settings_sections_fit_without_horizontal_clipping_or_sidebar_overlap() {
        let mut prefs = Preferences::default();
        let mut store = AssetStore::new();

        for (w, h) in [(820.0_f32, 580.0_f32), (680.0_f32, 480.0_f32)] {
            for &sec in SettingsSection::ALL {
                let ctx = egui::Context::default();
                let mut ui_state = SettingsUi::new();
                ui_state.open_section(sec);

                let mut out = None;
                for _ in 0..2 {
                    out = Some(ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                            ..Default::default()
                        },
                        |ctx| {
                            ui_state.draw(ctx, &mut prefs, &mut store, false);
                        },
                    ));
                }
                let out = out.unwrap();

                let mut about_bottom: Option<f32> = None;
                let mut active_hdr_top: Option<f32> = None;
                let mut active_title_top: Option<f32> = None;
                let mut pinned_top: Option<f32> = None;

                for cs in &out.shapes {
                    if let Shape::Text(ts) = &cs.shape {
                        let bb = ts.visual_bounding_rect();
                        let txt = ts.galley.text();
                        if txt.is_empty() || !bb.is_finite() {
                            continue;
                        }
                        assert!(
                            bb.right() <= cs.clip_rect.right() + 2.0
                                && bb.left() >= cs.clip_rect.left() - 2.0
                                && bb.right() <= w + 1.0,
                            "[{sec:?} @ {w}x{h}] text clipped horizontally: {txt:?} bb={bb:?} clip={:?}",
                            cs.clip_rect
                        );
                        if bb.left() < 206.0 {
                            if txt == "About" {
                                about_bottom = Some(bb.bottom());
                            } else if txt == "ACTIVE POINTER" {
                                active_hdr_top = Some(bb.top());
                            } else if txt == "Lavender toy" {
                                active_title_top = Some(bb.top());
                            } else if txt.ends_with("pinned to toolbar") {
                                pinned_top = Some(bb.top());
                            }
                        }
                    }
                }

                let about_b = about_bottom.expect("About nav label present");
                let hdr_t = active_hdr_top.expect("ACTIVE POINTER header present");
                let title_t = active_title_top.expect("active pointer title present");
                let pin_t = pinned_top.expect("pinned count present");
                assert!(
                    hdr_t > about_b + 8.0,
                    "[{sec:?} @ {w}x{h}] sidebar footer overlaps About nav item (about_bottom={about_b:.1}, hdr_top={hdr_t:.1})"
                );
                assert!(
                    hdr_t < title_t && title_t < pin_t,
                    "[{sec:?} @ {w}x{h}] sidebar footer card text is out of vertical order: hdr={hdr_t:.1}, title={title_t:.1}, pinned={pin_t:.1}"
                );
            }
        }
    }

    #[test]
    fn settings_interactive_edge_states_fit_without_horizontal_clipping() {
        let mut store = AssetStore::new();

        // 1. General: shortcut editor open + recording + conflict swap + reset confirm + warning.
        {
            let mut prefs = Preferences::default();
            let ctx = egui::Context::default();
            let mut ui_state = SettingsUi::new();
            ui_state.open_section(SettingsSection::General);
            ui_state.editing_shortcut = Some(ShortcutTarget::Toggle);
            ui_state.recording_shortcut = true;
            ui_state.shortcut_draft = prefs.clear_shortcut.clone();
            ui_state.shortcut_error =
                Some("Shortcut conflicts with the other global shortcut.".into());
            ui_state.confirm_reset = true;
            ui_state.hotkey_warning =
                Some("Could not register toggle shortcut ⌃⌥H (already in use).".into());
            ui_state.set_feedback("Global shortcuts restored to defaults.", false);

            for (w, h) in [(820.0_f32, 580.0_f32), (680.0_f32, 480.0_f32)] {
                let mut out = None;
                for _ in 0..2 {
                    out = Some(ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h))),
                            ..Default::default()
                        },
                        |ctx| {
                            ui_state.draw(ctx, &mut prefs, &mut store, false);
                        },
                    ));
                }
                for cs in &out.unwrap().shapes {
                    if let Shape::Text(ts) = &cs.shape {
                        let bb = ts.visual_bounding_rect();
                        let txt = ts.galley.text();
                        if txt.is_empty() || !bb.is_finite() {
                            continue;
                        }
                        assert!(
                            bb.right() <= cs.clip_rect.right() + 2.0
                                && bb.left() >= cs.clip_rect.left() - 2.0
                                && bb.right() <= w + 1.0,
                            "[General edge @ {w}x{h}] text clipped: {txt:?} bb={bb:?} clip={:?}",
                            cs.clip_rect
                        );
                    }
                }
            }
        }

        // 2. Presentation: 24 long quick phrases + restore confirmation at narrow 680x480.
        {
            let mut prefs = Preferences {
                quick_phrases: (0..MAX_QUICK_PHRASES)
                    .map(|i| format!("Long presentation callout phrase #{i} — KEY TAKEAWAY"))
                    .collect(),
                hold_annotations: true,
                highlighter_mode: true,
                ..Preferences::default()
            };
            let ctx = egui::Context::default();
            let mut ui_state = SettingsUi::new();
            ui_state.open_section(SettingsSection::Presentation);
            ui_state.confirm_restore_phrases = true;

            let mut out = None;
            for _ in 0..2 {
                out = Some(ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(680.0, 480.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        ui_state.draw(ctx, &mut prefs, &mut store, true);
                    },
                ));
            }
            for cs in &out.unwrap().shapes {
                if let Shape::Text(ts) = &cs.shape {
                    let bb = ts.visual_bounding_rect();
                    let txt = ts.galley.text();
                    if txt.is_empty() || !bb.is_finite() {
                        continue;
                    }
                    assert!(
                        bb.right() <= cs.clip_rect.right() + 2.0
                            && bb.left() >= cs.clip_rect.left() - 2.0
                            && bb.right() <= 681.0,
                        "[Presentation 24 phrases @ 680x480] text clipped: {txt:?} bb={bb:?} clip={:?}",
                        cs.clip_rect
                    );
                }
            }
        }

        // 3. Pointers: pending custom hand delete confirmation banner + Drawing with hold + highlighter.
        {
            let mut prefs = Preferences {
                hold_annotations: true,
                highlighter_mode: true,
                ..Preferences::default()
            };
            let ctx = egui::Context::default();
            let mut ui_state = SettingsUi::new();
            ui_state.open_section(SettingsSection::Pointers);
            ui_state.pending_delete_custom =
                Some(("custom_neon".into(), "Super Long Custom Hand Name".into()));

            for sec in [SettingsSection::Pointers, SettingsSection::Drawing] {
                ui_state.section = sec;
                let mut out = None;
                for _ in 0..2 {
                    out = Some(ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(
                                Pos2::ZERO,
                                Vec2::new(680.0, 480.0),
                            )),
                            ..Default::default()
                        },
                        |ctx| {
                            ui_state.draw(ctx, &mut prefs, &mut store, true);
                        },
                    ));
                }
                for cs in &out.unwrap().shapes {
                    if let Shape::Text(ts) = &cs.shape {
                        let bb = ts.visual_bounding_rect();
                        let txt = ts.galley.text();
                        if txt.is_empty() || !bb.is_finite() {
                            continue;
                        }
                        assert!(
                            bb.right() <= cs.clip_rect.right() + 2.0
                                && bb.left() >= cs.clip_rect.left() - 2.0
                                && bb.right() <= 681.0,
                            "[{sec:?} edge @ 680x480] text clipped: {txt:?} bb={bb:?} clip={:?}",
                            cs.clip_rect
                        );
                    }
                }
            }
        }
    }

    fn collect_text_shapes<'a>(shape: &'a Shape, out: &mut Vec<(&'a str, Rect)>) {
        match shape {
            Shape::Text(ts) => out.push((ts.galley.text(), ts.visual_bounding_rect())),
            Shape::Vec(shapes) => {
                for s in shapes {
                    collect_text_shapes(s, out);
                }
            }
            _ => {}
        }
    }

    fn find_text_center(out: &egui::FullOutput, needle: &str) -> Pos2 {
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_text_shapes(&cs.shape, &mut texts);
        }
        texts
            .iter()
            .find_map(|&(txt, rect)| (txt == needle).then_some(rect.center()))
            .unwrap_or_else(|| {
                let sample: Vec<&str> = texts.iter().map(|(t, _)| *t).collect();
                panic!("expected rendered text {needle:?}; saw: {sample:?}")
            })
    }

    fn run_frame_with_events(
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
        ui_state: &mut SettingsUi,
        prefs: &mut Preferences,
        store: &mut AssetStore,
    ) -> (egui::FullOutput, Vec<SettingsAction>) {
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                modifiers,
                ..Default::default()
            },
            |ctx| {
                actions = ui_state.draw(ctx, prefs, store, true);
            },
        );
        (out, actions)
    }

    fn click_point(
        ctx: &egui::Context,
        size: Vec2,
        pos: Pos2,
        ui_state: &mut SettingsUi,
        prefs: &mut Preferences,
        store: &mut AssetStore,
    ) -> (egui::FullOutput, Vec<SettingsAction>) {
        let (_, mut all_actions) = run_frame_with_events(
            ctx,
            size,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            egui::Modifiers::NONE,
            ui_state,
            prefs,
            store,
        );
        let (out, release_actions) = run_frame_with_events(
            ctx,
            size,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
            ui_state,
            prefs,
            store,
        );
        all_actions.extend(release_actions);
        (out, all_actions)
    }

    #[test]
    fn interactive_shortcut_recording_and_conflict_swap() {
        let mut prefs = Preferences::default();
        let mut store = AssetStore::new();
        let ctx = egui::Context::default();
        let mut ui_state = SettingsUi::new();
        let size = Vec2::new(820.0, 580.0);

        ui_state.open_section(SettingsSection::General);
        ui_state.editing_shortcut = Some(ShortcutTarget::Toggle);
        ui_state.recording_shortcut = true;
        ui_state.shortcut_draft = prefs.toggle_shortcut.clone();

        // Inject Ctrl+Alt+X (which conflicts with default Clear shortcut).
        let mods = egui::Modifiers {
            ctrl: true,
            alt: true,
            ..Default::default()
        };
        let _ = run_frame_with_events(
            &ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::X,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: mods,
            }],
            mods,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );

        assert!(!ui_state.recording_shortcut, "recording should stop after capture");
        assert_eq!(ui_state.shortcut_draft.key, "X");
        assert!(ui_state.shortcut_draft.ctrl && ui_state.shortcut_draft.alt);
        assert!(
            ui_state
                .shortcut_error
                .as_deref()
                .is_some_and(|e| e.contains("conflicts")),
            "expected conflict error, got {:?}",
            ui_state.shortcut_error
        );

        // Render next frame to locate "Swap with Clear" and click it.
        let (out, _) = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let swap_pos = find_text_center(&out, "Swap with Clear");
        let (_, actions) = click_point(&ctx, size, swap_pos, &mut ui_state, &mut prefs, &mut store);

        assert_eq!(prefs.toggle_shortcut, Shortcut::clear_default());
        assert_eq!(prefs.clear_shortcut, Shortcut::toggle_default());
        assert!(ui_state.editing_shortcut.is_none());
        assert!(actions
            .iter()
            .any(|a| matches!(a, SettingsAction::PreferencesChanged)));
    }

    #[test]
    fn interactive_custom_hand_delete_cancel_and_confirm() {
        let mut prefs = Preferences::default();
        let mut store = AssetStore::new();
        let ctx = egui::Context::default();
        let mut ui_state = SettingsUi::new();
        let size = Vec2::new(820.0, 580.0);

        ui_state.open_section(SettingsSection::Pointers);
        ui_state.pending_delete_custom = Some(("custom_neon".into(), "Neon Hand".into()));

        // Step 1: Click Cancel -> clears pending state without emitting RemoveCustomHand.
        let (out, _) = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let cancel_pos = find_text_center(&out, "Cancel");
        let (_, actions) =
            click_point(&ctx, size, cancel_pos, &mut ui_state, &mut prefs, &mut store);
        assert!(ui_state.pending_delete_custom.is_none());
        assert!(!actions
            .iter()
            .any(|a| matches!(a, SettingsAction::RemoveCustomHand(_))));

        // Step 2: Re-arm and click Remove Hand -> emits RemoveCustomHand("custom_neon").
        ui_state.pending_delete_custom = Some(("custom_neon".into(), "Neon Hand".into()));
        let (out, _) = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let remove_pos = find_text_center(&out, "Remove Hand");
        let (_, actions) =
            click_point(&ctx, size, remove_pos, &mut ui_state, &mut prefs, &mut store);
        assert!(ui_state.pending_delete_custom.is_none());
        assert!(actions
            .iter()
            .any(|a| matches!(a, SettingsAction::RemoveCustomHand(id) if id == "custom_neon")));
    }

    #[test]
    fn interactive_sidebar_arrow_navigation() {
        let mut prefs = Preferences::default();
        let mut store = AssetStore::new();
        let ctx = egui::Context::default();
        let mut ui_state = SettingsUi::new();
        let size = Vec2::new(820.0, 580.0);

        ui_state.open_section(SettingsSection::General);
        // Warm up layout, then focus the General sidebar nav item.
        let _ = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        ctx.memory_mut(|m| {
            m.request_focus(egui::Id::new(("settings_nav", SettingsSection::General as u8)));
        });
        let _ = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );

        // Press ArrowDown -> advances from General to Presentation.
        let _ = run_frame_with_events(
            &ctx,
            size,
            vec![egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        assert_eq!(ui_state.section, SettingsSection::Presentation);
    }

    #[test]
    fn interactive_quick_preset_pills_update_preferences() {
        let mut prefs = Preferences::default();
        let mut store = AssetStore::new();
        let ctx = egui::Context::default();
        let mut ui_state = SettingsUi::new();
        let size = Vec2::new(680.0, 480.0);

        // Appearance: click "L" pointer size preset chip.
        ui_state.open_section(SettingsSection::Appearance);
        let _ = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let (out, _) = run_frame_with_events(
            &ctx,
            size,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let large_pos = find_text_center(&out, "L");
        let (_, actions) =
            click_point(&ctx, size, large_pos, &mut ui_state, &mut prefs, &mut store);
        assert!((prefs.pointer_size - 0.17).abs() < 1e-4);
        assert!(actions
            .iter()
            .any(|a| matches!(a, SettingsAction::PreferencesChanged)));

        // Drawing: click "5s" fade duration preset chip (fresh tall viewport keeps Fade card visible).
        let ctx_draw = egui::Context::default();
        let tall = Vec2::new(820.0, 1200.0);
        ui_state.open_section(SettingsSection::Drawing);
        let _ = run_frame_with_events(
            &ctx_draw,
            tall,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let (out, _) = run_frame_with_events(
            &ctx_draw,
            tall,
            vec![],
            egui::Modifiers::NONE,
            &mut ui_state,
            &mut prefs,
            &mut store,
        );
        let five_pos = find_text_center(&out, "5s");
        let (_, actions) =
            click_point(&ctx_draw, tall, five_pos, &mut ui_state, &mut prefs, &mut store);
        assert!((prefs.fade_seconds - 5.0).abs() < 1e-6);
        assert!(actions
            .iter()
            .any(|a| matches!(a, SettingsAction::PreferencesChanged)));
    }

    #[test]
    fn missing_custom_hand_thumbnail_paints_fallback_monogram() {
        let mut store = AssetStore::new();
        let ctx = egui::Context::default();
        let mut ui_state = SettingsUi::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    ui_state.paint_style_thumb(
                        ctx,
                        ui.painter(),
                        &mut store,
                        "missing_custom_hand",
                        rect,
                    );
                });
            },
        );

        let has_monogram = out.shapes.iter().any(|cs| match &cs.shape {
            Shape::Text(ts) => ts.galley.text() == "M",
            _ => false,
        });
        assert!(
            has_monogram,
            "expected fallback monogram 'M' when custom style texture is missing"
        );
    }
}
