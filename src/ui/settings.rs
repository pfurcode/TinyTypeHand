use crate::pointer_style::{AssetStore, StyleKind};
use crate::preferences::{
    InkChoice, InteractKey, Preferences, TapSoundChoice, MAX_PINNED, POINTER_SIZE_MAX,
    POINTER_SIZE_MIN,
};
use crate::ui::ThumbCache;
use egui::{Color32, CornerRadius, RichText, Sense, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Pointers,
    Appearance,
    Drawing,
    Sound,
    About,
}

impl SettingsSection {
    const ALL: &'static [Self] = &[
        Self::General,
        Self::Pointers,
        Self::Appearance,
        Self::Drawing,
        Self::Sound,
        Self::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Pointers => "Pointers",
            Self::Appearance => "Appearance",
            Self::Drawing => "Drawing",
            Self::Sound => "Sound",
            Self::About => "About",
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
    ResetAll,
}

pub struct SettingsUi {
    section: SettingsSection,
    thumbs: ThumbCache,
    custom_name: String,
    pub status_message: Option<String>,
}

impl SettingsUi {
    pub fn new() -> Self {
        Self {
            section: SettingsSection::General,
            thumbs: ThumbCache::new(),
            custom_name: String::new(),
            status_message: None,
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        prefs: &mut Preferences,
        store: &mut AssetStore,
        has_permission: bool,
    ) -> Vec<SettingsAction> {
        let mut actions = Vec::new();

        egui::SidePanel::left("settings_sidebar")
            .resizable(false)
            .exact_width(160.0)
            .show(ctx, |ui| {
                ui.add_space(12.0);
                ui.heading("TinyTypeHand");
                ui.add_space(12.0);
                for &sec in SettingsSection::ALL {
                    let selected = self.section == sec;
                    if ui
                        .selectable_label(selected, RichText::new(sec.title()).size(14.0))
                        .clicked()
                    {
                        self.section = sec;
                    }
                    ui.add_space(4.0);
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(8.0);
                match self.section {
                    SettingsSection::General => {
                        self.draw_general(ui, prefs, has_permission, &mut actions);
                    }
                    SettingsSection::Pointers => {
                        self.draw_pointers(ctx, ui, prefs, store, &mut actions);
                    }
                    SettingsSection::Appearance => {
                        self.draw_appearance(ui, prefs, &mut actions);
                    }
                    SettingsSection::Drawing => {
                        self.draw_drawing(ui, prefs, &mut actions);
                    }
                    SettingsSection::Sound => {
                        self.draw_sound(ui, prefs, &mut actions);
                    }
                    SettingsSection::About => {
                        self.draw_about(ui);
                    }
                }
            });
        });

        actions
    }

    fn draw_general(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        has_permission: bool,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.heading("General");
        ui.add_space(8.0);

        if !has_permission {
            egui::Frame::group(ui.style())
                .fill(Color32::from_rgba_unmultiplied(255, 159, 10, 35))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Accessibility permission is needed to intercept clicks and draw.");
                        if ui.button("Grant Permission…").clicked() {
                            actions.push(SettingsAction::RequestPermission);
                        }
                    });
                });
            ui.add_space(8.0);
        }

        ui.group(|ui| {
            ui.label(RichText::new("Shortcuts").strong());
            ui.horizontal(|ui| {
                ui.label("Toggle pointer:");
                ui.monospace(prefs.toggle_shortcut.display());
            });
            ui.horizontal(|ui| {
                ui.label("Clear drawing:");
                ui.monospace(prefs.clear_shortcut.display());
            });
            ui.horizontal(|ui| {
                ui.label("Clear & exit:");
                ui.monospace("Esc");
            });
        });

        ui.add_space(8.0);
        ui.group(|ui| {
            ui.label(RichText::new("Click-Through & Interact").strong());
            ui.horizontal(|ui| {
                ui.label("Hold to click through:");
                egui::ComboBox::from_id_salt("interact_key")
                    .selected_text(prefs.interact_key.title())
                    .show_ui(ui, |ui| {
                        for &key in InteractKey::ALL {
                            if ui
                                .selectable_value(&mut prefs.interact_key, key, key.title())
                                .changed()
                            {
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                        }
                    });
            });
            if ui
                .checkbox(
                    &mut prefs.interact_keeps_hand,
                    "Keep hand visible while clicking through",
                )
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
            if ui
                .checkbox(
                    &mut prefs.double_shift_click_through,
                    "Double-tap Shift to toggle click-through mode",
                )
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
        });

        ui.add_space(12.0);
        if ui.button("Reset All Settings").clicked() {
            actions.push(SettingsAction::ResetAll);
        }
    }

    fn draw_pointers(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        store: &mut AssetStore,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.heading("Pointers");
        ui.label(format!(
            "Click a pointer to select it. Pin up to {MAX_PINNED} pointers to the floating toolbar ({}/{} pinned).",
            prefs.pinned_styles.len(),
            MAX_PINNED
        ));
        ui.add_space(8.0);

        if let Some(ref msg) = self.status_message {
            ui.label(RichText::new(msg).color(Color32::from_rgb(130, 210, 150)));
            ui.add_space(4.0);
        }

        // Custom hand import bar.
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Custom hand:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.custom_name)
                        .hint_text("Optional name")
                        .desired_width(140.0),
                );
                if ui.button("Import PNG…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "webp"])
                        .pick_file()
                    {
                        actions.push(SettingsAction::ImportCustomHand {
                            path,
                            name: self.custom_name.clone(),
                        });
                        self.custom_name.clear();
                    }
                }
            });
        });

        ui.add_space(10.0);
        let styles = store.all_styles();
        let cols = 4;
        egui::Grid::new("pointers_grid")
            .spacing(Vec2::new(10.0, 10.0))
            .show(ui, |ui| {
                for (idx, desc) in styles.iter().enumerate() {
                    let selected = prefs.selected_style == desc.id;
                    let pinned = prefs.pinned_styles.iter().any(|p| p == &desc.id);

                    egui::Frame::group(ui.style())
                        .fill(if selected {
                            Color32::from_rgba_unmultiplied(135, 84, 242, 55)
                        } else {
                            Color32::from_gray(32)
                        })
                        .corner_radius(CornerRadius::same(10))
                        .show(ui, |ui| {
                            ui.set_width(116.0);
                            ui.vertical_centered(|ui| {
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::splat(64.0), Sense::click());
                                if desc.kind == StyleKind::Laser {
                                    ui.painter().circle_filled(
                                        rect.center(),
                                        14.0,
                                        Color32::from_rgba_unmultiplied(255, 40, 30, 80),
                                    );
                                    ui.painter().circle_filled(
                                        rect.center(),
                                        8.0,
                                        Color32::from_rgb(255, 40, 30),
                                    );
                                } else if let Some(tex) =
                                    self.thumbs.get_or_load(ctx, store, &desc.id)
                                {
                                    ui.painter().image(
                                        tex.id(),
                                        rect.shrink(4.0),
                                        egui::Rect::from_min_max(
                                            egui::pos2(0.0, 0.0),
                                            egui::pos2(1.0, 1.0),
                                        ),
                                        Color32::WHITE,
                                    );
                                }
                                if resp.clicked() {
                                    actions.push(SettingsAction::SelectStyle(desc.id.clone()));
                                }
                                ui.label(RichText::new(&desc.title).size(12.0));
                                ui.horizontal(|ui| {
                                    let pin_lbl = if pinned { "Pinned" } else { "Pin" };
                                    if ui.small_button(pin_lbl).clicked() {
                                        if pinned {
                                            if prefs.pinned_styles.len() > 1 {
                                                prefs.pinned_styles.retain(|p| p != &desc.id);
                                                actions.push(SettingsAction::PreferencesChanged);
                                            }
                                        } else if prefs.pinned_styles.len() < MAX_PINNED {
                                            prefs.pinned_styles.push(desc.id.clone());
                                            actions.push(SettingsAction::PreferencesChanged);
                                        } else {
                                            self.status_message = Some(format!(
                                                "You can pin at most {MAX_PINNED} pointers."
                                            ));
                                        }
                                    }
                                    if desc.kind == StyleKind::Custom
                                        && ui.small_button("Delete").clicked()
                                    {
                                        actions.push(SettingsAction::RemoveCustomHand(
                                            desc.id.clone(),
                                        ));
                                    }
                                });
                            });
                        });

                    if (idx + 1) % cols == 0 {
                        ui.end_row();
                    }
                }
            });
    }

    fn draw_appearance(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.heading("Appearance");
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Pointer size:");
                if ui
                    .add(
                        egui::Slider::new(&mut prefs.pointer_size, POINTER_SIZE_MIN..=POINTER_SIZE_MAX)
                            .show_value(false),
                    )
                    .changed()
                {
                    actions.push(SettingsAction::PreferencesChanged);
                }
                ui.label(format!("{:.0}%", prefs.pointer_size / 0.13 * 100.0));
            });
            if ui
                .checkbox(&mut prefs.show_shadow, "Drop shadow beneath pointer")
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
            if ui
                .checkbox(&mut prefs.show_toolbar, "Show floating bottom toolbar")
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
            if ui
                .checkbox(&mut prefs.show_ink_button, "Show ink color button in toolbar")
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
        });
    }

    fn draw_drawing(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.heading("Drawing");
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Ink color:");
                egui::ComboBox::from_id_salt("ink_choice")
                    .selected_text(prefs.ink_choice.title())
                    .show_ui(ui, |ui| {
                        for &choice in InkChoice::ALL {
                            if ui
                                .selectable_value(&mut prefs.ink_choice, choice, choice.title())
                                .changed()
                            {
                                actions.push(SettingsAction::PreferencesChanged);
                            }
                        }
                    });
            });
            ui.add_space(6.0);
            let mut keep = prefs.fade_seconds <= 0.0;
            if ui
                .checkbox(&mut keep, "Keep drawings until manually cleared")
                .changed()
            {
                prefs.fade_seconds = if keep { 0.0 } else { 3.0 };
                actions.push(SettingsAction::PreferencesChanged);
            }
            if !keep {
                ui.horizontal(|ui| {
                    ui.label("Fade after:");
                    if ui
                        .add(egui::Slider::new(&mut prefs.fade_seconds, 0.5..=15.0).suffix(" s"))
                        .changed()
                    {
                        actions.push(SettingsAction::PreferencesChanged);
                    }
                });
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(if cfg!(target_os = "macos") {
                    "Tip: Hold ⌘ Command while dragging to add an arrowhead."
                } else {
                    "Tip: Hold Ctrl while dragging to add an arrowhead."
                })
                .weak(),
            );
        });
    }

    fn draw_sound(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        actions: &mut Vec<SettingsAction>,
    ) {
        ui.heading("Sound");
        ui.add_space(8.0);
        ui.group(|ui| {
            if ui
                .checkbox(&mut prefs.hand_sound, "Play tap sound for hand pointers")
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
            if ui
                .checkbox(&mut prefs.laser_sound, "Play tap sound for laser dot")
                .changed()
            {
                actions.push(SettingsAction::PreferencesChanged);
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Tap sound effect:").strong());
            ui.add_space(4.0);
            for &choice in TapSoundChoice::ALL {
                ui.horizontal(|ui| {
                    if ui
                        .radio_value(&mut prefs.tap_sound, choice, choice.title())
                        .changed()
                    {
                        actions.push(SettingsAction::PreferencesChanged);
                        actions.push(SettingsAction::PreviewSound(choice));
                    }
                    if ui.small_button("▶").clicked() {
                        actions.push(SettingsAction::PreviewSound(choice));
                    }
                });
            }
        });
    }

    fn draw_about(&self, ui: &mut egui::Ui) {
        ui.heading("TinyTypeHand");
        ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
        ui.add_space(8.0);
        ui.label("A multiplatform Rust screen pointer, drawing, and live typewriter overlay — a tiny hand on a stick that points, taps, draws, and types on your screen.");
        ui.add_space(8.0);
        ui.label("Original artwork, sounds, and design from nilbuild/tinyhand (MIT License, Copyright © 2026 Kamran Ahmed).");
        ui.add_space(8.0);
        ui.label("CLI & Automation:");
        ui.monospace("tinytypehand toggle | on | off | clear | style <id> | sound <on|off|toggle> | type <text>");
    }
}
