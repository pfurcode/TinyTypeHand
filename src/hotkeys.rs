use crate::preferences::{Preferences, Shortcut};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotKeyAction {
    Toggle,
    ClearInk,
}

pub struct HotKeyController {
    manager: GlobalHotKeyManager,
    toggle_id: Option<u32>,
    clear_id: Option<u32>,
}

impl HotKeyController {
    pub fn new(prefs: &Preferences) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        if crate::platform::is_wayland() {
            return Err(
                "Wayland session: bind `tinytypehand toggle` / `tinytypehand clear` in Hyprland"
                    .into(),
            );
        }
        let manager =
            GlobalHotKeyManager::new().map_err(|e| format!("hotkey manager init failed: {e}"))?;
        let mut ctrl = Self {
            manager,
            toggle_id: None,
            clear_id: None,
        };
        ctrl.register_from_prefs(prefs);
        Ok(ctrl)
    }

    pub fn register_from_prefs(&mut self, prefs: &Preferences) {
        if let Some(hk) = shortcut_to_hotkey(&prefs.toggle_shortcut) {
            if self.manager.register(hk).is_ok() {
                self.toggle_id = Some(hk.id());
            }
        }
        if let Some(hk) = shortcut_to_hotkey(&prefs.clear_shortcut) {
            if self.manager.register(hk).is_ok() {
                self.clear_id = Some(hk.id());
            }
        }
    }

    pub fn poll_actions(&self) -> Vec<HotKeyAction> {
        let mut out = Vec::new();
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state != HotKeyState::Pressed {
                continue;
            }
            if Some(ev.id) == self.toggle_id {
                out.push(HotKeyAction::Toggle);
            } else if Some(ev.id) == self.clear_id {
                out.push(HotKeyAction::ClearInk);
            }
        }
        out
    }
}

fn shortcut_to_hotkey(s: &Shortcut) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    if s.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if s.alt {
        mods |= Modifiers::ALT;
    }
    if s.shift {
        mods |= Modifiers::SHIFT;
    }
    if s.meta {
        mods |= Modifiers::SUPER;
    }
    let code = parse_key_code(&s.key)?;
    Some(HotKey::new(Some(mods), code))
}

fn parse_key_code(key: &str) -> Option<Code> {
    match key.to_uppercase().as_str() {
        "A" => Some(Code::KeyA),
        "B" => Some(Code::KeyB),
        "C" => Some(Code::KeyC),
        "D" => Some(Code::KeyD),
        "E" => Some(Code::KeyE),
        "F" => Some(Code::KeyF),
        "G" => Some(Code::KeyG),
        "H" => Some(Code::KeyH),
        "I" => Some(Code::KeyI),
        "J" => Some(Code::KeyJ),
        "K" => Some(Code::KeyK),
        "L" => Some(Code::KeyL),
        "M" => Some(Code::KeyM),
        "N" => Some(Code::KeyN),
        "O" => Some(Code::KeyO),
        "P" => Some(Code::KeyP),
        "Q" => Some(Code::KeyQ),
        "R" => Some(Code::KeyR),
        "S" => Some(Code::KeyS),
        "T" => Some(Code::KeyT),
        "U" => Some(Code::KeyU),
        "V" => Some(Code::KeyV),
        "W" => Some(Code::KeyW),
        "X" => Some(Code::KeyX),
        "Y" => Some(Code::KeyY),
        "Z" => Some(Code::KeyZ),
        "SPACE" => Some(Code::Space),
        _ => None,
    }
}
