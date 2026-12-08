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

#[derive(Debug, Clone, Copy)]
pub enum InputEvent {
    MouseDown { x: f64, y: f64 },
    MouseDragged { x: f64, y: f64 },
    MouseUp,
    RightClick { x: f64, y: f64 },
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
    Undo,
    Redo,
    SaveBoard,
    ClearAll,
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

pub fn hide_cursor() {
    imp::hide_cursor()
}

pub fn show_cursor() {
    imp::show_cursor()
}

pub fn reassert_cursor_hidden() {
    imp::reassert_cursor_hidden()
}

pub fn configure_overlay_window(window: &winit::window::Window) {
    imp::configure_overlay_window(window)
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    imp::configure_toolbar_window(window)
}

pub fn arrow_modifier_held() -> bool {
    imp::arrow_modifier_held()
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    imp::interact_modifier_held(key)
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
}

pub fn is_wayland() -> bool {
    #[cfg(target_os = "linux")]
    {
        imp::is_wayland()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub fn set_overlay_click_through(window: &winit::window::Window, click_through: bool) {
    #[cfg(target_os = "linux")]
    {
        imp::set_overlay_click_through(window, click_through);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, click_through);
    }
}

pub fn position_overlay_window(window: &winit::window::Window, rect: Rect) {
    #[cfg(target_os = "linux")]
    {
        imp::position_overlay_window(window, rect);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, rect);
    }
}

pub fn position_toolbar_window(window: &winit::window::Window, rect: Rect) {
    #[cfg(target_os = "linux")]
    {
        imp::position_toolbar_window(window, rect);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, rect);
    }
}

pub fn update_wayland_cursor(x: f64, y: f64) {
    #[cfg(target_os = "linux")]
    {
        imp::update_wayland_cursor(x, y);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (x, y);
    }
}

pub fn update_wayland_modifiers(ctrl: bool, alt: bool, meta: bool) {
    #[cfg(target_os = "linux")]
    {
        imp::update_wayland_modifiers(ctrl, alt, meta);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (ctrl, alt, meta);
    }
}
