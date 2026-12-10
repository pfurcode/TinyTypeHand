use crate::pointer_style::AssetStore;
use crate::preferences::{Preferences, Shortcut};
use crate::spotlight::SpotlightShape;
use std::cell::RefCell;
#[cfg(any(target_os = "linux", test))]
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use tray_icon::menu::accelerator::{Accelerator, Code, Modifiers};
#[cfg(target_os = "macos")]
use tray_icon::menu::{AboutMetadata, Icon as MenuIcon, Submenu};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    ClearInk,
    ToggleSound,
    ToggleHold,
    ToggleEraser,
    ToggleClickThrough,
    ToggleSpotlight,
    ToggleSpotlightPin,
    SetSpotlightShape(SpotlightShape),
    AddFocusStop,
    NextFocusStop,
    PrevFocusStop,
    ClearFocusStops,
    Undo,
    Redo,
    SaveBoard,
    ExportPng,
    PlayIntro,
    OpenTutorial,
    OpenSettings,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuState {
    pub active: bool,
    pub click_through: bool,
    pub hold_mode: bool,
    pub eraser_active: bool,
    pub spotlight_mode: bool,
    pub spotlight_pinned: bool,
    pub spotlight_shape: SpotlightShape,
    pub has_focus_stops: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl TrayMenuState {
    pub fn initial(prefs: &Preferences) -> Self {
        Self {
            active: false,
            click_through: false,
            hold_mode: prefs.hold_annotations,
            eraser_active: false,
            spotlight_mode: prefs.spotlight_enabled,
            spotlight_pinned: false,
            spotlight_shape: prefs.spotlight_shape,
            has_focus_stops: false,
            can_undo: false,
            can_redo: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrayAppliedState {
    active: bool,
    click_through: bool,
    double_shift_click_through: bool,
    hold_mode: bool,
    eraser_active: bool,
    spotlight_mode: bool,
    spotlight_pinned: bool,
    spotlight_shape: SpotlightShape,
    has_focus_stops: bool,
    can_undo: bool,
    can_redo: bool,
    sound_on: bool,
    toggle_label: String,
    clear_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrayStateDiff {
    icon_changed: bool,
    tooltip_changed: bool,
    toggle_label_changed: bool,
    clear_label_changed: bool,
    hold_changed: bool,
    eraser_changed: bool,
    click_through_changed: bool,
    spotlight_changed: bool,
    spotlight_pin_changed: bool,
    spotlight_shape_changed: bool,
    focus_stops_changed: bool,
    can_undo_changed: bool,
    can_redo_changed: bool,
    sound_changed: bool,
}

impl TrayAppliedState {
    fn from_inputs(state: TrayMenuState, prefs: &Preferences) -> Self {
        Self {
            active: state.active,
            click_through: state.click_through,
            double_shift_click_through: prefs.double_shift_click_through,
            hold_mode: state.hold_mode,
            eraser_active: state.eraser_active,
            spotlight_mode: state.spotlight_mode,
            spotlight_pinned: state.spotlight_pinned,
            spotlight_shape: state.spotlight_shape,
            has_focus_stops: state.has_focus_stops,
            can_undo: state.can_undo,
            can_redo: state.can_redo,
            sound_on: prefs.sound_enabled_for(&prefs.selected_style),
            toggle_label: format_toggle_label(state.active, &prefs.toggle_shortcut),
            clear_label: format_clear_label(&prefs.clear_shortcut),
        }
    }

    fn tooltip(&self) -> &'static str {
        tooltip_text_for(
            self.active,
            self.click_through,
            self.double_shift_click_through,
        )
    }

    fn diff(&self, next: &Self) -> TrayStateDiff {
        TrayStateDiff {
            icon_changed: self.active != next.active,
            tooltip_changed: self.tooltip() != next.tooltip(),
            toggle_label_changed: self.toggle_label != next.toggle_label,
            clear_label_changed: self.clear_label != next.clear_label,
            hold_changed: self.hold_mode != next.hold_mode,
            eraser_changed: self.eraser_active != next.eraser_active,
            click_through_changed: self.click_through != next.click_through,
            spotlight_changed: self.spotlight_mode != next.spotlight_mode,
            spotlight_pin_changed: self.spotlight_pinned != next.spotlight_pinned,
            spotlight_shape_changed: self.spotlight_shape != next.spotlight_shape,
            focus_stops_changed: self.has_focus_stops != next.has_focus_stops,
            can_undo_changed: self.can_undo != next.can_undo,
            can_redo_changed: self.can_redo != next.can_redo,
            sound_changed: self.sound_on != next.sound_on,
        }
    }
}

#[cfg(target_os = "macos")]
struct MacMenuBar {
    _menu: Menu,
    toggle_item: MenuItem,
    clear_item: MenuItem,
    hold_item: CheckMenuItem,
    eraser_item: CheckMenuItem,
    click_through_item: CheckMenuItem,
    sound_item: CheckMenuItem,
    undo_item: MenuItem,
    redo_item: MenuItem,
    spotlight_item: CheckMenuItem,
    spotlight_pin_item: CheckMenuItem,
    shape_circle_item: CheckMenuItem,
    shape_slit_item: CheckMenuItem,
    shape_rect_item: CheckMenuItem,
    next_stop_item: MenuItem,
    prev_stop_item: MenuItem,
    clear_stops_item: MenuItem,
    // Action IDs
    settings_id: MenuId,
    quit_id: MenuId,
    save_board_id: MenuId,
    export_png_id: MenuId,
    undo_id: MenuId,
    redo_id: MenuId,
    clear_id: MenuId,
    toggle_id: MenuId,
    hold_id: MenuId,
    eraser_id: MenuId,
    click_through_id: MenuId,
    sound_id: MenuId,
    spotlight_id: MenuId,
    spotlight_pin_id: MenuId,
    shape_circle_id: MenuId,
    shape_slit_id: MenuId,
    shape_rect_id: MenuId,
    add_stop_id: MenuId,
    next_stop_id: MenuId,
    prev_stop_id: MenuId,
    clear_stops_id: MenuId,
    intro_id: MenuId,
    tutorial_id: MenuId,
}

#[cfg(target_os = "macos")]
fn load_about_icon() -> Option<MenuIcon> {
    let img = image::load_from_memory(crate::platform::APP_ICON_PNG)
        .ok()?
        .to_rgba8();
    let resized = image::imageops::resize(&img, 128, 128, image::imageops::FilterType::Lanczos3);
    let (w, h) = resized.dimensions();
    MenuIcon::from_rgba(resized.into_raw(), w, h).ok()
}

#[cfg(target_os = "macos")]
impl MacMenuBar {
    fn new(initial: &TrayAppliedState) -> Self {
        let menu = Menu::new();

        // 1. Tappy (App Menu)
        let about_meta = AboutMetadata {
            name: Some("Tappy".into()),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            credits: Some(
                "A tiny hand on a stick that points, taps, draws, and types on your screen.".into(),
            ),
            icon: load_about_icon(),
            ..Default::default()
        };
        let settings_item = MenuItem::new(
            "Settings…",
            true,
            Some(Accelerator::new(Some(Modifiers::SUPER), Code::Comma)),
        );
        let quit_item = MenuItem::new(
            "Quit Tappy",
            true,
            Some(Accelerator::new(Some(Modifiers::SUPER), Code::KeyQ)),
        );
        let app_menu = Submenu::new("Tappy", true);
        let _ = app_menu.append_items(&[
            &PredefinedMenuItem::about(Some("About Tappy"), Some(about_meta)),
            &PredefinedMenuItem::separator(),
            &settings_item,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(Some("Hide Tappy")),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &quit_item,
        ]);

        // 2. File
        let save_board_item = MenuItem::new(
            "Save Current Board",
            true,
            Some(Accelerator::new(Some(Modifiers::SUPER), Code::KeyS)),
        );
        let export_png_item = MenuItem::new(
            "Export Annotations as PNG…",
            true,
            Some(Accelerator::new(
                Some(Modifiers::SUPER | Modifiers::SHIFT),
                Code::KeyE,
            )),
        );
        let file_menu = Submenu::new("File", true);
        let _ = file_menu.append_items(&[
            &save_board_item,
            &export_png_item,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::close_window(None),
        ]);

        // 3. Edit
        let undo_item = MenuItem::new("Undo Annotation", initial.can_undo, None);
        let redo_item = MenuItem::new("Redo Annotation", initial.can_redo, None);
        let clear_item = MenuItem::new(&initial.clear_label, true, None);
        let edit_menu = Submenu::new("Edit", true);
        let _ = edit_menu.append_items(&[
            &undo_item,
            &redo_item,
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
            &PredefinedMenuItem::separator(),
            &clear_item,
        ]);

        // 4. Pointer
        let toggle_item = MenuItem::new(&initial.toggle_label, true, None);
        let hold_item = CheckMenuItem::new("Hold Annotations", true, initial.hold_mode, None);
        let eraser_item = CheckMenuItem::new("Eraser Tool", true, initial.eraser_active, None);
        let click_through_item =
            CheckMenuItem::new("Click-Through Mode", true, initial.click_through, None);
        let sound_item = CheckMenuItem::new("Tap Sound", true, initial.sound_on, None);
        let pointer_menu = Submenu::new("Pointer", true);
        let _ = pointer_menu.append_items(&[
            &toggle_item,
            &PredefinedMenuItem::separator(),
            &hold_item,
            &eraser_item,
            &click_through_item,
            &PredefinedMenuItem::separator(),
            &sound_item,
        ]);

        // 5. Stage
        let spotlight_item =
            CheckMenuItem::new("Cursor Spotlight", true, initial.spotlight_mode, None);
        let spotlight_pin_item =
            CheckMenuItem::new("Pin Spotlight", true, initial.spotlight_pinned, None);
        let shape_circle_item = CheckMenuItem::new(
            "Circle",
            true,
            initial.spotlight_shape == SpotlightShape::Circle,
            None,
        );
        let shape_slit_item = CheckMenuItem::new(
            "Slit",
            true,
            initial.spotlight_shape == SpotlightShape::Slit,
            None,
        );
        let shape_rect_item = CheckMenuItem::new(
            "Rectangle",
            true,
            initial.spotlight_shape == SpotlightShape::Rect,
            None,
        );
        let shape_submenu = Submenu::new("Spotlight Shape", true);
        let _ = shape_submenu.append_items(&[&shape_circle_item, &shape_slit_item, &shape_rect_item]);

        let add_stop_item = MenuItem::new("Add Focus Stop", true, None);
        let next_stop_item = MenuItem::new("Next Focus Stop", initial.has_focus_stops, None);
        let prev_stop_item = MenuItem::new("Previous Focus Stop", initial.has_focus_stops, None);
        let clear_stops_item = MenuItem::new("Clear Focus Stops", initial.has_focus_stops, None);
        let stage_menu = Submenu::new("Stage", true);
        let _ = stage_menu.append_items(&[
            &spotlight_item,
            &spotlight_pin_item,
            &shape_submenu,
            &PredefinedMenuItem::separator(),
            &add_stop_item,
            &next_stop_item,
            &prev_stop_item,
            &clear_stops_item,
        ]);

        // 6. Window
        let window_menu = Submenu::new("Window", true);
        let _ = window_menu.append_items(&[
            &PredefinedMenuItem::minimize(None),
            &PredefinedMenuItem::maximize(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::bring_all_to_front(None),
        ]);

        // 7. Help
        let intro_item = MenuItem::new("Watch Intro Showcase", true, None);
        let tutorial_item = MenuItem::new("Tutorial & Controls…", true, None);
        let help_menu = Submenu::new("Help", true);
        let _ = help_menu.append_items(&[&intro_item, &tutorial_item]);

        let _ = menu.append_items(&[
            &app_menu,
            &file_menu,
            &edit_menu,
            &pointer_menu,
            &stage_menu,
            &window_menu,
            &help_menu,
        ]);

        menu.init_for_nsapp();
        window_menu.set_as_windows_menu_for_nsapp();
        help_menu.set_as_help_menu_for_nsapp();

        Self {
            _menu: menu,
            settings_id: settings_item.id().clone(),
            quit_id: quit_item.id().clone(),
            save_board_id: save_board_item.id().clone(),
            export_png_id: export_png_item.id().clone(),
            undo_id: undo_item.id().clone(),
            redo_id: redo_item.id().clone(),
            clear_id: clear_item.id().clone(),
            toggle_id: toggle_item.id().clone(),
            hold_id: hold_item.id().clone(),
            eraser_id: eraser_item.id().clone(),
            click_through_id: click_through_item.id().clone(),
            sound_id: sound_item.id().clone(),
            spotlight_id: spotlight_item.id().clone(),
            spotlight_pin_id: spotlight_pin_item.id().clone(),
            shape_circle_id: shape_circle_item.id().clone(),
            shape_slit_id: shape_slit_item.id().clone(),
            shape_rect_id: shape_rect_item.id().clone(),
            add_stop_id: add_stop_item.id().clone(),
            next_stop_id: next_stop_item.id().clone(),
            prev_stop_id: prev_stop_item.id().clone(),
            clear_stops_id: clear_stops_item.id().clone(),
            intro_id: intro_item.id().clone(),
            tutorial_id: tutorial_item.id().clone(),
            toggle_item,
            clear_item,
            hold_item,
            eraser_item,
            click_through_item,
            sound_item,
            undo_item,
            redo_item,
            spotlight_item,
            spotlight_pin_item,
            shape_circle_item,
            shape_slit_item,
            shape_rect_item,
            next_stop_item,
            prev_stop_item,
            clear_stops_item,
        }
    }

    fn update(&self, diff: &TrayStateDiff, next: &TrayAppliedState) {
        if diff.toggle_label_changed {
            self.toggle_item.set_text(&next.toggle_label);
        }
        if diff.clear_label_changed {
            self.clear_item.set_text(&next.clear_label);
        }
        if diff.hold_changed {
            self.hold_item.set_checked(next.hold_mode);
        }
        if diff.eraser_changed {
            self.eraser_item.set_checked(next.eraser_active);
        }
        if diff.click_through_changed {
            self.click_through_item.set_checked(next.click_through);
        }
        if diff.sound_changed {
            self.sound_item.set_checked(next.sound_on);
        }
        if diff.can_undo_changed {
            self.undo_item.set_enabled(next.can_undo);
        }
        if diff.can_redo_changed {
            self.redo_item.set_enabled(next.can_redo);
        }
        if diff.spotlight_changed {
            self.spotlight_item.set_checked(next.spotlight_mode);
        }
        if diff.spotlight_pin_changed {
            self.spotlight_pin_item.set_checked(next.spotlight_pinned);
        }
        if diff.spotlight_shape_changed {
            self.shape_circle_item
                .set_checked(next.spotlight_shape == SpotlightShape::Circle);
            self.shape_slit_item
                .set_checked(next.spotlight_shape == SpotlightShape::Slit);
            self.shape_rect_item
                .set_checked(next.spotlight_shape == SpotlightShape::Rect);
        }
        if diff.focus_stops_changed {
            self.next_stop_item.set_enabled(next.has_focus_stops);
            self.prev_stop_item.set_enabled(next.has_focus_stops);
            self.clear_stops_item.set_enabled(next.has_focus_stops);
        }
    }

    fn action_for_id(&self, id: &MenuId) -> Option<TrayAction> {
        if *id == self.toggle_id {
            Some(TrayAction::Toggle)
        } else if *id == self.clear_id {
            Some(TrayAction::ClearInk)
        } else if *id == self.hold_id {
            Some(TrayAction::ToggleHold)
        } else if *id == self.eraser_id {
            Some(TrayAction::ToggleEraser)
        } else if *id == self.click_through_id {
            Some(TrayAction::ToggleClickThrough)
        } else if *id == self.sound_id {
            Some(TrayAction::ToggleSound)
        } else if *id == self.undo_id {
            Some(TrayAction::Undo)
        } else if *id == self.redo_id {
            Some(TrayAction::Redo)
        } else if *id == self.spotlight_id {
            Some(TrayAction::ToggleSpotlight)
        } else if *id == self.spotlight_pin_id {
            Some(TrayAction::ToggleSpotlightPin)
        } else if *id == self.shape_circle_id {
            Some(TrayAction::SetSpotlightShape(SpotlightShape::Circle))
        } else if *id == self.shape_slit_id {
            Some(TrayAction::SetSpotlightShape(SpotlightShape::Slit))
        } else if *id == self.shape_rect_id {
            Some(TrayAction::SetSpotlightShape(SpotlightShape::Rect))
        } else if *id == self.add_stop_id {
            Some(TrayAction::AddFocusStop)
        } else if *id == self.next_stop_id {
            Some(TrayAction::NextFocusStop)
        } else if *id == self.prev_stop_id {
            Some(TrayAction::PrevFocusStop)
        } else if *id == self.clear_stops_id {
            Some(TrayAction::ClearFocusStops)
        } else if *id == self.save_board_id {
            Some(TrayAction::SaveBoard)
        } else if *id == self.export_png_id {
            Some(TrayAction::ExportPng)
        } else if *id == self.intro_id {
            Some(TrayAction::PlayIntro)
        } else if *id == self.tutorial_id {
            Some(TrayAction::OpenTutorial)
        } else if *id == self.settings_id {
            Some(TrayAction::OpenSettings)
        } else if *id == self.quit_id {
            Some(TrayAction::Quit)
        } else {
            None
        }
    }
}

pub struct TrayController {
    tray: Option<TrayIcon>,
    #[cfg(target_os = "macos")]
    mac_menu: MacMenuBar,
    #[cfg(target_os = "linux")]
    temp_icon_dir: Option<PathBuf>,
    toggle_item: MenuItem,
    clear_item: MenuItem,
    hold_item: CheckMenuItem,
    spotlight_item: CheckMenuItem,
    sound_item: CheckMenuItem,
    toggle_id: MenuId,
    clear_id: MenuId,
    hold_id: MenuId,
    spotlight_id: MenuId,
    save_board_id: MenuId,
    sound_id: MenuId,
    intro_id: MenuId,
    tutorial_id: MenuId,
    settings_id: MenuId,
    quit_id: MenuId,
    icon_off: Icon,
    icon_on: Icon,
    last_state: RefCell<TrayAppliedState>,
}

#[cfg(target_os = "linux")]
fn ensure_gtk_initialized() -> Result<(), String> {
    if gtk::is_initialized_main_thread() {
        return Ok(());
    }
    if gtk::is_initialized() {
        return Err("GTK was initialized on a non-main thread".to_string());
    }
    gtk::init().map_err(|e| format!("GTK init failed: {e}"))
}

#[cfg(target_os = "linux")]
fn pump_gtk_events(max_iters: usize) {
    if !gtk::is_initialized_main_thread() {
        return;
    }
    for _ in 0..max_iters {
        if !gtk::events_pending() {
            break;
        }
        gtk::main_iteration_do(false);
    }
}

/// Builds a per-process Linux tray icon temp directory so `tray-icon`'s `tray-icon-1-*.png`
/// files never collide with other `tray-icon`/Tauri apps sharing `$XDG_RUNTIME_DIR/tray-icon`.
#[cfg(any(target_os = "linux", test))]
fn linux_tray_icon_dir_in(base: &Path, pid: u32) -> PathBuf {
    base.join("tappy-tray").join(format!("pid-{pid}"))
}

#[cfg(target_os = "linux")]
fn prepare_linux_tray_icon_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let root = base.join("tappy-tray");
    // Best-effort cleanup of stale per-PID dirs left behind after crashes.
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if let Some(pid_str) = name.strip_prefix("pid-") {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    if pid != std::process::id() && !Path::new(&format!("/proc/{pid}")).exists() {
                        let _ = std::fs::remove_dir_all(&path);
                    }
                }
            }
        }
    }
    let dir = linux_tray_icon_dir_in(&base, std::process::id());
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("Failed to create Linux tray icon temp dir {:?}: {e}", dir);
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Some(dir)
}

fn format_panic_payload(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

impl TrayController {
    pub fn new(prefs: &Preferences) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        ensure_gtk_initialized()?;

        let icon_off = match load_tray_icon_for_state(false) {
            Some(icon) => icon,
            None => fallback_icon(false)?,
        };
        let icon_on = match load_tray_icon_for_state(true) {
            Some(icon) => icon,
            None => fallback_icon(true)?,
        };

        let initial_state =
            TrayAppliedState::from_inputs(TrayMenuState::initial(prefs), prefs);

        #[cfg(target_os = "linux")]
        let temp_icon_dir = prepare_linux_tray_icon_dir();

        // Guard menu/tray construction with `catch_unwind` so a missing `libayatana-appindicator`,
        // absent D-Bus `StatusNotifierWatcher`, or GTK/muda failure on Linux degrades cleanly to
        // `Err` instead of bringing down Tappy.
        let build_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let menu = Menu::new();
            let toggle_item = MenuItem::new(&initial_state.toggle_label, true, None);
            let clear_item = MenuItem::new(&initial_state.clear_label, true, None);
            let hold_item = CheckMenuItem::new(
                "Hold Annotations",
                true,
                initial_state.hold_mode,
                None,
            );
            let spotlight_item = CheckMenuItem::new(
                "Cursor Spotlight",
                true,
                initial_state.spotlight_mode,
                None,
            );
            let save_board_item = MenuItem::new("Save Current Board", true, None);
            let sound_item = CheckMenuItem::new("Tap Sound", true, initial_state.sound_on, None);
            // On Windows, Win32 `AppendMenuW` treats `&` as an underlined mnemonic prefix and strips
            // it unless doubled (`&&`).
            let tutorial_label = if cfg!(target_os = "windows") {
                "Tutorial && Controls…"
            } else {
                "Tutorial & Controls…"
            };
            let intro_item = MenuItem::new("Watch Intro Showcase", true, None);
            let tutorial_item = MenuItem::new(tutorial_label, true, None);
            let settings_item = MenuItem::new("Settings…", true, None);
            let quit_item = MenuItem::new("Quit Tappy", true, None);

            let toggle_id = toggle_item.id().clone();
            let clear_id = clear_item.id().clone();
            let hold_id = hold_item.id().clone();
            let spotlight_id = spotlight_item.id().clone();
            let save_board_id = save_board_item.id().clone();
            let sound_id = sound_item.id().clone();
            let intro_id = intro_item.id().clone();
            let tutorial_id = tutorial_item.id().clone();
            let settings_id = settings_item.id().clone();
            let quit_id = quit_item.id().clone();

            let append = |item: &dyn tray_icon::menu::IsMenuItem, name: &str| {
                if let Err(e) = menu.append(item) {
                    log::warn!("Failed to append tray menu item '{name}': {e}");
                }
            };
            append(&toggle_item, "toggle");
            append(&clear_item, "clear");
            append(&PredefinedMenuItem::separator(), "sep1");
            append(&hold_item, "hold");
            append(&spotlight_item, "spotlight");
            append(&save_board_item, "save_board");
            append(&PredefinedMenuItem::separator(), "sep2");
            append(&sound_item, "sound");
            append(&PredefinedMenuItem::separator(), "sep3");
            append(&intro_item, "intro");
            append(&tutorial_item, "tutorial");
            append(&settings_item, "settings");
            append(&PredefinedMenuItem::separator(), "sep4");
            append(&quit_item, "quit");

            let builder = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_tooltip(initial_state.tooltip())
                .with_icon(icon_off.clone())
                .with_icon_as_template(cfg!(target_os = "macos"));
            #[cfg(target_os = "linux")]
            let builder = if let Some(ref dir) = temp_icon_dir {
                builder.with_temp_dir_path(dir)
            } else {
                builder
            };
            let tray = builder
                .build()
                .map_err(|e| format!("tray build failed: {e}"))?;

            Ok::<_, String>((
                tray,
                toggle_item,
                clear_item,
                hold_item,
                spotlight_item,
                sound_item,
                toggle_id,
                clear_id,
                hold_id,
                spotlight_id,
                save_board_id,
                sound_id,
                intro_id,
                tutorial_id,
                settings_id,
                quit_id,
            ))
        }));

        let (
            tray,
            toggle_item,
            clear_item,
            hold_item,
            spotlight_item,
            sound_item,
            toggle_id,
            clear_id,
            hold_id,
            spotlight_id,
            save_board_id,
            sound_id,
            intro_id,
            tutorial_id,
            settings_id,
            quit_id,
        ) = match build_res {
            Ok(Ok(parts)) => parts,
            Ok(Err(e)) => {
                #[cfg(target_os = "linux")]
                if let Some(ref dir) = temp_icon_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                return Err(e);
            }
            Err(payload) => {
                #[cfg(target_os = "linux")]
                if let Some(ref dir) = temp_icon_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                return Err(format!(
                    "tray initialization panicked: {}",
                    format_panic_payload(payload.as_ref())
                ));
            }
        };

        #[cfg(target_os = "macos")]
        let mac_menu = MacMenuBar::new(&initial_state);

        #[cfg(target_os = "linux")]
        pump_gtk_events(16);

        Ok(Self {
            tray: Some(tray),
            #[cfg(target_os = "macos")]
            mac_menu,
            #[cfg(target_os = "linux")]
            temp_icon_dir,
            toggle_item,
            clear_item,
            hold_item,
            spotlight_item,
            sound_item,
            toggle_id,
            clear_id,
            hold_id,
            spotlight_id,
            save_board_id,
            sound_id,
            intro_id,
            tutorial_id,
            settings_id,
            quit_id,
            icon_off,
            icon_on,
            last_state: RefCell::new(initial_state),
        })
    }

    pub fn update_state(&self, state: TrayMenuState, prefs: &Preferences) {
        let Some(ref tray) = self.tray else {
            return;
        };
        let next = TrayAppliedState::from_inputs(state, prefs);
        let mut last = self.last_state.borrow_mut();
        let diff = last.diff(&next);

        let mut icon_ok = true;
        if diff.icon_changed {
            let icon = if next.active {
                &self.icon_on
            } else {
                &self.icon_off
            };
            if let Err(e) = tray.set_icon(Some(icon.clone())) {
                log::warn!("Failed to update tray icon: {e}");
                icon_ok = false;
            } else {
                #[cfg(target_os = "macos")]
                {
                    tray.set_icon_as_template(true);
                }
            }
        }
        let mut tooltip_ok = true;
        if diff.tooltip_changed {
            let tip = next.tooltip();
            if let Err(e) = tray.set_tooltip(Some(tip)) {
                log::warn!("Failed to update tray tooltip: {e}");
                tooltip_ok = false;
            }
        }
        if diff.toggle_label_changed {
            self.toggle_item.set_text(&next.toggle_label);
        }
        if diff.clear_label_changed {
            self.clear_item.set_text(&next.clear_label);
        }
        if diff.hold_changed {
            self.hold_item.set_checked(next.hold_mode);
        }
        if diff.spotlight_changed {
            self.spotlight_item.set_checked(next.spotlight_mode);
        }
        if diff.sound_changed {
            self.sound_item.set_checked(next.sound_on);
        }

        #[cfg(target_os = "macos")]
        self.mac_menu.update(&diff, &next);

        // Preserve previous icon/tooltip state if an OS tray update failed so the next tick retries.
        let prev_active = last.active;
        let prev_click_through = last.click_through;
        let prev_double_shift = last.double_shift_click_through;
        *last = next;
        if !icon_ok {
            last.active = prev_active;
        }
        if !tooltip_ok {
            last.click_through = prev_click_through;
            last.double_shift_click_through = prev_double_shift;
        }

        #[cfg(target_os = "linux")]
        pump_gtk_events(16);
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        #[cfg(target_os = "linux")]
        pump_gtk_events(32);

        let mut out = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                out.push(TrayAction::Toggle);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.toggle_id {
                out.push(TrayAction::Toggle);
            } else if ev.id == self.clear_id {
                out.push(TrayAction::ClearInk);
            } else if ev.id == self.hold_id {
                out.push(TrayAction::ToggleHold);
            } else if ev.id == self.spotlight_id {
                out.push(TrayAction::ToggleSpotlight);
            } else if ev.id == self.save_board_id {
                out.push(TrayAction::SaveBoard);
            } else if ev.id == self.sound_id {
                out.push(TrayAction::ToggleSound);
            } else if ev.id == self.intro_id {
                out.push(TrayAction::PlayIntro);
            } else if ev.id == self.tutorial_id {
                out.push(TrayAction::OpenTutorial);
            } else if ev.id == self.settings_id {
                out.push(TrayAction::OpenSettings);
            } else if ev.id == self.quit_id {
                out.push(TrayAction::Quit);
            } else {
                #[cfg(target_os = "macos")]
                if let Some(action) = self.mac_menu.action_for_id(&ev.id) {
                    out.push(action);
                }
            }
        }
        out
    }
}

impl Drop for TrayController {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if let Some(ref tray) = self.tray {
                let _ = tray.set_visible(false);
            }
            // Drop `TrayIcon` BEFORE pumping GTK events so `libayatana-appindicator`
            // immediately flushes its `Passive` status over D-Bus and Waybar removes the
            // tray icon cleanly without leaving a ghost icon until D-Bus timeout.
            self.tray.take();
            pump_gtk_events(16);
            if let Some(dir) = self.temp_icon_dir.take() {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
}

fn tooltip_text_for(active: bool, click_through: bool, double_shift_enabled: bool) -> &'static str {
    if active && click_through {
        if double_shift_enabled {
            "Tappy clicks go through — double-tap Shift to tap again"
        } else {
            "Tappy clicks go through — click tray icon to turn off"
        }
    } else if active {
        "Tappy is on — click to turn off, right-click for menu"
    } else {
        "Tappy — click to turn on, right-click for menu"
    }
}

#[cfg(test)]
fn tooltip_text(active: bool, click_through: bool) -> &'static str {
    tooltip_text_for(active, click_through, true)
}

fn format_toggle_label(active: bool, shortcut: &Shortcut) -> String {
    let base = if active {
        "Turn Pointer Off"
    } else {
        "Turn Pointer On"
    };
    if shortcut.key.trim().is_empty() {
        return base.to_string();
    }
    let sep = if cfg!(target_os = "windows") { "\t" } else { "    " };
    format!("{base}{sep}{}", shortcut.display())
}

fn format_clear_label(shortcut: &Shortcut) -> String {
    if shortcut.key.trim().is_empty() {
        return "Clear Drawing".to_string();
    }
    let sep = if cfg!(target_os = "windows") { "\t" } else { "    " };
    format!("Clear Drawing{sep}{}", shortcut.display())
}

#[cfg(target_os = "windows")]
fn windows_taskbar_uses_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "SystemUsesLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut data as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && data != 0
}

#[cfg(target_os = "windows")]
fn windows_tray_icon_size() -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let px = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if px > 0 {
        (px as u32).clamp(16, 64)
    } else {
        32
    }
}

/// Tints a monochrome macOS-style alpha-mask tray icon for non-macOS taskbars so pure black
/// template masks remain crisp and legible on dark & light taskbars.
#[cfg_attr(all(target_os = "macos", not(test)), allow(dead_code))]
fn tint_template_rgba(rgba: &mut [u8], rgb: [u8; 3]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] > 0 {
            px[0] = rgb[0];
            px[1] = rgb[1];
            px[2] = rgb[2];
        }
    }
}

fn load_tray_icon_for_state(active: bool) -> Option<Icon> {
    let names: &[&str] = if cfg!(target_os = "windows") {
        if active {
            &["menubar_on@3x.png", "menubar_on@2x.png", "menubar_on.png"]
        } else {
            &["menubar_off@3x.png", "menubar_off@2x.png", "menubar_off.png"]
        }
    } else if active {
        &["menubar_on@2x.png", "menubar_on.png"]
    } else {
        &["menubar_off@2x.png", "menubar_off.png"]
    };

    for &name in names {
        if let Some(icon) = load_tray_icon(name, active) {
            return Some(icon);
        }
    }
    None
}

fn load_tray_icon(name: &str, active: bool) -> Option<Icon> {
    let path = AssetStore::find_asset_path(name)?;
    let img = match image::open(&path) {
        Ok(img) => img.to_rgba8(),
        Err(e) => {
            log::warn!("Failed to decode tray icon {:?}: {e}", path);
            return None;
        }
    };
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        log::warn!("Ignoring empty tray icon {:?}", path);
        return None;
    }

    #[cfg(target_os = "windows")]
    let (raw, w, h) = {
        let target = windows_tray_icon_size();
        let resized = if w != target || h != target {
            image::imageops::resize(&img, target, target, image::imageops::FilterType::Lanczos3)
        } else {
            img
        };
        let (rw, rh) = resized.dimensions();
        let mut raw = resized.into_raw();
        let light = windows_taskbar_uses_light_theme();
        let rgb = match (active, light) {
            (true, false) => [167, 139, 250],  // luminous lavender on dark taskbar
            (true, true) => [124, 58, 237],    // vivid violet on light taskbar
            (false, false) => [242, 242, 247], // crisp near-white on dark taskbar
            (false, true) => [24, 24, 30],     // crisp charcoal on light taskbar
        };
        tint_template_rgba(&mut raw, rgb);
        (raw, rw, rh)
    };
    #[cfg(target_os = "macos")]
    let raw = {
        let _ = active;
        img.into_raw()
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let raw = {
        let mut raw = img.into_raw();
        let rgb = if active {
            [167, 139, 250]
        } else {
            [242, 242, 247]
        };
        tint_template_rgba(&mut raw, rgb);
        raw
    };

    match Icon::from_rgba(raw, w, h) {
        Ok(icon) => Some(icon),
        Err(e) => {
            log::warn!("Failed to build tray icon from {:?}: {e}", path);
            None
        }
    }
}

fn fallback_icon_rgba_colored(size: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut rgba = vec![0u8; (size as usize).saturating_mul(size as usize).saturating_mul(4)];
    let y_start = (size / 6).min(size);
    let y_end = size.saturating_sub(size / 6);
    let x_start = (size / 3).min(size);
    let x_end = size.saturating_sub(size / 3);
    for y in y_start..y_end {
        for x in x_start..x_end {
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = rgb[0];
            rgba[i + 1] = rgb[1];
            rgba[i + 2] = rgb[2];
            rgba[i + 3] = 255;
        }
    }
    rgba
}

#[cfg(test)]
fn fallback_icon_rgba(size: u32) -> Vec<u8> {
    fallback_icon_rgba_colored(size, [255, 255, 255])
}

fn fallback_icon(active: bool) -> Result<Icon, String> {
    #[cfg(target_os = "windows")]
    let (size, rgb) = {
        let light = windows_taskbar_uses_light_theme();
        let rgb = match (active, light) {
            (true, false) => [167, 139, 250],
            (true, true) => [124, 58, 237],
            (false, false) => [242, 242, 247],
            (false, true) => [24, 24, 30],
        };
        (windows_tray_icon_size(), rgb)
    };
    #[cfg(target_os = "macos")]
    let (size, rgb) = {
        let _ = active;
        (18u32, [255, 255, 255])
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (size, rgb) = {
        let rgb = if active {
            [167, 139, 250]
        } else {
            [242, 242, 247]
        };
        (22u32, rgb)
    };
    let rgba = fallback_icon_rgba_colored(size, rgb);
    Icon::from_rgba(rgba, size, size).map_err(|e| format!("fallback tray icon failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_icon_builds_valid_rgba_and_icon() {
        let rgba = fallback_icon_rgba(18);
        assert_eq!(rgba.len(), 18 * 18 * 4);
        // Center pixel is opaque white; corner pixel is transparent
        let center = ((9 * 18 + 9) * 4) as usize;
        assert_eq!(&rgba[center..center + 4], &[255, 255, 255, 255]);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert!(fallback_icon(false).is_ok());
        assert!(fallback_icon(true).is_ok());

        // Template tinting preserves transparent background and recolors opaque pixels
        let mut mask = vec![0, 0, 0, 0, 0, 0, 0, 200];
        tint_template_rgba(&mut mask, [167, 139, 250]);
        assert_eq!(mask, vec![0, 0, 0, 0, 167, 139, 250, 200]);
    }

    #[test]
    fn tooltip_and_menu_labels_match_state() {
        let toggle = Shortcut::toggle_default();
        let clear = Shortcut::clear_default();

        assert!(tooltip_text(false, false).contains("turn on"));
        assert!(tooltip_text(false, true).contains("turn on"));
        assert!(tooltip_text(true, false).contains("is on"));
        assert!(tooltip_text(true, true).contains("double-tap Shift"));
        assert!(!tooltip_text_for(true, true, false).contains("double-tap Shift"));
        assert!(tooltip_text_for(true, true, false).contains("clicks go through"));

        let off_label = format_toggle_label(false, &toggle);
        let on_label = format_toggle_label(true, &toggle);
        assert!(off_label.starts_with("Turn Pointer On"));
        assert!(on_label.starts_with("Turn Pointer Off"));
        assert!(off_label.contains(&toggle.display()));
        assert!(format_clear_label(&clear).contains(&clear.display()));

        // Empty shortcut keys omit trailing padding/tabs cleanly.
        let empty = Shortcut {
            key: "  ".into(),
            ..toggle
        };
        assert_eq!(format_toggle_label(false, &empty), "Turn Pointer On");
        assert_eq!(format_toggle_label(true, &empty), "Turn Pointer Off");
        assert_eq!(format_clear_label(&empty), "Clear Drawing");
    }

    #[test]
    fn state_diff_skips_redundant_updates_and_tracks_each_field() {
        let mut prefs = Preferences::default();
        let base_inputs = TrayMenuState {
            active: false,
            click_through: false,
            hold_mode: false,
            eraser_active: false,
            spotlight_mode: false,
            spotlight_pinned: false,
            spotlight_shape: SpotlightShape::Circle,
            has_focus_stops: false,
            can_undo: false,
            can_redo: false,
        };
        let base = TrayAppliedState::from_inputs(base_inputs, &prefs);

        // Identical state produces an all-false diff.
        let same = TrayAppliedState::from_inputs(base_inputs, &prefs);
        assert_eq!(
            base.diff(&same),
            TrayStateDiff {
                icon_changed: false,
                tooltip_changed: false,
                toggle_label_changed: false,
                clear_label_changed: false,
                hold_changed: false,
                eraser_changed: false,
                click_through_changed: false,
                spotlight_changed: false,
                spotlight_pin_changed: false,
                spotlight_shape_changed: false,
                focus_stops_changed: false,
                can_undo_changed: false,
                can_redo_changed: false,
                sound_changed: false,
            }
        );

        // Toggling click_through while inactive leaves tooltip unchanged (still "turn on"),
        // while flagging click_through_changed for the menu bar checkmark.
        let ct_inactive = TrayAppliedState::from_inputs(
            TrayMenuState {
                click_through: true,
                ..base_inputs
            },
            &prefs,
        );
        let d_ct_inactive = base.diff(&ct_inactive);
        assert!(!d_ct_inactive.tooltip_changed);
        assert!(!d_ct_inactive.icon_changed);
        assert!(d_ct_inactive.click_through_changed);

        // Activating pointer flips icon, tooltip, and toggle label only.
        let active_inputs = TrayMenuState {
            active: true,
            ..base_inputs
        };
        let active = TrayAppliedState::from_inputs(active_inputs, &prefs);
        let d_active = base.diff(&active);
        assert!(d_active.icon_changed);
        assert!(d_active.tooltip_changed);
        assert!(d_active.toggle_label_changed);
        assert!(!d_active.clear_label_changed);
        assert!(!d_active.hold_changed);
        assert!(!d_active.eraser_changed);
        assert!(!d_active.click_through_changed);
        assert!(!d_active.spotlight_changed);
        assert!(!d_active.sound_changed);

        // Toggling click_through while active flips tooltip and click_through_changed.
        let active_ct_inputs = TrayMenuState {
            click_through: true,
            ..active_inputs
        };
        let active_ct = TrayAppliedState::from_inputs(active_ct_inputs, &prefs);
        let d_ct = active.diff(&active_ct);
        assert!(d_ct.tooltip_changed);
        assert!(d_ct.click_through_changed);
        assert!(!d_ct.icon_changed);
        assert!(!d_ct.toggle_label_changed);

        // Changing hold, eraser, spotlight, stage, undo/redo, sound, and clear shortcut flags only those items.
        prefs.clear_shortcut.key = "K".into();
        let style = prefs.selected_style.clone();
        prefs.set_sound_for(&style, !prefs.sound_enabled_for(&style));
        let updated = TrayAppliedState::from_inputs(
            TrayMenuState {
                hold_mode: true,
                eraser_active: true,
                spotlight_mode: true,
                spotlight_pinned: true,
                spotlight_shape: SpotlightShape::Slit,
                has_focus_stops: true,
                can_undo: true,
                can_redo: true,
                ..active_ct_inputs
            },
            &prefs,
        );
        let d_up = active_ct.diff(&updated);
        assert!(!d_up.icon_changed);
        assert!(!d_up.tooltip_changed);
        assert!(!d_up.toggle_label_changed);
        assert!(!d_up.click_through_changed);
        assert!(d_up.clear_label_changed);
        assert!(d_up.hold_changed);
        assert!(d_up.eraser_changed);
        assert!(d_up.spotlight_changed);
        assert!(d_up.spotlight_pin_changed);
        assert!(d_up.spotlight_shape_changed);
        assert!(d_up.focus_stops_changed);
        assert!(d_up.can_undo_changed);
        assert!(d_up.can_redo_changed);
        assert!(d_up.sound_changed);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn about_icon_loads_from_embedded_app_icon() {
        assert!(load_about_icon().is_some());
    }

    #[test]
    fn linux_tray_icon_dir_is_scoped_per_app_and_pid() {
        let base = Path::new("/run/user/1000");
        let a = linux_tray_icon_dir_in(base, 4242);
        let b = linux_tray_icon_dir_in(base, 9999);
        assert_ne!(a, b);
        assert!(a.starts_with(base.join("tappy-tray")));
        assert_eq!(a.file_name().and_then(|n| n.to_str()), Some("pid-4242"));
    }

    #[test]
    fn format_panic_payload_handles_str_string_and_unknown() {
        let s: Box<dyn std::any::Any + Send> = Box::new("libayatana missing");
        assert_eq!(format_panic_payload(s.as_ref()), "libayatana missing");
        let owned: Box<dyn std::any::Any + Send> = Box::new(String::from("gtk init boom"));
        assert_eq!(format_panic_payload(owned.as_ref()), "gtk init boom");
        let other: Box<dyn std::any::Any + Send> = Box::new(42u32);
        assert_eq!(format_panic_payload(other.as_ref()), "unknown panic");
    }
}
