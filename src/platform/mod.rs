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

    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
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
