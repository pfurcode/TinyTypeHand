use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: String,
}

impl Shortcut {
    pub fn toggle_default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key: "H".to_string(),
        }
    }

    pub fn clear_default() -> Self {
        Self {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key: "X".to_string(),
        }
    }

    pub fn display(&self) -> String {
        #[cfg(target_os = "macos")]
        {
            let mut s = String::new();
            if self.ctrl {
                s.push('⌃');
            }
            if self.alt {
                s.push('⌥');
            }
            if self.shift {
                s.push('⇧');
            }
            if self.meta {
                s.push('⌘');
            }
            s.push_str(&self.key.to_uppercase());
            s
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut parts = Vec::new();
            if self.ctrl {
                parts.push("Ctrl");
            }
            if self.alt {
                parts.push("Alt");
            }
            if self.shift {
                parts.push("Shift");
            }
            if self.meta {
                parts.push("Super");
            }
            let key = self.key.to_uppercase();
            parts.push(&key);
            parts.join("+")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InteractKey {
    Alt,
    Meta,
    Ctrl,
    Off,
}

impl InteractKey {
    pub const ALL: &'static [InteractKey] = &[
        InteractKey::Alt,
        InteractKey::Meta,
        InteractKey::Ctrl,
        InteractKey::Off,
    ];

    pub fn title(self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            match self {
                Self::Alt => "⌥ Option",
                Self::Meta => "⌘ Command",
                Self::Ctrl => "⌃ Control",
                Self::Off => "Off",
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            match self {
                Self::Alt => "Alt",
                Self::Meta => "Super / Win",
                Self::Ctrl => "Ctrl",
                Self::Off => "Off",
            }
        }
    }

    pub fn symbol(self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            match self {
                Self::Alt => "⌥",
                Self::Meta => "⌘",
                Self::Ctrl => "⌃",
                Self::Off => "",
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            match self {
                Self::Alt => "Alt",
                Self::Meta => "Super",
                Self::Ctrl => "Ctrl",
                Self::Off => "",
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InkChoice {
    Match,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    White,
    Black,
}

impl InkChoice {
    pub const ALL: &'static [InkChoice] = &[
        InkChoice::Match,
        InkChoice::Red,
        InkChoice::Orange,
        InkChoice::Yellow,
        InkChoice::Green,
        InkChoice::Blue,
        InkChoice::Purple,
        InkChoice::White,
        InkChoice::Black,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Match => "Match the pointer",
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::White => "White",
            Self::Black => "Black",
        }
    }

    pub fn rgba(self) -> Option<[f32; 4]> {
        match self {
            Self::Match => None,
            Self::Red => Some([1.0, 0.16, 0.12, 1.0]),
            Self::Orange => Some(hex_rgba(0xFF8A00)),
            Self::Yellow => Some(hex_rgba(0xFFCC00)),
            Self::Green => Some(hex_rgba(0x30C25A)),
            Self::Blue => Some(hex_rgba(0x0A84FF)),
            Self::Purple => Some(hex_rgba(0x8754F2)),
            Self::White => Some(hex_rgba(0xFFFFFF)),
            Self::Black => Some(hex_rgba(0x1D1D21)),
        }
    }

    pub fn resolved(self, style_rgba: [f32; 4]) -> [f32; 4] {
        self.rgba().unwrap_or(style_rgba)
    }
}

pub fn hex_rgba(v: u32) -> [f32; 4] {
    [
        ((v >> 16) & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        (v & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TapSoundChoice {
    Thock,
    Click,
    Tock,
    Clack,
    Typewriter,
    Snap,
    Wood,
    Pop,
    Boop,
    Blip,
    Coin,
    Pew,
    Squeak,
    Quack,
    Chirp,
}

impl TapSoundChoice {
    pub const ALL: &'static [TapSoundChoice] = &[
        TapSoundChoice::Thock,
        TapSoundChoice::Click,
        TapSoundChoice::Tock,
        TapSoundChoice::Clack,
        TapSoundChoice::Typewriter,
        TapSoundChoice::Snap,
        TapSoundChoice::Wood,
        TapSoundChoice::Pop,
        TapSoundChoice::Boop,
        TapSoundChoice::Blip,
        TapSoundChoice::Coin,
        TapSoundChoice::Pew,
        TapSoundChoice::Squeak,
        TapSoundChoice::Quack,
        TapSoundChoice::Chirp,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Thock => "thock",
            Self::Click => "click",
            Self::Tock => "tock",
            Self::Clack => "clack",
            Self::Typewriter => "typewriter",
            Self::Snap => "snap",
            Self::Wood => "wood",
            Self::Pop => "pop",
            Self::Boop => "boop",
            Self::Blip => "blip",
            Self::Coin => "coin",
            Self::Pew => "pew",
            Self::Squeak => "squeak",
            Self::Quack => "quack",
            Self::Chirp => "chirp",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Thock => "Thock",
            Self::Click => "Click",
            Self::Tock => "Tock",
            Self::Clack => "Clack",
            Self::Typewriter => "Typewriter",
            Self::Snap => "Snap",
            Self::Wood => "Wood block",
            Self::Pop => "Pop",
            Self::Boop => "Boop",
            Self::Blip => "Blip",
            Self::Coin => "Coin",
            Self::Pew => "Pew",
            Self::Squeak => "Squeak",
            Self::Quack => "Quack",
            Self::Chirp => "Chirp",
        }
    }
}

pub const POINTER_SIZE_MIN: f32 = 0.08;
pub const POINTER_SIZE_MAX: f32 = 0.20;
pub const MAX_PINNED: usize = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub toggle_shortcut: Shortcut,
    pub clear_shortcut: Shortcut,
    pub pointer_size: f32,
    pub show_shadow: bool,
    pub fade_seconds: f64,
    pub hand_sound: bool,
    pub laser_sound: bool,
    pub tap_sound: TapSoundChoice,
    pub interact_key: InteractKey,
    pub interact_keeps_hand: bool,
    pub double_shift_click_through: bool,
    pub ink_choice: InkChoice,
    pub show_toolbar: bool,
    pub show_ink_button: bool,
    pub pinned_styles: Vec<String>,
    pub selected_style: String,
    pub first_run_hint_shown: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            toggle_shortcut: Shortcut::toggle_default(),
            clear_shortcut: Shortcut::clear_default(),
            pointer_size: 0.13,
            show_shadow: true,
            fade_seconds: 3.0,
            hand_sound: true,
            laser_sound: false,
            tap_sound: TapSoundChoice::Thock,
            interact_key: InteractKey::Alt,
            interact_keeps_hand: false,
            double_shift_click_through: true,
            ink_choice: InkChoice::Match,
            show_toolbar: true,
            show_ink_button: true,
            pinned_styles: vec![
                "lavender".into(),
                "glove".into(),
                "coral".into(),
                "plush".into(),
                "robot".into(),
                "laser".into(),
            ],
            selected_style: "lavender".into(),
            first_run_hint_shown: false,
        }
    }
}

impl Preferences {
    pub fn app_data_dir() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("dev", "tinytypehand", "TinyTypeHand") {
            dirs.data_local_dir().to_path_buf()
        } else {
            PathBuf::from(".tinytypehand")
        }
    }

    pub fn config_path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("dev", "tinytypehand", "TinyTypeHand") {
            dirs.config_dir().join("preferences.json")
        } else {
            PathBuf::from(".tinytypehand/preferences.json")
        }
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(mut prefs) = serde_json::from_str::<Self>(&data) {
                prefs.pointer_size = prefs.pointer_size.clamp(POINTER_SIZE_MIN, POINTER_SIZE_MAX);
                if prefs.pinned_styles.is_empty() {
                    prefs.pinned_styles = Self::default().pinned_styles;
                }
                return prefs;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, &json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn sound_enabled_for(&self, style_id: &str) -> bool {
        if style_id == "laser" {
            self.laser_sound
        } else {
            self.hand_sound
        }
    }

    pub fn set_sound_for(&mut self, style_id: &str, enabled: bool) {
        if style_id == "laser" {
            self.laser_sound = enabled;
        } else {
            self.hand_sound = enabled;
        }
    }

    pub fn reset(&mut self) {
        let hint = self.first_run_hint_shown;
        *self = Self::default();
        self.first_run_hint_shown = hint;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_roundtrip_json() {
        let mut prefs = Preferences::default();
        prefs.pointer_size = 0.16;
        prefs.ink_choice = InkChoice::Blue;
        prefs.tap_sound = TapSoundChoice::Coin;
        let json = serde_json::to_string(&prefs).unwrap();
        let parsed: Preferences = serde_json::from_str(&json).unwrap();
        assert!((parsed.pointer_size - 0.16).abs() < 1e-6);
        assert_eq!(parsed.ink_choice, InkChoice::Blue);
        assert_eq!(parsed.tap_sound, TapSoundChoice::Coin);
    }
}
