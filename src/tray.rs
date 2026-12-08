use crate::pointer_style::AssetStore;
use crate::preferences::Preferences;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Toggle,
    ClearInk,
    ToggleSound,
    ToggleHold,
    ToggleSpotlight,
    SaveBoard,
    OpenTutorial,
    OpenSettings,
    Quit,
}

pub struct TrayController {
    tray: TrayIcon,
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
    tutorial_id: MenuId,
    settings_id: MenuId,
    quit_id: MenuId,
    icon_off: Icon,
    icon_on: Icon,
}

impl TrayController {
    pub fn new(prefs: &Preferences) -> Result<Self, String> {
        let icon_off = load_tray_icon("menubar_off@2x.png")
            .or_else(|| load_tray_icon("menubar_off.png"))
            .unwrap_or_else(fallback_icon);
        let icon_on = load_tray_icon("menubar_on@2x.png")
            .or_else(|| load_tray_icon("menubar_on.png"))
            .unwrap_or_else(fallback_icon);

        let menu = Menu::new();
        let toggle_item = MenuItem::new(
            format!("Turn Pointer On    {}", prefs.toggle_shortcut.display()),
            true,
            None,
        );
        let clear_item = MenuItem::new(
            format!("Clear Drawing    {}", prefs.clear_shortcut.display()),
            true,
            None,
        );
        let hold_item = CheckMenuItem::new(
            "Hold Annotations",
            true,
            prefs.hold_annotations,
            None,
        );
        let spotlight_item = CheckMenuItem::new(
            "Cursor Spotlight",
            true,
            prefs.spotlight_enabled,
            None,
        );
        let save_board_item = MenuItem::new("Save Current Board", true, None);
        let sound_item = CheckMenuItem::new(
            "Tap Sound",
            true,
            prefs.sound_enabled_for(&prefs.selected_style),
            None,
        );
        let tutorial_item = MenuItem::new("Tutorial & Controls…", true, None);
        let settings_item = MenuItem::new("Settings…", true, None);
        let quit_item = MenuItem::new("Quit TinyTypeHand", true, None);

        let toggle_id = toggle_item.id().clone();
        let clear_id = clear_item.id().clone();
        let hold_id = hold_item.id().clone();
        let spotlight_id = spotlight_item.id().clone();
        let save_board_id = save_board_item.id().clone();
        let sound_id = sound_item.id().clone();
        let tutorial_id = tutorial_item.id().clone();
        let settings_id = settings_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&toggle_item);
        let _ = menu.append(&clear_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&hold_item);
        let _ = menu.append(&spotlight_item);
        let _ = menu.append(&save_board_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&sound_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&tutorial_item);
        let _ = menu.append(&settings_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("TinyTypeHand — click to turn on, right-click for menu")
            .with_icon(icon_off.clone())
            .with_icon_as_template(cfg!(target_os = "macos"))
            .build()
            .map_err(|e| format!("tray build failed: {e}"))?;

        Ok(Self {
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
            tutorial_id,
            settings_id,
            quit_id,
            icon_off,
            icon_on,
        })
    }

    pub fn update_state(
        &self,
        active: bool,
        click_through: bool,
        hold_mode: bool,
        spotlight_mode: bool,
        prefs: &Preferences,
    ) {
        let icon = if active { &self.icon_on } else { &self.icon_off };
        let _ = self.tray.set_icon(Some(icon.clone()));
        #[cfg(target_os = "macos")]
        {
            self.tray.set_icon_as_template(true);
        }
        let tip = if active && click_through {
            "TinyTypeHand clicks go through — double-tap Shift to tap again"
        } else if active {
            "TinyTypeHand is on — click to turn off, right-click for menu"
        } else {
            "TinyTypeHand — click to turn on, right-click for menu"
        };
        let _ = self.tray.set_tooltip(Some(tip));
        self.toggle_item.set_text(format!(
            "{}    {}",
            if active {
                "Turn Pointer Off"
            } else {
                "Turn Pointer On"
            },
            prefs.toggle_shortcut.display()
        ));
        self.clear_item
            .set_text(format!("Clear Drawing    {}", prefs.clear_shortcut.display()));
        self.hold_item.set_checked(hold_mode);
        self.spotlight_item.set_checked(spotlight_mode);
        self.sound_item
            .set_checked(prefs.sound_enabled_for(&prefs.selected_style));
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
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
            } else if ev.id == self.tutorial_id {
                out.push(TrayAction::OpenTutorial);
            } else if ev.id == self.settings_id {
                out.push(TrayAction::OpenSettings);
            } else if ev.id == self.quit_id {
                out.push(TrayAction::Quit);
            }
        }
        out
    }
}

fn load_tray_icon(name: &str) -> Option<Icon> {
    let path = AssetStore::find_asset_path(name)?;
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn fallback_icon() -> Icon {
    let size = 18u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 3..15 {
        for x in 6..12 {
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = 255;
            rgba[i + 1] = 255;
            rgba[i + 2] = 255;
            rgba[i + 3] = 255;
        }
    }
    Icon::from_rgba(rgba, size, size).expect("fallback icon")
}
