use crate::spotlight::SpotlightShape;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
                if cfg!(target_os = "windows") {
                    parts.push("Win");
                } else {
                    parts.push("Super");
                }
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
        #[cfg(target_os = "windows")]
        {
            match self {
                Self::Alt => "Alt",
                Self::Meta => "Win",
                Self::Ctrl => "Ctrl",
                Self::Off => "Off",
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            match self {
                Self::Alt => "Alt",
                Self::Meta => "Super",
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
        #[cfg(target_os = "windows")]
        {
            match self {
                Self::Alt => "Alt",
                Self::Meta => "Win",
                Self::Ctrl => "Ctrl",
                Self::Off => "",
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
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
pub const SPOTLIGHT_RADIUS_MIN: f32 = crate::spotlight::SPOTLIGHT_RADIUS_MIN;
pub const SPOTLIGHT_RADIUS_MAX: f32 = crate::spotlight::SPOTLIGHT_RADIUS_MAX;
pub const SPOTLIGHT_DIM_MIN: f32 = crate::spotlight::SPOTLIGHT_DIM_MIN;
pub const SPOTLIGHT_DIM_MAX: f32 = crate::spotlight::SPOTLIGHT_DIM_MAX;
pub const PEN_WIDTH_SCALE_MIN: f32 = 0.5;
pub const PEN_WIDTH_SCALE_MAX: f32 = 2.5;
pub const ERASER_RADIUS_MIN: f32 = 12.0;
pub const ERASER_RADIUS_MAX: f32 = 56.0;
pub const TYPEWRITER_SCALE_MIN: f32 = 0.65;
pub const TYPEWRITER_SCALE_MAX: f32 = 1.5;
pub const FADE_SECONDS_MIN: f64 = 0.5;
pub const FADE_SECONDS_MAX: f64 = 60.0;
pub const MAX_QUICK_PHRASES: usize = 24;
pub const MAX_QUICK_PHRASE_LEN: usize = 64;
const MAX_PREFS_FILE_BYTES: u64 = 2 * 1024 * 1024;

static SAVE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn sanitize_f32(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

fn sanitize_fade_seconds(value: f64, default: f64) -> f64 {
    if !value.is_finite() || value < 0.0 {
        default
    } else if value == 0.0 {
        0.0
    } else {
        value.clamp(FADE_SECONDS_MIN, FADE_SECONDS_MAX)
    }
}

fn sanitize_string_list(items: Vec<String>, max_len: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len().min(max_len));
    for raw in items {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
            if out.len() >= max_len {
                break;
            }
        }
    }
    out
}

fn sanitize_quick_phrases(items: Vec<String>) -> Vec<String> {
    let mut seen_lower = HashSet::new();
    let mut out = Vec::with_capacity(items.len().min(MAX_QUICK_PHRASES));
    for raw in items {
        let cleaned: String = raw
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let capped: String = trimmed.chars().take(MAX_QUICK_PHRASE_LEN).collect();
        let capped = capped.trim();
        if capped.is_empty() {
            continue;
        }
        if seen_lower.insert(capped.to_ascii_lowercase()) {
            out.push(capped.to_string());
            if out.len() >= MAX_QUICK_PHRASES {
                break;
            }
        }
    }
    out
}

fn recover_partial_preferences(data: &str) -> Option<Preferences> {
    let serde_json::Value::Object(map) = serde_json::from_str::<serde_json::Value>(data).ok()?
    else {
        return None;
    };

    let mut valid_map = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        let mut probe = serde_json::Map::with_capacity(1);
        probe.insert(k.clone(), v.clone());
        match serde_json::from_value::<Preferences>(serde_json::Value::Object(probe)) {
            Ok(_) => {
                valid_map.insert(k, v);
            }
            Err(err) => {
                log::warn!("Ignoring invalid preference field '{k}' during recovery: {err}");
            }
        }
    }

    let mut prefs =
        serde_json::from_value::<Preferences>(serde_json::Value::Object(valid_map)).ok()?;
    prefs.sanitize();
    Some(prefs)
}

fn backup_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("preferences.json");
    path.with_file_name(format!("{name}.bak"))
}

/// Returns a non-clobbering backup path alongside `path` (`<name>.bak`, then `<name>.bak.1`,
/// `<name>.bak.2`, ... so a second corruption never overwrites an earlier backup).
fn unique_backup_path_for(path: &Path) -> PathBuf {
    let primary = backup_path_for(path);
    if !primary.exists() {
        return primary;
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("preferences.json");
    for idx in 1..=64u32 {
        let candidate = path.with_file_name(format!("{name}.bak.{idx}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    let seq = SAVE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{name}.bak.{}.{seq}", std::process::id()))
}

#[cfg(unix)]
fn sync_parent_dir(path: &Path) {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
}

pub const PREFERENCES_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    PREFERENCES_SCHEMA_VERSION
}

fn default_keep_annotations_on_hide() -> bool {
    true
}

fn default_spotlight_radius() -> f32 {
    180.0
}

fn default_spotlight_dim_opacity() -> f32 {
    0.55
}

fn default_pen_width_scale() -> f32 {
    1.0
}

fn default_eraser_radius() -> f32 {
    22.0
}

fn default_typewriter_scale() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

pub fn default_quick_phrases() -> Vec<String> {
    vec![
        "TODO".into(),
        "LOOK HERE ↓".into(),
        "IMPORTANT".into(),
        "Q&A".into(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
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
    #[serde(default)]
    pub tutorial_seen: bool,
    #[serde(default)]
    pub intro_seen: bool,
    #[serde(default)]
    pub hold_annotations: bool,
    #[serde(default = "default_keep_annotations_on_hide")]
    pub keep_annotations_on_hide: bool,
    #[serde(default)]
    pub spotlight_enabled: bool,
    #[serde(default = "default_spotlight_radius")]
    pub spotlight_radius: f32,
    #[serde(default = "default_spotlight_dim_opacity")]
    pub spotlight_dim_opacity: f32,
    #[serde(default)]
    pub highlighter_mode: bool,
    #[serde(default = "default_quick_phrases")]
    pub quick_phrases: Vec<String>,
    #[serde(default)]
    pub opposite_side_stick: bool,
    #[serde(default)]
    pub spotlight_shape: SpotlightShape,
    #[serde(default = "default_pen_width_scale")]
    pub pen_width_scale: f32,
    #[serde(default = "default_eraser_radius")]
    pub eraser_radius: f32,
    #[serde(default = "default_true")]
    pub tap_ripples: bool,
    #[serde(default = "default_true")]
    pub smart_shapes: bool,
    #[serde(default = "default_typewriter_scale")]
    pub typewriter_scale: f32,
    #[serde(default)]
    pub hide_toolbar_from_capture: bool,
    #[serde(default = "default_true")]
    pub show_dock_icon: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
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
            tutorial_seen: false,
            intro_seen: false,
            hold_annotations: false,
            keep_annotations_on_hide: default_keep_annotations_on_hide(),
            spotlight_enabled: false,
            spotlight_radius: default_spotlight_radius(),
            spotlight_dim_opacity: default_spotlight_dim_opacity(),
            highlighter_mode: false,
            quick_phrases: default_quick_phrases(),
            opposite_side_stick: false,
            spotlight_shape: SpotlightShape::Circle,
            pen_width_scale: default_pen_width_scale(),
            eraser_radius: default_eraser_radius(),
            tap_ripples: true,
            smart_shapes: true,
            typewriter_scale: default_typewriter_scale(),
            hide_toolbar_from_capture: false,
            show_dock_icon: true,
        }
    }
}

impl Preferences {
    pub fn app_data_dir() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("dev", "tappy", "Tappy") {
            dirs.data_local_dir().to_path_buf()
        } else {
            PathBuf::from(".tappy")
        }
    }

    pub fn config_path() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("dev", "tappy", "Tappy") {
            dirs.config_dir().join("preferences.json")
        } else {
            PathBuf::from(".tappy/preferences.json")
        }
    }

    /// Clamps numeric values, rejects NaN/infinity, and restores safe defaults for empty fields.
    pub fn sanitize(&mut self) {
        let defaults = Self::default();
        if self.schema_version == 0 {
            self.schema_version = PREFERENCES_SCHEMA_VERSION;
        }
        self.pointer_size = sanitize_f32(
            self.pointer_size,
            defaults.pointer_size,
            POINTER_SIZE_MIN,
            POINTER_SIZE_MAX,
        );
        self.spotlight_radius = sanitize_f32(
            self.spotlight_radius,
            defaults.spotlight_radius,
            SPOTLIGHT_RADIUS_MIN,
            SPOTLIGHT_RADIUS_MAX,
        );
        self.spotlight_dim_opacity = sanitize_f32(
            self.spotlight_dim_opacity,
            defaults.spotlight_dim_opacity,
            SPOTLIGHT_DIM_MIN,
            SPOTLIGHT_DIM_MAX,
        );
        self.pen_width_scale = sanitize_f32(
            self.pen_width_scale,
            defaults.pen_width_scale,
            PEN_WIDTH_SCALE_MIN,
            PEN_WIDTH_SCALE_MAX,
        );
        self.eraser_radius = sanitize_f32(
            self.eraser_radius,
            defaults.eraser_radius,
            ERASER_RADIUS_MIN,
            ERASER_RADIUS_MAX,
        );
        self.typewriter_scale = sanitize_f32(
            self.typewriter_scale,
            defaults.typewriter_scale,
            TYPEWRITER_SCALE_MIN,
            TYPEWRITER_SCALE_MAX,
        );
        self.fade_seconds = sanitize_fade_seconds(self.fade_seconds, defaults.fade_seconds);

        let selected = self.selected_style.trim();
        if selected.is_empty() {
            self.selected_style = defaults.selected_style;
        } else if selected.len() != self.selected_style.len() {
            self.selected_style = selected.to_string();
        }

        self.pinned_styles =
            sanitize_string_list(std::mem::take(&mut self.pinned_styles), MAX_PINNED);
        if self.pinned_styles.is_empty() {
            self.pinned_styles = defaults.pinned_styles;
        }

        self.quick_phrases = sanitize_quick_phrases(std::mem::take(&mut self.quick_phrases));

        self.toggle_shortcut = crate::hotkeys::normalize_shortcut(&self.toggle_shortcut)
            .unwrap_or_else(Shortcut::toggle_default);
        self.clear_shortcut = crate::hotkeys::normalize_shortcut(&self.clear_shortcut)
            .unwrap_or_else(Shortcut::clear_default);
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(meta) if !meta.is_file() || meta.len() > MAX_PREFS_FILE_BYTES => {
                log::warn!(
                    "Ignoring non-regular or oversized preferences file at {} ({} bytes); using defaults",
                    path.display(),
                    meta.len()
                );
                return Self::default();
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                log::warn!(
                    "Failed to stat preferences at {}: {e}; using defaults",
                    path.display()
                );
                return Self::default();
            }
            Ok(_) => {}
        }

        match fs::read_to_string(path) {
            Ok(data) => match serde_json::from_str::<Self>(&data) {
                Ok(mut prefs) => {
                    prefs.sanitize();
                    prefs
                }
                Err(e) => {
                    let backup = unique_backup_path_for(path);
                    match fs::copy(path, &backup) {
                        Ok(_) => log::warn!(
                            "Failed to parse preferences at {}: {e}; backed up original file to {}",
                            path.display(),
                            backup.display()
                        ),
                        Err(be) => log::warn!(
                            "Failed to parse preferences at {}: {e}; backup to {} also failed ({be})",
                            path.display(),
                            backup.display()
                        ),
                    }
                    if let Some(recovered) = recover_partial_preferences(&data) {
                        log::info!(
                            "Recovered valid preference fields from partially corrupted {}",
                            path.display()
                        );
                        recovered
                    } else {
                        Self::default()
                    }
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                log::warn!(
                    "Failed to read preferences at {}: {e}; using defaults",
                    path.display()
                );
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let path = Self::config_path();
        if let Err(e) = self.save_to_path(&path) {
            log::warn!("Failed to save preferences to {}: {e}", path.display());
        }
    }

    /// Atomically writes sanitized preferences to `path` via a unique temp file + sync + rename.
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut sanitized = self.clone();
        sanitized.sanitize();
        let json = serde_json::to_string_pretty(&sanitized)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

        write_file_atomic(path, json.as_bytes(), true)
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
        let tutorial_seen = self.tutorial_seen;
        let intro_seen = self.intro_seen;
        *self = Self::default();
        self.first_run_hint_shown = hint;
        self.tutorial_seen = tutorial_seen;
        self.intro_seen = intro_seen;
    }
}

/// Atomically writes `content` to `path` via a unique sibling `.tmp` file + rename.
/// On Windows, retries transient sharing/AV-scanner locks (`ERROR_ACCESS_DENIED` = 5,
/// `ERROR_SHARING_VIOLATION` = 32) with short exponential backoff without ever deleting the
/// existing destination file first.
pub fn write_file_atomic(path: &Path, content: &[u8], sync: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let seq = SAVE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let tmp = path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"));

    let write_result = (|| -> io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(content)?;
        if sync {
            f.sync_all()?;
        }
        Ok(())
    })();

    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    let mut last_err = None;
    for attempt in 0..5u32 {
        match fs::rename(&tmp, path) {
            Ok(()) => {
                #[cfg(unix)]
                if sync {
                    sync_parent_dir(path);
                }
                return Ok(());
            }
            Err(e) => {
                let retryable = e.kind() == io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5) | Some(32));
                last_err = Some(e);
                if !retryable || attempt == 4 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5u64 << attempt));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap_or_else(|| io::Error::other("atomic rename failed")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_prefs_path(label: &str) -> PathBuf {
        let seq = SAVE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir()
            .join(format!("tappy_prefs_test_{}_{}_{}", label, std::process::id(), seq))
            .join("preferences.json")
    }

    #[test]
    fn preferences_roundtrip_json() {
        let prefs = Preferences {
            pointer_size: 0.16,
            ink_choice: InkChoice::Blue,
            tap_sound: TapSoundChoice::Coin,
            hold_annotations: true,
            keep_annotations_on_hide: false,
            spotlight_enabled: true,
            spotlight_radius: 240.0,
            spotlight_dim_opacity: 0.7,
            highlighter_mode: true,
            quick_phrases: vec!["CHECK THIS".into(), "DONE".into()],
            opposite_side_stick: true,
            ..Preferences::default()
        };
        let json = serde_json::to_string(&prefs).unwrap();
        let parsed: Preferences = serde_json::from_str(&json).unwrap();
        assert!((parsed.pointer_size - 0.16).abs() < 1e-6);
        assert_eq!(parsed.ink_choice, InkChoice::Blue);
        assert_eq!(parsed.tap_sound, TapSoundChoice::Coin);
        assert!(parsed.hold_annotations);
        assert!(!parsed.keep_annotations_on_hide);
        assert!(parsed.spotlight_enabled);
        assert!((parsed.spotlight_radius - 240.0).abs() < 1e-6);
        assert!((parsed.spotlight_dim_opacity - 0.7).abs() < 1e-6);
        assert!(parsed.highlighter_mode);
        assert_eq!(parsed.quick_phrases, vec!["CHECK THIS", "DONE"]);
        assert!(parsed.opposite_side_stick);
    }

    #[test]
    fn preferences_legacy_json_defaults() {
        let legacy = r#"{"pointer_size": 0.15, "selected_style": "robot"}"#;
        let parsed: Preferences = serde_json::from_str(legacy).unwrap();
        assert!((parsed.pointer_size - 0.15).abs() < 1e-6);
        assert_eq!(parsed.selected_style, "robot");
        assert!(!parsed.hold_annotations);
        assert!(parsed.keep_annotations_on_hide);
        assert!(!parsed.spotlight_enabled);
        assert!((parsed.spotlight_radius - 180.0).abs() < 1e-6);
        assert!((parsed.spotlight_dim_opacity - 0.55).abs() < 1e-6);
        assert!(!parsed.highlighter_mode);
        assert_eq!(parsed.quick_phrases, default_quick_phrases());
        assert!(!parsed.opposite_side_stick);
    }

    #[test]
    fn sanitize_clamps_out_of_range_and_non_finite_values() {
        let defaults = Preferences::default();
        let mut prefs = Preferences {
            pointer_size: f32::NAN,
            spotlight_radius: f32::INFINITY,
            spotlight_dim_opacity: f32::NEG_INFINITY,
            fade_seconds: f64::NAN,
            selected_style: "   ".into(),
            pinned_styles: vec!["".into(), "  ".into()],
            quick_phrases: vec!["  TODO ".into(), "".into(), "TODO".into(), "DONE".into()],
            toggle_shortcut: Shortcut {
                key: " ".into(),
                ..Shortcut::toggle_default()
            },
            clear_shortcut: Shortcut {
                key: "".into(),
                ..Shortcut::clear_default()
            },
            ..Preferences::default()
        };
        prefs.sanitize();

        assert!((prefs.pointer_size - defaults.pointer_size).abs() < 1e-6);
        assert!((prefs.spotlight_radius - defaults.spotlight_radius).abs() < 1e-6);
        assert!((prefs.spotlight_dim_opacity - defaults.spotlight_dim_opacity).abs() < 1e-6);
        assert!((prefs.fade_seconds - defaults.fade_seconds).abs() < 1e-6);
        assert_eq!(prefs.selected_style, defaults.selected_style);
        assert_eq!(prefs.pinned_styles, defaults.pinned_styles);
        assert_eq!(prefs.quick_phrases, vec!["TODO", "DONE"]);
        assert_eq!(prefs.toggle_shortcut, Shortcut::toggle_default());
        assert_eq!(prefs.clear_shortcut, Shortcut::clear_default());

        // Test clamping finite extreme values + preserving fade_seconds == 0.0.
        prefs.pointer_size = 9.0;
        prefs.spotlight_radius = 5.0;
        prefs.spotlight_dim_opacity = 5.0;
        prefs.fade_seconds = 0.0;
        prefs.pinned_styles = (0..20).map(|i| format!("style{i}")).collect();
        prefs.sanitize();
        assert!((prefs.pointer_size - POINTER_SIZE_MAX).abs() < 1e-6);
        assert!((prefs.spotlight_radius - SPOTLIGHT_RADIUS_MIN).abs() < 1e-6);
        assert!((prefs.spotlight_dim_opacity - SPOTLIGHT_DIM_MAX).abs() < 1e-6);
        assert_eq!(prefs.fade_seconds, 0.0);
        assert_eq!(prefs.pinned_styles.len(), MAX_PINNED);

        // Positive tiny/huge fade_seconds clamp to [FADE_SECONDS_MIN, FADE_SECONDS_MAX]; negative resets.
        prefs.fade_seconds = 0.01;
        prefs.sanitize();
        assert!((prefs.fade_seconds - FADE_SECONDS_MIN).abs() < 1e-6);
        prefs.fade_seconds = 9999.0;
        prefs.sanitize();
        assert!((prefs.fade_seconds - FADE_SECONDS_MAX).abs() < 1e-6);
        prefs.fade_seconds = -2.0;
        prefs.sanitize();
        assert!((prefs.fade_seconds - defaults.fade_seconds).abs() < 1e-6);
    }

    #[test]
    fn load_from_path_falls_back_on_corrupted_or_missing_json_and_creates_backup() {
        let path = temp_prefs_path("corrupt");
        let dir = path.parent().unwrap().to_path_buf();
        let backup = backup_path_for(&path);

        // Missing file -> defaults, no backup created.
        let missing = Preferences::load_from_path(&path);
        assert_eq!(missing.selected_style, Preferences::default().selected_style);
        assert_eq!(missing.schema_version, PREFERENCES_SCHEMA_VERSION);
        assert!(!backup.exists());

        // Corrupted JSON -> backs up original bytes to `.bak` and returns defaults.
        let bad_payload = "{ not valid json !!!";
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, bad_payload).unwrap();
        let corrupt = Preferences::load_from_path(&path);
        assert_eq!(corrupt.selected_style, Preferences::default().selected_style);
        assert!((corrupt.pointer_size - Preferences::default().pointer_size).abs() < 1e-6);
        assert!(backup.exists(), "expected corrupt backup at {}", backup.display());
        assert_eq!(fs::read_to_string(&backup).unwrap(), bad_payload);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn schema_version_defaults_for_legacy_json_and_sanitizes_zero() {
        let legacy = r#"{"selected_style": "coral"}"#;
        let parsed: Preferences = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.schema_version, PREFERENCES_SCHEMA_VERSION);

        let mut zero = Preferences {
            schema_version: 0,
            ..Preferences::default()
        };
        zero.sanitize();
        assert_eq!(zero.schema_version, PREFERENCES_SCHEMA_VERSION);
    }

    #[test]
    fn atomic_save_and_load_roundtrip_leaves_no_temp_files() {
        let path = temp_prefs_path("atomic");
        let dir = path.parent().unwrap().to_path_buf();

        let prefs = Preferences {
            pointer_size: 99.0, // should be sanitized on save
            selected_style: " robot ".into(),
            fade_seconds: 12.5,
            spotlight_enabled: true,
            spotlight_radius: 300.0,
            ..Preferences::default()
        };
        prefs.save_to_path(&path).unwrap();

        // Overwrite existing file atomically.
        let prefs2 = Preferences {
            selected_style: "coral".into(),
            fade_seconds: 0.0,
            ..prefs
        };
        prefs2.save_to_path(&path).unwrap();

        let loaded = Preferences::load_from_path(&path);
        assert!((loaded.pointer_size - POINTER_SIZE_MAX).abs() < 1e-6);
        assert_eq!(loaded.selected_style, "coral");
        assert_eq!(loaded.fade_seconds, 0.0);
        assert!(loaded.spotlight_enabled);
        assert!((loaded.spotlight_radius - 300.0).abs() < 1e-6);

        // Ensure no stray `.tmp` files remain.
        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["preferences.json"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_preserves_first_run_hint_and_tutorial_seen() {
        let mut prefs = Preferences {
            first_run_hint_shown: true,
            tutorial_seen: true,
            selected_style: "robot".into(),
            hold_annotations: true,
            ..Preferences::default()
        };
        prefs.reset();
        assert!(prefs.first_run_hint_shown);
        assert!(prefs.tutorial_seen);
        assert_eq!(prefs.selected_style, "lavender");
        assert!(!prefs.hold_annotations);
    }

    #[test]
    fn partial_corrupt_json_recovers_valid_fields_and_creates_backup() {
        let path = temp_prefs_path("partial");
        let dir = path.parent().unwrap().to_path_buf();
        let backup = backup_path_for(&path);
        fs::create_dir_all(&dir).unwrap();

        // `tap_sound` has an unknown enum variant and `pointer_size` has wrong type,
        // while `selected_style`, `hold_annotations`, and `quick_phrases` are valid.
        let payload = r#"{
            "selected_style": "robot",
            "hold_annotations": true,
            "tap_sound": "nonexistent_sound_v99",
            "pointer_size": "not-a-number",
            "quick_phrases": ["SHIP IT", "Q&A"]
        }"#;
        fs::write(&path, payload).unwrap();

        let loaded = Preferences::load_from_path(&path);
        let defaults = Preferences::default();
        assert_eq!(loaded.selected_style, "robot");
        assert!(loaded.hold_annotations);
        assert_eq!(loaded.quick_phrases, vec!["SHIP IT", "Q&A"]);
        assert_eq!(loaded.tap_sound, defaults.tap_sound);
        assert!((loaded.pointer_size - defaults.pointer_size).abs() < 1e-6);
        assert!(backup.exists(), "expected backup at {}", backup.display());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_handles_drawing_sliders_shortcuts_and_quick_phrases() {
        let defaults = Preferences::default();
        let long_phrase = "X".repeat(MAX_QUICK_PHRASE_LEN + 20);
        let mut prefs = Preferences {
            pen_width_scale: f32::NAN,
            eraser_radius: f32::INFINITY,
            typewriter_scale: -99.0,
            toggle_shortcut: Shortcut {
                ctrl: true,
                alt: true,
                shift: false,
                meta: false,
                key: "return".into(),
            },
            clear_shortcut: Shortcut {
                ctrl: true,
                alt: true,
                shift: false,
                meta: false,
                key: "NOT_A_KEY".into(),
            },
            quick_phrases: vec![
                "  Hello\nWorld\t ".into(),
                "hello world".into(), // case-insensitive duplicate
                long_phrase,
                "\n\t".into(),
            ],
            ..Preferences::default()
        };
        prefs.sanitize();

        assert!((prefs.pen_width_scale - defaults.pen_width_scale).abs() < 1e-6);
        assert!((prefs.eraser_radius - defaults.eraser_radius).abs() < 1e-6);
        assert!((prefs.typewriter_scale - TYPEWRITER_SCALE_MIN).abs() < 1e-6);
        assert_eq!(prefs.toggle_shortcut.key, "ENTER");
        assert_eq!(prefs.clear_shortcut, Shortcut::clear_default());
        assert_eq!(prefs.quick_phrases.len(), 2);
        assert_eq!(prefs.quick_phrases[0], "Hello World");
        assert_eq!(prefs.quick_phrases[1].chars().count(), MAX_QUICK_PHRASE_LEN);
    }

    #[test]
    fn second_corruption_preserves_existing_backup_without_clobbering() {
        let path = temp_prefs_path("multi_corrupt");
        let dir = path.parent().unwrap().to_path_buf();
        fs::create_dir_all(&dir).unwrap();

        let first_bad = "{ first corrupt payload";
        fs::write(&path, first_bad).unwrap();
        let _ = Preferences::load_from_path(&path);

        let second_bad = "{ second corrupt payload";
        fs::write(&path, second_bad).unwrap();
        let _ = Preferences::load_from_path(&path);

        let primary_backup = backup_path_for(&path);
        let secondary_backup = path.with_file_name("preferences.json.bak.1");
        assert!(primary_backup.exists());
        assert!(secondary_backup.exists());
        assert_eq!(fs::read_to_string(&primary_backup).unwrap(), first_bad);
        assert_eq!(fs::read_to_string(&secondary_backup).unwrap(), second_bad);

        let _ = fs::remove_dir_all(&dir);
    }
}
