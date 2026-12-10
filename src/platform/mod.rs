use crate::preferences::InteractKey;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as imp;

#[allow(dead_code)]
pub mod hyprland;

/// Embedded 512x512 macOS/cross-platform application icon PNG.
pub const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/app_icon.png");

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    pub fn is_empty(&self) -> bool {
        !(self.width > 0.0 && self.height > 0.0)
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn contains(&self, px: f64, py: f64) -> bool {
        if self.is_empty() || !px.is_finite() || !py.is_finite() {
            return false;
        }
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    pub fn distance_sq_to_point(&self, px: f64, py: f64) -> f64 {
        if self.is_empty() || !px.is_finite() || !py.is_finite() {
            return f64::INFINITY;
        }
        let cx = px.clamp(self.x, self.x + self.width);
        let cy = py.clamp(self.y, self.y + self.height);
        let dx = px - cx;
        let dy = py - cy;
        dx * dx + dy * dy
    }
}

/// Converts a Cocoa bottom-left screen frame into global top-left coordinates
/// matching `CGEventGetLocation`, given the primary screen's height.
pub fn cocoa_frame_to_top_left(
    primary_height: f64,
    origin_x: f64,
    origin_y: f64,
    width: f64,
    height: f64,
) -> Rect {
    let top_y = primary_height - (origin_y + height);
    Rect::new(origin_x, top_y, width, height)
}

/// Computes the top menu-bar pass-through strip for a Cocoa screen in top-left global coordinates.
/// Uses the actual top inset (`frame.max_y - visible_frame.max_y`, which covers MacBook notches)
/// while preserving at least a 26 pt strip when the menu bar is auto-hidden.
pub fn cocoa_menu_bar_rect(
    primary_height: f64,
    frame_origin_x: f64,
    frame_origin_y: f64,
    frame_width: f64,
    frame_height: f64,
    visible_origin_y: f64,
    visible_height: f64,
) -> Rect {
    let top_left = cocoa_frame_to_top_left(
        primary_height,
        frame_origin_x,
        frame_origin_y,
        frame_width,
        frame_height,
    );
    let frame_max_y = frame_origin_y + frame_height;
    let visible_max_y = visible_origin_y + visible_height;
    let top_inset = (frame_max_y - visible_max_y).max(0.0);
    let bar_height = top_inset.clamp(26.0, 64.0).min(frame_height.max(0.0));
    Rect::new(top_left.x, top_left.y, top_left.width, bar_height)
}

/// Selects the screen containing `(cx, cy)`, or the nearest non-empty screen if the cursor
/// lands slightly outside screen bounds due to fractional scaling or display edges.
pub fn select_screen_for_cursor(screens: &[ScreenInfo], cx: f64, cy: f64) -> ScreenInfo {
    if screens.is_empty() {
        return ScreenInfo::default();
    }
    if let Some(hit) = screens.iter().find(|s| s.frame.contains(cx, cy)) {
        return *hit;
    }
    screens
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = a.frame.distance_sq_to_point(cx, cy);
            let db = b.frame.distance_sq_to_point(cx, cy);
            da.total_cmp(&db)
        })
        .unwrap_or(screens[0])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenInfo {
    pub frame: Rect,
    pub scale_factor: f64,
}

impl Default for ScreenInfo {
    fn default() -> Self {
        Self {
            frame: Rect::new(0.0, 0.0, 1440.0, 900.0),
            scale_factor: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    MouseDown { x: f64, y: f64 },
    MouseDragged { x: f64, y: f64 },
    MouseUp,
    RightClick { x: f64, y: f64 },
    Scroll { delta_y: f32, shift: bool },
    InteractDown,
    InteractUp,
    ArrowModifier(bool),
    InteractModifier(bool),
    ToggleClickThrough,
    EscapePressed,
    KeyChar(char),
    KeyBackspace,
    KeyEnter,
    KeyPin,
    KeySelectAll,
    Undo,
    Redo,
    SaveBoard,
    ClearAll,
    ToggleSpotlight,
    ToggleHighlighter,
    ToggleHold,
    ToggleEraser,
    PinSpotlight,
    CycleSpotlightShape,
    AddFocusStop,
    NextFocusStop,
    PrevFocusStop,
    PickPinnedStyle(usize),
    PenWidthStep(i8),
}

pub use imp::InputHook;

pub fn has_input_permission() -> bool {
    imp::has_input_permission()
}

pub fn request_input_permission() {
    imp::request_input_permission()
}

pub fn cursor_position() -> (f64, f64) {
    imp::cursor_position()
}

pub fn active_screen_for_cursor(x: f64, y: f64) -> ScreenInfo {
    imp::active_screen_for_cursor(x, y)
}

pub fn active_work_area(screen: ScreenInfo) -> Rect {
    imp::active_work_area(screen)
}

pub fn is_in_system_bar(x: f64, y: f64) -> bool {
    imp::is_in_system_bar(x, y)
}

pub fn hide_cursor() {
    imp::hide_cursor()
}

pub fn show_cursor() {
    imp::show_cursor()
}

pub fn reassert_cursor_hidden() {
    imp::reassert_cursor_hidden()
}

pub fn prepare_for_windows() {
    imp::prepare_for_windows()
}

pub fn configure_overlay_window(window: &winit::window::Window) {
    imp::configure_overlay_window(window)
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    imp::configure_toolbar_window(window)
}

/// Whether the toolbar window really sits at `rect` (see the Linux implementation).
pub fn toolbar_window_placed(rect: Rect) -> bool {
    #[cfg(target_os = "linux")]
    return imp::toolbar_window_placed(rect);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = rect;
        true
    }
}

/// Stops a hidden overlay/toolbar from taking input where hiding does not unmap it.
pub fn release_hidden_window_input(window: &winit::window::Window) {
    #[cfg(target_os = "linux")]
    imp::release_hidden_window_input(window);
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

pub fn position_overlay_window(window: &winit::window::Window, frame: Rect) {
    imp::position_overlay_window(window, frame)
}

pub fn position_toolbar_window(window: &winit::window::Window, rect: Rect) {
    imp::position_toolbar_window(window, rect)
}

pub fn set_overlay_click_through(window: &winit::window::Window, click_through: bool) {
    imp::set_overlay_click_through(window, click_through)
}

pub fn set_window_capture_excluded(window: &winit::window::Window, excluded: bool) {
    imp::set_window_capture_excluded(window, excluded)
}

/// Shows or hides Tappy's Dock icon on macOS and applies the custom app icon image.
/// No-op on other platforms.
pub fn set_dock_icon_visible(visible: bool) {
    #[cfg(target_os = "macos")]
    imp::set_dock_icon_visible(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = visible;
}

/// Brings the floating Cinema Intro HUD to keyboard focus (including activating the app on macOS
/// so Esc / Space / Enter work immediately without needing an extra focus click).
pub fn focus_intro_window(window: &winit::window::Window) {
    #[cfg(target_os = "macos")]
    imp::focus_intro_window(window);
    #[cfg(not(target_os = "macos"))]
    window.focus_window();
}

pub fn set_toolbar_focusable(window: &winit::window::Window, focusable: bool) {
    imp::set_toolbar_focusable(window, focusable)
}

pub fn set_toolbar_click_through(window: &winit::window::Window, click_through: bool) {
    imp::set_toolbar_click_through(window, click_through)
}

pub fn set_high_res_timer(on: bool) {
    imp::set_high_res_timer(on)
}

pub fn is_wayland() -> bool {
    imp::is_wayland()
}

pub fn update_wayland_cursor(x: f64, y: f64) {
    imp::update_wayland_cursor(x, y)
}

pub fn update_wayland_modifiers(ctrl: bool, alt: bool, meta: bool, shift: bool) {
    imp::update_wayland_modifiers(ctrl, alt, meta, shift)
}

pub fn arrow_modifier_held() -> bool {
    imp::arrow_modifier_held()
}

pub fn shift_modifier_held() -> bool {
    imp::shift_modifier_held()
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    imp::interact_modifier_held(key)
}

/// Converts a Windows effective DPI value (96 = 100%, 144 = 150%, 192 = 200%) into a clamped
/// logical scale factor.
pub fn windows_dpi_to_scale(dpi: u32) -> f64 {
    if dpi == 0 {
        1.0
    } else {
        (dpi as f64 / 96.0).clamp(1.0, 4.0)
    }
}

/// Recognizes Windows' synthetic AltGr `VK_LCONTROL` (0xA2) event emitted by `kbdclass`/`win32k`
/// with scan code `0x21D` (541) right alongside `VK_RMENU`.
pub fn is_altgr_synthetic_lctrl(vk: u16, scan_code: u32) -> bool {
    vk == 0xA2 && scan_code == 0x21D
}

/// Maps a persisted `Shortcut.key` label to its Windows virtual-key code (`VK_*`) so
/// `WH_KEYBOARD_LL` can pass rebound global hotkeys straight through to `RegisterHotKey`.
pub fn shortcut_key_to_windows_vk(key: &str) -> Option<u16> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if upper.len() == 1 {
        let b = upper.as_bytes()[0];
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b as u16);
        }
    }
    match upper.as_str() {
        "DIGIT0" => Some(0x30),
        "DIGIT1" => Some(0x31),
        "DIGIT2" => Some(0x32),
        "DIGIT3" => Some(0x33),
        "DIGIT4" => Some(0x34),
        "DIGIT5" => Some(0x35),
        "DIGIT6" => Some(0x36),
        "DIGIT7" => Some(0x37),
        "DIGIT8" => Some(0x38),
        "DIGIT9" => Some(0x39),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "F13" => Some(0x7C),
        "F14" => Some(0x7D),
        "F15" => Some(0x7E),
        "F16" => Some(0x7F),
        "F17" => Some(0x80),
        "F18" => Some(0x81),
        "F19" => Some(0x82),
        "F20" => Some(0x83),
        "F21" => Some(0x84),
        "F22" => Some(0x85),
        "F23" => Some(0x86),
        "F24" => Some(0x87),
        "SPACE" => Some(0x20),
        "ENTER" | "RETURN" => Some(0x0D),
        "TAB" => Some(0x09),
        "BACKSPACE" | "BACK" => Some(0x08),
        "DELETE" | "DEL" => Some(0x2E),
        "INSERT" | "INS" => Some(0x2D),
        "ESCAPE" | "ESC" => Some(0x1B),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "LEFT" | "ARROWLEFT" => Some(0x25),
        "UP" | "ARROWUP" => Some(0x26),
        "RIGHT" | "ARROWRIGHT" => Some(0x27),
        "DOWN" | "ARROWDOWN" => Some(0x28),
        "-" | "MINUS" => Some(0xBD),
        "=" | "EQUAL" | "EQUALS" | "PLUS" => Some(0xBB),
        "[" | "BRACKETLEFT" => Some(0xDB),
        "]" | "BRACKETRIGHT" => Some(0xDD),
        "\\" | "BACKSLASH" => Some(0xDC),
        ";" | "SEMICOLON" => Some(0xBA),
        "'" | "QUOTE" | "APOSTROPHE" => Some(0xDE),
        "," | "COMMA" => Some(0xBC),
        "." | "PERIOD" => Some(0xBE),
        "/" | "SLASH" => Some(0xBF),
        "`" | "BACKQUOTE" | "GRAVE" => Some(0xC0),
        _ => None,
    }
}

/// Composes a Windows `ToUnicodeEx` spacing dead-key character with a following base character
/// into its precomposed NFC character, without mutating Windows' kernel keyboard buffer.
pub fn compose_dead_key(dead: char, base: char) -> Option<char> {
    if base == ' ' {
        return Some(dead);
    }
    match dead {
        '\'' | '´' => match base {
            'a' => Some('á'),
            'A' => Some('Á'),
            'e' => Some('é'),
            'E' => Some('É'),
            'i' => Some('í'),
            'I' => Some('Í'),
            'o' => Some('ó'),
            'O' => Some('Ó'),
            'u' => Some('ú'),
            'U' => Some('Ú'),
            'y' => Some('ý'),
            'Y' => Some('Ý'),
            'c' => Some('ć'),
            'C' => Some('Ć'),
            'n' => Some('ń'),
            'N' => Some('Ń'),
            's' => Some('ś'),
            'S' => Some('Ś'),
            'z' => Some('ź'),
            'Z' => Some('Ź'),
            _ => None,
        },
        '`' => match base {
            'a' => Some('à'),
            'A' => Some('À'),
            'e' => Some('è'),
            'E' => Some('È'),
            'i' => Some('ì'),
            'I' => Some('Ì'),
            'o' => Some('ò'),
            'O' => Some('Ò'),
            'u' => Some('ù'),
            'U' => Some('Ù'),
            _ => None,
        },
        '^' | 'ˆ' => match base {
            'a' => Some('â'),
            'A' => Some('Â'),
            'e' => Some('ê'),
            'E' => Some('Ê'),
            'i' => Some('î'),
            'I' => Some('Î'),
            'o' => Some('ô'),
            'O' => Some('Ô'),
            'u' => Some('û'),
            'U' => Some('Û'),
            _ => None,
        },
        '~' | '˜' => match base {
            'a' => Some('ã'),
            'A' => Some('Ã'),
            'n' => Some('ñ'),
            'N' => Some('Ñ'),
            'o' => Some('õ'),
            'O' => Some('Õ'),
            _ => None,
        },
        '"' | '¨' => match base {
            'a' => Some('ä'),
            'A' => Some('Ä'),
            'e' => Some('ë'),
            'E' => Some('Ë'),
            'i' => Some('ï'),
            'I' => Some('Ï'),
            'o' => Some('ö'),
            'O' => Some('Ö'),
            'u' => Some('ü'),
            'U' => Some('Ü'),
            'y' => Some('ÿ'),
            'Y' => Some('Ÿ'),
            _ => None,
        },
        '¸' => match base {
            'c' => Some('ç'),
            'C' => Some('Ç'),
            _ => None,
        },
        '°' | '˚' => match base {
            'a' => Some('å'),
            'A' => Some('Å'),
            'u' => Some('ů'),
            'U' => Some('Ů'),
            _ => None,
        },
        'ˇ' => match base {
            'c' => Some('č'),
            'C' => Some('Č'),
            'd' => Some('ď'),
            'D' => Some('Ď'),
            'e' => Some('ě'),
            'E' => Some('Ě'),
            'n' => Some('ň'),
            'N' => Some('Ň'),
            'r' => Some('ř'),
            'R' => Some('Ř'),
            's' => Some('š'),
            'S' => Some('Š'),
            't' => Some('ť'),
            'T' => Some('Ť'),
            'z' => Some('ž'),
            'Z' => Some('Ž'),
            _ => None,
        },
        _ => None,
    }
}

/// Platform-agnostic double-Shift tap detector that rejects chorded modifiers (e.g. `Alt+Shift`,
/// `Ctrl+Shift+Z`, `Shift+Tab`) and interrupted presses.
#[derive(Debug, Default)]
pub struct DoubleShiftDetector {
    shift_down_at: Option<std::time::Instant>,
    last_tap_at: Option<std::time::Instant>,
    interrupted: bool,
}

impl DoubleShiftDetector {
    pub fn reset(&mut self) {
        self.shift_down_at = None;
        self.last_tap_at = None;
        self.interrupted = false;
    }

    pub fn interrupt(&mut self) {
        self.interrupted = true;
        self.last_tap_at = None;
    }

    pub fn on_shift_change(
        &mut self,
        shift_down: bool,
        other_modifiers_held: bool,
        now: std::time::Instant,
    ) -> bool {
        if other_modifiers_held {
            self.shift_down_at = None;
            self.interrupt();
            return false;
        }
        if shift_down {
            if self.shift_down_at.is_none() {
                self.shift_down_at = Some(now);
                self.interrupted = false;
            }
            return false;
        }
        let Some(down_at) = self.shift_down_at.take() else {
            return false;
        };
        if self.interrupted
            || now
                .checked_duration_since(down_at)
                .is_none_or(|d| d >= std::time::Duration::from_millis(300))
        {
            self.last_tap_at = None;
            return false;
        }
        if let Some(prev) = self.last_tap_at {
            if down_at
                .checked_duration_since(prev)
                .is_some_and(|gap| gap < std::time::Duration::from_millis(350))
            {
                self.last_tap_at = None;
                return true;
            }
        }
        self.last_tap_at = Some(now);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_and_empty_bounds() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert!(!r.is_empty());
        assert_eq!(r.right(), 110.0);
        assert_eq!(r.bottom(), 70.0);
        assert!(r.contains(10.0, 20.0));
        assert!(r.contains(110.0, 70.0));
        assert!(r.contains(50.0, 40.0));
        assert!(!r.contains(9.9, 40.0));
        assert!(!r.contains(110.1, 40.0));
        assert!(!r.contains(f64::NAN, 40.0));
        assert!(!r.contains(50.0, f64::INFINITY));

        let empty = Rect::default();
        assert!(empty.is_empty());
        assert!(!empty.contains(0.0, 0.0));

        let neg = Rect::new(0.0, 0.0, -10.0, 10.0);
        assert!(neg.is_empty());
        assert!(!neg.contains(0.0, 0.0));
    }

    #[test]
    fn cocoa_frame_flips_primary_and_secondary_displays() {
        // Primary display 1440x900 at Cocoa (0, 0)
        let primary = cocoa_frame_to_top_left(900.0, 0.0, 0.0, 1440.0, 900.0);
        assert_eq!(primary, Rect::new(0.0, 0.0, 1440.0, 900.0));

        // Secondary 1920x1080 directly ABOVE primary: Cocoa origin (0, 900)
        let above = cocoa_frame_to_top_left(900.0, 0.0, 900.0, 1920.0, 1080.0);
        assert_eq!(above, Rect::new(0.0, -1080.0, 1920.0, 1080.0));

        // Secondary 1920x1080 directly BELOW primary: Cocoa origin (0, -1080)
        let below = cocoa_frame_to_top_left(900.0, 0.0, -1080.0, 1920.0, 1080.0);
        assert_eq!(below, Rect::new(0.0, 900.0, 1920.0, 1080.0));

        // Secondary 1920x1080 to the RIGHT, bottom-aligned with primary: Cocoa origin (1440, 0)
        let right = cocoa_frame_to_top_left(900.0, 1440.0, 0.0, 1920.0, 1080.0);
        assert_eq!(right, Rect::new(1440.0, -180.0, 1920.0, 1080.0));
    }

    #[test]
    fn cocoa_menu_bar_rect_handles_notch_and_upper_display() {
        // Notched MacBook primary display: 1512x982, visible height 945 (37pt menu bar)
        let notched = cocoa_menu_bar_rect(982.0, 0.0, 0.0, 1512.0, 982.0, 0.0, 945.0);
        assert_eq!(notched, Rect::new(0.0, 0.0, 1512.0, 37.0));
        assert!(notched.contains(500.0, 35.0));
        assert!(!notched.contains(500.0, 40.0));

        // Secondary monitor ABOVE primary: Cocoa (0, 982) 1920x1080 -> top-left y = -1080
        // Auto-hidden menu bar (visible == frame) still keeps 26pt strip at the TOP of that display
        let upper = cocoa_menu_bar_rect(982.0, 0.0, 982.0, 1920.0, 1080.0, 982.0, 1080.0);
        assert_eq!(upper, Rect::new(0.0, -1080.0, 1920.0, 26.0));
        // Middle of upper monitor (-500) is NOT in the menu bar!
        assert!(!upper.contains(960.0, -500.0));
        // Top of upper monitor (-1070) IS in its menu bar!
        assert!(upper.contains(960.0, -1070.0));
    }

    #[test]
    fn select_screen_for_cursor_picks_containing_or_nearest() {
        let primary = ScreenInfo {
            frame: Rect::new(0.0, 0.0, 1440.0, 900.0),
            scale_factor: 2.0,
        };
        let right = ScreenInfo {
            frame: Rect::new(1440.0, -180.0, 1920.0, 1080.0),
            scale_factor: 1.0,
        };
        let above = ScreenInfo {
            frame: Rect::new(0.0, -1080.0, 1440.0, 1080.0),
            scale_factor: 2.0,
        };
        let screens = [primary, right, above];

        assert_eq!(select_screen_for_cursor(&screens, 700.0, 450.0), primary);
        assert_eq!(select_screen_for_cursor(&screens, 2000.0, 300.0), right);
        assert_eq!(select_screen_for_cursor(&screens, 500.0, -500.0), above);

        // Slightly outside right monitor's right edge -> nearest is `right`, NOT primary
        assert_eq!(select_screen_for_cursor(&screens, 3365.0, 300.0), right);
        // Empty slice falls back to default
        assert_eq!(select_screen_for_cursor(&[], 10.0, 10.0), ScreenInfo::default());
    }

    #[test]
    fn windows_dpi_scale_and_altgr_and_dead_keys_and_vk_mapping() {
        assert_eq!(windows_dpi_to_scale(0), 1.0);
        assert_eq!(windows_dpi_to_scale(96), 1.0);
        assert!((windows_dpi_to_scale(144) - 1.5).abs() < 1e-6);
        assert_eq!(windows_dpi_to_scale(192), 2.0);
        assert_eq!(windows_dpi_to_scale(960), 4.0);

        assert!(is_altgr_synthetic_lctrl(0xA2, 0x21D));
        assert!(!is_altgr_synthetic_lctrl(0xA2, 0x01D));
        assert!(!is_altgr_synthetic_lctrl(0xA3, 0x21D));

        assert_eq!(compose_dead_key('\'', 'e'), Some('é'));
        assert_eq!(compose_dead_key('´', 'a'), Some('á'));
        assert_eq!(compose_dead_key('^', 'o'), Some('ô'));
        assert_eq!(compose_dead_key('~', 'n'), Some('ñ'));
        assert_eq!(compose_dead_key('"', 'u'), Some('ü'));
        assert_eq!(compose_dead_key('ˇ', 's'), Some('š'));
        assert_eq!(compose_dead_key('\'', ' '), Some('\''));
        assert_eq!(compose_dead_key('\'', 'x'), None);

        assert_eq!(shortcut_key_to_windows_vk("h"), Some(0x48));
        assert_eq!(shortcut_key_to_windows_vk("X"), Some(0x58));
        assert_eq!(shortcut_key_to_windows_vk("F9"), Some(0x78));
        assert_eq!(shortcut_key_to_windows_vk("Backspace"), Some(0x08));
        assert_eq!(shortcut_key_to_windows_vk("["), Some(0xDB));
        assert_eq!(shortcut_key_to_windows_vk(""), None);
    }

    #[test]
    fn shared_double_shift_rejects_alt_shift_and_interrupted_chords() {
        let mut det = DoubleShiftDetector::default();
        let t0 = std::time::Instant::now();

        // Fast clean double-tap triggers once
        assert!(!det.on_shift_change(true, false, t0));
        assert!(!det.on_shift_change(false, false, t0 + std::time::Duration::from_millis(60)));
        assert!(!det.on_shift_change(true, false, t0 + std::time::Duration::from_millis(140)));
        assert!(det.on_shift_change(false, false, t0 + std::time::Duration::from_millis(200)));

        // Alt+Shift layout switch never triggers
        let t1 = t0 + std::time::Duration::from_secs(1);
        assert!(!det.on_shift_change(true, true, t1));
        assert!(!det.on_shift_change(false, true, t1 + std::time::Duration::from_millis(40)));
        assert!(!det.on_shift_change(true, false, t1 + std::time::Duration::from_millis(100)));
        assert!(!det.on_shift_change(false, false, t1 + std::time::Duration::from_millis(150)));

        // Shift+Tab interrupted by Tab never triggers
        let t2 = t0 + std::time::Duration::from_secs(2);
        assert!(!det.on_shift_change(true, false, t2));
        det.interrupt();
        assert!(!det.on_shift_change(false, false, t2 + std::time::Duration::from_millis(50)));
        assert!(!det.on_shift_change(true, false, t2 + std::time::Duration::from_millis(100)));
        assert!(!det.on_shift_change(false, false, t2 + std::time::Duration::from_millis(150)));
    }
}
