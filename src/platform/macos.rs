use crate::platform::{
    cocoa_frame_to_top_left, cocoa_menu_bar_rect, select_screen_for_cursor, InputEvent, Rect,
    ScreenInfo,
};
use crate::preferences::InteractKey;
use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSColor, NSImage, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior, NSWindowSharingType,
};
use objc2_foundation::NSData;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

type CGDirectDisplayID = u32;
type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CGEventMask = u64;
type CGEventType = u32;
type CGEventFlags = u64;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;

const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
const K_CG_EVENT_RIGHT_MOUSE_DRAGGED: u32 = 7;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_SCROLL_WHEEL: u32 = 22;
const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;
const K_CG_EVENT_OTHER_MOUSE_DRAGGED: u32 = 27;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFFFFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFFFFFF;

const K_CG_EVENT_FLAG_MASK_SHIFT: u64 = 0x0002_0000;
const K_CG_EVENT_FLAG_MASK_CONTROL: u64 = 0x0004_0000;
const K_CG_EVENT_FLAG_MASK_ALTERNATE: u64 = 0x0008_0000;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE: i32 = 1;
const K_CG_MOUSE_EVENT_BUTTON_NUMBER: u32 = 3;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_CG_SCROLL_WHEEL_EVENT_DELTA_AXIS_1: u32 = 11;
const K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1: u32 = 96;

const BTN_LEFT: u8 = 1 << 0;
const BTN_RIGHT: u8 = 1 << 1;
const BTN_MIDDLE: u8 = 1 << 2;
const BTN_OTHER: u8 = 1 << 3;
const K_VK_ANSI_A: i64 = 0;
const K_VK_ANSI_S: i64 = 1;
const K_VK_ANSI_D: i64 = 2;
const K_VK_ANSI_H: i64 = 4;
const K_VK_ANSI_G: i64 = 5;
const K_VK_ANSI_Z: i64 = 6;
const K_VK_ANSI_E: i64 = 14;
const K_VK_ANSI_1: i64 = 18;
const K_VK_ANSI_2: i64 = 19;
const K_VK_ANSI_3: i64 = 20;
const K_VK_ANSI_4: i64 = 21;
const K_VK_ANSI_6: i64 = 22;
const K_VK_ANSI_5: i64 = 23;
const K_VK_ANSI_7: i64 = 26;
const K_VK_ANSI_8: i64 = 28;
const K_VK_ANSI_RIGHT_BRACKET: i64 = 30;
const K_VK_ANSI_LEFT_BRACKET: i64 = 33;
const K_VK_ANSI_P: i64 = 35;
const K_VK_RETURN: i64 = 36;
const K_VK_ANSI_L: i64 = 37;
const K_VK_ANSI_K: i64 = 40;
const K_VK_TAB: i64 = 48;
const K_VK_DELETE: i64 = 51;
const K_VK_ESCAPE: i64 = 53;
const K_VK_KP_ENTER: i64 = 76;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> CGDirectDisplayID;
    fn CGDisplayHideCursor(display: CGDirectDisplayID) -> i32;
    fn CGDisplayShowCursor(display: CGDirectDisplayID) -> i32;
    fn CGEventCreate(source: *mut c_void) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventGetFlags(event: CGEventRef) -> CGEventFlags;
    fn CGEventSetFlags(event: CGEventRef, flags: CGEventFlags);
    fn CGEventSetType(event: CGEventRef, event_type: CGEventType);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventKeyboardGetUnicodeString(
        event: CGEventRef,
        max_len: usize,
        actual_len: *mut usize,
        unicode_string: *mut u16,
    );
    fn CGEventSourceFlagsState(state_id: i32) -> CGEventFlags;
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: CGEventMask,
        callback: extern "C" fn(CGEventTapProxy, CGEventType, CGEventRef, *mut c_void) -> CGEventRef,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGDisplayRegisterReconfigurationCallback(
        callback: extern "C" fn(CGDirectDisplayID, u32, *mut c_void),
        user_info: *mut c_void,
    ) -> i32;
    fn CGSMainConnectionID() -> u32;
    fn CGSSetConnectionProperty(cid: u32, target_cid: u32, key: CFTypeRef, value: CFTypeRef) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: CFTypeRef;
    static kCFRunLoopDefaultMode: CFTypeRef;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFTypeRef);
    fn CFRunLoopRemoveSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFTypeRef);
    fn CFRunLoopRunInMode(mode: CFTypeRef, seconds: f64, return_after_source_handled: u8) -> i32;
    fn CFRunLoopStop(rl: CFRunLoopRef);
}

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static CURSOR_PANIC_GUARD: Once = Once::new();
static DISPLAY_RECONFIG_GUARD: Once = Once::new();
static MENU_BAR_RECTS: OnceLock<Mutex<Vec<Rect>>> = OnceLock::new();
static VISIBLE_MENU_BAR_RECTS: OnceLock<Mutex<Vec<Rect>>> = OnceLock::new();
static SCREEN_WORK_AREAS: OnceLock<Mutex<Vec<(Rect, Rect)>>> = OnceLock::new();

fn lock_unpoison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn menu_bar_rects() -> &'static Mutex<Vec<Rect>> {
    MENU_BAR_RECTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn visible_menu_bar_rects() -> &'static Mutex<Vec<Rect>> {
    VISIBLE_MENU_BAR_RECTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn screen_work_areas() -> &'static Mutex<Vec<(Rect, Rect)>> {
    SCREEN_WORK_AREAS.get_or_init(|| Mutex::new(Vec::new()))
}

extern "C" fn display_reconfig_callback(
    _display: CGDirectDisplayID,
    _flags: u32,
    _user_info: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // Clear cached display geometry immediately so disconnected/rearranged displays
        // never leave stale hit rects until the next `active_screen_for_cursor` refresh.
        lock_unpoison(menu_bar_rects()).clear();
        lock_unpoison(visible_menu_bar_rects()).clear();
        lock_unpoison(screen_work_areas()).clear();
    }));
}

fn install_display_reconfig_guard() {
    DISPLAY_RECONFIG_GUARD.call_once(|| {
        let err = unsafe {
            CGDisplayRegisterReconfigurationCallback(display_reconfig_callback, std::ptr::null_mut())
        };
        if err != 0 {
            log::warn!("CGDisplayRegisterReconfigurationCallback failed with error code {err}");
        }
    });
}

fn is_in_menu_bar(x: f64, y: f64) -> bool {
    let rects = lock_unpoison(menu_bar_rects());
    if rects.is_empty() {
        // Fallback before first screen query: primary display menu bar only (never negative Y).
        (0.0..=26.0).contains(&y)
    } else {
        rects.iter().any(|r| r.contains(x, y))
    }
}

/// Ensures the system cursor is restored if any thread panics while hidden.
fn install_cursor_panic_guard() {
    CURSOR_PANIC_GUARD.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            show_cursor();
            prev(info);
        }));
    });
}

pub fn has_input_permission() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn request_input_permission() {
    let key = CFString::new("AXTrustedCheckOptionPrompt");
    let val = CFBoolean::true_value();
    let dict = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), val.as_CFType())]);
    unsafe {
        let _ = AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef() as CFTypeRef);
    }
}

fn enable_background_cursor_hiding() {
    unsafe {
        let cid = CGSMainConnectionID();
        let key = CFString::new("SetsCursorInBackground");
        let val = CFBoolean::true_value();
        let _ = CGSSetConnectionProperty(
            cid,
            cid,
            key.as_concrete_TypeRef() as CFTypeRef,
            val.as_concrete_TypeRef() as CFTypeRef,
        );
    }
}

pub fn hide_cursor() {
    install_cursor_panic_guard();
    enable_background_cursor_hiding();
    if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
        let err = unsafe { CGDisplayHideCursor(CGMainDisplayID()) };
        if err != 0 {
            CURSOR_HIDDEN.store(false, Ordering::SeqCst);
            log::warn!("CGDisplayHideCursor failed with error code {err}");
        }
    }
}

pub fn show_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        let err = unsafe { CGDisplayShowCursor(CGMainDisplayID()) };
        if err != 0 {
            log::warn!("CGDisplayShowCursor failed with error code {err}");
        }
    }
}

pub fn reassert_cursor_hidden() {
    if CURSOR_HIDDEN.load(Ordering::SeqCst) {
        enable_background_cursor_hiding();
    }
}

/// Returns cursor position in top-left global screen coordinates (matching CGEvent coordinates).
pub fn cursor_position() -> (f64, f64) {
    unsafe {
        let ev = CGEventCreate(std::ptr::null_mut());
        if ev.is_null() {
            return (0.0, 0.0);
        }
        let pt = CGEventGetLocation(ev);
        CFRelease(ev as CFTypeRef);
        (pt.x, pt.y)
    }
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> ScreenInfo {
    install_display_reconfig_guard();
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return ScreenInfo::default();
    };
    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        lock_unpoison(menu_bar_rects()).clear();
        lock_unpoison(visible_menu_bar_rects()).clear();
        lock_unpoison(screen_work_areas()).clear();
        return ScreenInfo::default();
    }
    let primary_h = screens.objectAtIndex(0).frame().size.height;
    let count = screens.count();
    let mut infos = Vec::with_capacity(count);
    let mut bar_rects = Vec::with_capacity(count);
    let mut visible_bars = Vec::with_capacity(count);
    let mut work_areas = Vec::with_capacity(count);
    for i in 0..count {
        let screen = screens.objectAtIndex(i);
        let f = screen.frame();
        let vf = screen.visibleFrame();
        let frame = cocoa_frame_to_top_left(
            primary_h,
            f.origin.x,
            f.origin.y,
            f.size.width,
            f.size.height,
        );
        let bar_rect = cocoa_menu_bar_rect(
            primary_h,
            f.origin.x,
            f.origin.y,
            f.size.width,
            f.size.height,
            vf.origin.y,
            vf.size.height,
        );
        bar_rects.push(bar_rect);
        let top_inset = ((f.origin.y + f.size.height) - (vf.origin.y + vf.size.height)).max(0.0);
        if top_inset >= 1.0 {
            visible_bars.push(bar_rect);
        }
        let visible_top_left = cocoa_frame_to_top_left(
            primary_h,
            vf.origin.x,
            vf.origin.y,
            vf.size.width,
            vf.size.height,
        );
        if !visible_top_left.is_empty() {
            work_areas.push((frame, visible_top_left));
        }
        infos.push(ScreenInfo {
            frame,
            scale_factor: screen.backingScaleFactor(),
        });
    }
    *lock_unpoison(menu_bar_rects()) = bar_rects;
    *lock_unpoison(visible_menu_bar_rects()) = visible_bars;
    *lock_unpoison(screen_work_areas()) = work_areas;
    select_screen_for_cursor(&infos, cx, cy)
}

pub fn active_work_area(screen: ScreenInfo) -> Rect {
    let areas = lock_unpoison(screen_work_areas());
    for &(frame, work) in areas.iter() {
        if (frame.x - screen.frame.x).abs() < 1.0
            && (frame.y - screen.frame.y).abs() < 1.0
            && (frame.width - screen.frame.width).abs() < 1.0
            && (frame.height - screen.frame.height).abs() < 1.0
            && !work.is_empty()
        {
            return work;
        }
    }
    screen.frame
}

/// Returns `true` when `(x, y)` lies inside a visible (non-auto-hidden) macOS menu bar so
/// the normal system arrow cursor appears over menu bar items while fullscreen presentations
/// with an auto-hidden menu bar keep the hand pointer all the way to the top edge.
pub fn is_in_system_bar(x: f64, y: f64) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    lock_unpoison(visible_menu_bar_rects())
        .iter()
        .any(|r| r.contains(x, y))
}

fn ns_window_from_winit(window: &winit::window::Window) -> Option<Retained<NSWindow>> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    unsafe {
        let view: &NSView = appkit.ns_view.cast::<NSView>().as_ref();
        view.window()
    }
}

pub fn prepare_for_windows() {}

fn apply_dock_icon_image(app: &NSApplication) {
    let data = NSData::with_bytes(crate::platform::APP_ICON_PNG);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe {
            app.setApplicationIconImage(Some(&image));
        }
    }
}

pub fn set_dock_icon_visible(visible: bool) {
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if visible {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    let _ = app.setActivationPolicy(policy);
    if visible {
        apply_dock_icon_image(&app);
    }
}

pub fn focus_intro_window(window: &winit::window::Window) {
    if let Some(mtm) = objc2::MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
    if let Some(ns_win) = ns_window_from_winit(window) {
        ns_win.makeKeyAndOrderFront(None);
    } else {
        window.focus_window();
    }
}

pub fn configure_overlay_window(window: &winit::window::Window) {
    let _ = window.set_cursor_hittest(false);
    if let Some(ns_win) = ns_window_from_winit(window) {
        ns_win.setOpaque(false);
        ns_win.setBackgroundColor(Some(&NSColor::clearColor()));
        ns_win.setHasShadow(false);
        ns_win.setIgnoresMouseEvents(true);
        // Above screenSaver level so it floats over fullscreen apps and spaces.
        ns_win.setLevel(1002);
        ns_win.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
    }
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    if let Some(ns_win) = ns_window_from_winit(window) {
        ns_win.setOpaque(false);
        ns_win.setBackgroundColor(Some(&NSColor::clearColor()));
        ns_win.setHasShadow(true);
        // Just below overlay (1002) so the hand pointer renders over the toolbar.
        ns_win.setLevel(1001);
        ns_win.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
    }
}

pub fn position_overlay_window(_window: &winit::window::Window, _frame: Rect) {}

pub fn position_toolbar_window(_window: &winit::window::Window, _rect: Rect) {}

pub fn set_overlay_click_through(_window: &winit::window::Window, _click_through: bool) {
    // Overlay window always ignores mouse events on macOS; CGEventTap handles click interception.
}

pub fn set_window_capture_excluded(window: &winit::window::Window, excluded: bool) {
    if let Some(ns_win) = ns_window_from_winit(window) {
        let sharing = if excluded {
            NSWindowSharingType::None
        } else {
            NSWindowSharingType::ReadOnly
        };
        ns_win.setSharingType(sharing);
    }
}

pub fn set_toolbar_focusable(_window: &winit::window::Window, _focusable: bool) {}

pub fn set_toolbar_click_through(_window: &winit::window::Window, _click_through: bool) {}

pub fn set_high_res_timer(_on: bool) {}

pub fn is_wayland() -> bool {
    false
}

pub fn update_wayland_cursor(_x: f64, _y: f64) {}

pub fn update_wayland_modifiers(_ctrl: bool, _alt: bool, _meta: bool, _shift: bool) {}

fn interact_key_mask(key: InteractKey) -> CGEventFlags {
    match key {
        InteractKey::Alt => K_CG_EVENT_FLAG_MASK_ALTERNATE,
        InteractKey::Meta => K_CG_EVENT_FLAG_MASK_COMMAND,
        InteractKey::Ctrl => K_CG_EVENT_FLAG_MASK_CONTROL,
        InteractKey::Off => 0,
    }
}

pub fn arrow_modifier_held() -> bool {
    unsafe {
        (CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE)
            & K_CG_EVENT_FLAG_MASK_COMMAND)
            != 0
    }
}

pub fn shift_modifier_held() -> bool {
    unsafe {
        (CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE)
            & K_CG_EVENT_FLAG_MASK_SHIFT)
            != 0
    }
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    let mask = interact_key_mask(key);
    if mask == 0 {
        return false;
    }
    unsafe { (CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE) & mask) != 0 }
}

#[derive(Debug, Default)]
struct DoubleShiftDetector {
    shift_down_at: Option<Instant>,
    last_shift_tap: Option<Instant>,
    interrupted: bool,
}

impl DoubleShiftDetector {
    const MAX_HOLD: Duration = Duration::from_millis(300);
    const MAX_GAP: Duration = Duration::from_millis(350);

    fn new() -> Self {
        Self::default()
    }

    fn reset(&mut self) {
        self.shift_down_at = None;
        self.last_shift_tap = None;
        self.interrupted = false;
    }

    /// Called on any non-Shift key press or mouse button press so a Shift+click or
    /// Shift+key chord cannot register as a clean double-Shift tap.
    fn interrupt(&mut self) {
        self.interrupted = true;
        self.last_shift_tap = None;
    }

    /// Processes a modifier-flags transition at `now`.
    /// Returns `true` when two quick, uninterrupted Shift taps occur within `MAX_GAP`.
    fn on_flags_changed(
        &mut self,
        now: Instant,
        shift_only: bool,
        all_mods_clear: bool,
    ) -> bool {
        if shift_only {
            if self.shift_down_at.is_none() {
                self.shift_down_at = Some(now);
                self.interrupted = false;
            }
            return false;
        }
        if all_mods_clear {
            if let Some(down) = self.shift_down_at.take() {
                let held_briefly = now
                    .checked_duration_since(down)
                    .is_some_and(|d| d < Self::MAX_HOLD);
                if !self.interrupted && held_briefly {
                    if let Some(prev) = self.last_shift_tap {
                        if down
                            .checked_duration_since(prev)
                            .is_some_and(|gap| gap < Self::MAX_GAP)
                        {
                            self.last_shift_tap = None;
                            return true;
                        }
                    }
                    self.last_shift_tap = Some(now);
                } else {
                    self.last_shift_tap = None;
                }
            }
            return false;
        }
        // Any other modifier combination cancels an in-progress Shift tap sequence.
        self.shift_down_at = None;
        self.last_shift_tap = None;
        false
    }
}

struct TapShared {
    active: AtomicBool,
    intro_escape_only: AtomicBool,
    shutdown: AtomicBool,
    click_through: AtomicBool,
    typing_mode: AtomicBool,
    keys_pass_through: AtomicBool,
    scroll_capture: AtomicBool,
    tab_capture: AtomicBool,
    double_shift_enabled: AtomicBool,
    state: Mutex<TapMutable>,
    tx: Sender<InputEvent>,
    tap_port: Mutex<usize>,
    run_loop: Mutex<usize>,
}

#[derive(Debug, Default)]
struct MouseButtonTracker {
    interact_buttons: u8,
    passthrough_buttons: u8,
    swallowed_buttons: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ButtonRoute {
    Interact,
    PassThrough,
    Swallow,
}

impl MouseButtonTracker {
    fn reset(&mut self) {
        self.interact_buttons = 0;
        self.passthrough_buttons = 0;
        self.swallowed_buttons = 0;
    }

    /// Clears all tracked buttons (e.g. when a `CGEventTap` times out and may have missed
    /// button-up events) and reports `(had_swallowed_press, had_interact_press)` so synthetic
    /// release events can unwind any in-progress draw or press animation cleanly.
    fn clear_and_report_releases(&mut self) -> (bool, bool) {
        let had_swallowed = (self.swallowed_buttons & (BTN_LEFT | BTN_MIDDLE)) != 0;
        let had_interact = self.interact_buttons != 0;
        self.reset();
        (had_swallowed, had_interact)
    }

    fn on_down(&mut self, btn: u8, interact: bool, pass_through: bool) -> ButtonRoute {
        self.interact_buttons &= !btn;
        self.passthrough_buttons &= !btn;
        self.swallowed_buttons &= !btn;
        if interact {
            self.interact_buttons |= btn;
            ButtonRoute::Interact
        } else if pass_through {
            self.passthrough_buttons |= btn;
            ButtonRoute::PassThrough
        } else {
            self.swallowed_buttons |= btn;
            ButtonRoute::Swallow
        }
    }

    fn route_drag(&self, btn: u8) -> ButtonRoute {
        if (self.interact_buttons & btn) != 0 {
            ButtonRoute::Interact
        } else if (self.passthrough_buttons & btn) != 0 {
            ButtonRoute::PassThrough
        } else if (self.swallowed_buttons & btn) != 0 {
            ButtonRoute::Swallow
        } else {
            ButtonRoute::PassThrough
        }
    }

    fn on_up(&mut self, btn: u8) -> ButtonRoute {
        if (self.interact_buttons & btn) != 0 {
            self.interact_buttons &= !btn;
            ButtonRoute::Interact
        } else if (self.passthrough_buttons & btn) != 0 {
            self.passthrough_buttons &= !btn;
            ButtonRoute::PassThrough
        } else if (self.swallowed_buttons & btn) != 0 {
            self.swallowed_buttons &= !btn;
            ButtonRoute::Swallow
        } else {
            ButtonRoute::PassThrough
        }
    }
}

struct TapMutable {
    interact_key: InteractKey,
    pass_through_rects: Vec<Rect>,
    buttons: MouseButtonTracker,
    last_arrow_mod: Option<bool>,
    last_interact_mod: Option<bool>,
    double_shift: DoubleShiftDetector,
}

pub struct InputHook {
    shared: Arc<TapShared>,
    rx: Receiver<InputEvent>,
    thread: Option<JoinHandle<()>>,
    installed: bool,
}

impl Default for InputHook {
    fn default() -> Self {
        Self::new()
    }
}

impl InputHook {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(TapShared {
            active: AtomicBool::new(false),
            intro_escape_only: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
            typing_mode: AtomicBool::new(false),
            keys_pass_through: AtomicBool::new(false),
            scroll_capture: AtomicBool::new(false),
            tab_capture: AtomicBool::new(false),
            double_shift_enabled: AtomicBool::new(true),
            state: Mutex::new(TapMutable {
                interact_key: InteractKey::Alt,
                pass_through_rects: Vec::new(),
                buttons: MouseButtonTracker::default(),
                last_arrow_mod: None,
                last_interact_mod: None,
                double_shift: DoubleShiftDetector::new(),
            }),
            tx,
            tap_port: Mutex::new(0),
            run_loop: Mutex::new(0),
        });
        Self {
            shared,
            rx,
            thread: None,
            installed: false,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn install(&mut self) -> bool {
        if self.installed {
            return true;
        }
        if !has_input_permission() {
            return false;
        }

        let mask: CGEventMask = (1 << K_CG_EVENT_LEFT_MOUSE_DOWN)
            | (1 << K_CG_EVENT_LEFT_MOUSE_UP)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_DOWN)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_UP)
            | (1 << K_CG_EVENT_OTHER_MOUSE_DOWN)
            | (1 << K_CG_EVENT_OTHER_MOUSE_UP)
            | (1 << K_CG_EVENT_LEFT_MOUSE_DRAGGED)
            | (1 << K_CG_EVENT_RIGHT_MOUSE_DRAGGED)
            | (1 << K_CG_EVENT_OTHER_MOUSE_DRAGGED)
            | (1 << K_CG_EVENT_SCROLL_WHEEL)
            | (1 << K_CG_EVENT_FLAGS_CHANGED)
            | (1 << K_CG_EVENT_KEY_DOWN);

        self.shared.shutdown.store(false, Ordering::SeqCst);
        let user_info = Arc::into_raw(self.shared.clone()) as *mut c_void;
        let port = unsafe {
            CGEventTapCreate(
                K_CG_SESSION_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_DEFAULT,
                mask,
                tap_callback,
                user_info,
            )
        };
        if port.is_null() {
            unsafe {
                let _ = Arc::from_raw(user_info as *const TapShared);
            }
            log::warn!("CGEventTapCreate returned null (missing Accessibility permission?)");
            return false;
        }

        let src = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0) };
        if src.is_null() {
            unsafe {
                CFMachPortInvalidate(port);
                CFRelease(port as CFTypeRef);
                let _ = Arc::from_raw(user_info as *const TapShared);
            }
            log::error!("CFMachPortCreateRunLoopSource returned null");
            return false;
        }

        unsafe {
            CGEventTapEnable(port, false);
        }
        *lock_unpoison(&self.shared.tap_port) = port as usize;

        let port_addr = port as usize;
        let src_addr = src as usize;
        let user_info_addr = user_info as usize;
        let shared_thread = self.shared.clone();
        match thread::Builder::new()
            .name("tappy-event-tap".into())
            .spawn(move || unsafe {
                let port = port_addr as CFMachPortRef;
                let src = src_addr as CFRunLoopSourceRef;
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
                *lock_unpoison(&shared_thread.run_loop) = rl as usize;

                while !shared_thread.shutdown.load(Ordering::SeqCst) {
                    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0);
                }

                *lock_unpoison(&shared_thread.run_loop) = 0;
                *lock_unpoison(&shared_thread.tap_port) = 0;
                CGEventTapEnable(port, false);
                CFRunLoopRemoveSource(rl, src, kCFRunLoopCommonModes);
                CFRelease(src as CFTypeRef);
                CFMachPortInvalidate(port);
                CFRelease(port as CFTypeRef);
                // Safe: port is invalidated and run loop exited, so tap_callback cannot run again.
                let _ = Arc::from_raw(user_info_addr as *const TapShared);
            }) {
            Ok(handle) => {
                self.thread = Some(handle);
                self.installed = true;
                true
            }
            Err(e) => {
                log::error!("Failed to spawn macOS event tap thread: {e}");
                *lock_unpoison(&self.shared.tap_port) = 0;
                unsafe {
                    CFRelease(src as CFTypeRef);
                    CFMachPortInvalidate(port);
                    CFRelease(port as CFTypeRef);
                    let _ = Arc::from_raw(user_info as *const TapShared);
                }
                false
            }
        }
    }

    pub fn set_active(&self, active: bool) {
        self.shared.active.store(active, Ordering::SeqCst);
        if !active {
            self.shared.keys_pass_through.store(false, Ordering::SeqCst);
        }
        {
            let mut st = lock_unpoison(&self.shared.state);
            st.buttons.reset();
            st.last_arrow_mod = None;
            st.last_interact_mod = None;
            st.double_shift.reset();
        }
        let port = *lock_unpoison(&self.shared.tap_port);
        if port != 0 {
            let want_enabled = active || self.shared.intro_escape_only.load(Ordering::SeqCst);
            unsafe {
                CGEventTapEnable(port as CFMachPortRef, want_enabled);
            }
        }
    }

    pub fn set_intro_escape_only(&self, on: bool) {
        self.shared.intro_escape_only.store(on, Ordering::SeqCst);
        let port = *lock_unpoison(&self.shared.tap_port);
        if port != 0 {
            let want_enabled = on || self.shared.active.load(Ordering::SeqCst);
            unsafe {
                CGEventTapEnable(port as CFMachPortRef, want_enabled);
            }
        }
    }

    pub fn set_click_through(&self, on: bool) {
        self.shared.click_through.store(on, Ordering::SeqCst);
    }

    pub fn set_typing_mode(&self, on: bool) {
        self.shared.typing_mode.store(on, Ordering::SeqCst);
    }

    pub fn set_keys_pass_through(&self, on: bool) {
        self.shared.keys_pass_through.store(on, Ordering::SeqCst);
    }

    pub fn set_scroll_capture(&self, on: bool) {
        self.shared.scroll_capture.store(on, Ordering::SeqCst);
    }

    pub fn set_tab_capture(&self, on: bool) {
        self.shared.tab_capture.store(on, Ordering::SeqCst);
    }

    pub fn set_interact_key(&self, key: InteractKey) {
        lock_unpoison(&self.shared.state).interact_key = key;
    }

    pub fn set_double_shift_enabled(&self, enabled: bool) {
        self.shared
            .double_shift_enabled
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        lock_unpoison(&self.shared.state).pass_through_rects = rects;
    }

    pub fn set_global_hotkeys(&self, _shortcuts: &[crate::preferences::Shortcut]) {}

    pub fn push_event(&self, ev: InputEvent) {
        let _ = self.shared.tx.send(ev);
    }

    pub fn try_recv(&self) -> Option<InputEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for InputHook {
    fn drop(&mut self) {
        show_cursor();
        self.shared.active.store(false, Ordering::SeqCst);
        self.shared.shutdown.store(true, Ordering::SeqCst);
        let port = *lock_unpoison(&self.shared.tap_port);
        if port != 0 {
            unsafe {
                CGEventTapEnable(port as CFMachPortRef, false);
            }
        }
        let rl = *lock_unpoison(&self.shared.run_loop);
        if rl != 0 {
            unsafe {
                CFRunLoopStop(rl as CFRunLoopRef);
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

extern "C" fn tap_callback(
    proxy: CGEventTapProxy,
    ev_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    match catch_unwind(AssertUnwindSafe(|| {
        tap_callback_inner(proxy, ev_type, event, user_info)
    })) {
        Ok(res) => res,
        Err(_) => {
            log::error!("Panic caught inside macOS CGEventTap callback");
            event
        }
    }
}

fn tap_callback_inner(
    _proxy: CGEventTapProxy,
    ev_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    let shared = unsafe { &*(user_info as *const TapShared) };

    if ev_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || ev_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        if let Ok(mut st) = shared.state.lock() {
            let (had_swallowed, had_interact) = st.buttons.clear_and_report_releases();
            st.double_shift.reset();
            st.last_arrow_mod = None;
            st.last_interact_mod = None;
            if had_swallowed {
                let _ = shared.tx.send(InputEvent::MouseUp);
            }
            if had_interact {
                let _ = shared.tx.send(InputEvent::InteractUp);
            }
        }
        if (shared.active.load(Ordering::SeqCst)
            || shared.intro_escape_only.load(Ordering::SeqCst))
            && !shared.shutdown.load(Ordering::SeqCst)
        {
            let port = *lock_unpoison(&shared.tap_port);
            if port != 0 {
                if ev_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT {
                    log::warn!("macOS CGEventTap disabled by timeout; re-enabling");
                }
                unsafe {
                    CGEventTapEnable(port as CFMachPortRef, true);
                }
            }
        }
        return event;
    }

    if event.is_null() {
        return event;
    }
    if !shared.active.load(Ordering::SeqCst) {
        if shared.intro_escape_only.load(Ordering::SeqCst) && ev_type == K_CG_EVENT_KEY_DOWN {
            let keycode =
                unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
            if keycode == K_VK_ESCAPE {
                let _ = shared.tx.send(InputEvent::EscapePressed);
                return std::ptr::null_mut();
            }
        }
        return event;
    }

    if ev_type == K_CG_EVENT_KEY_DOWN {
        let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
        let flags = unsafe { CGEventGetFlags(event) };
        let ik_mask = if let Ok(mut st) = shared.state.lock() {
            st.double_shift.interrupt();
            interact_key_mask(st.interact_key)
        } else {
            0
        };
        if shared.click_through.load(Ordering::SeqCst)
            || (ik_mask != 0 && (flags & ik_mask) != 0)
        {
            return event;
        }
        if keycode == K_VK_ESCAPE {
            let _ = shared.tx.send(InputEvent::EscapePressed);
            return std::ptr::null_mut();
        }
        if shared.keys_pass_through.load(Ordering::SeqCst) {
            return event;
        }
        let cmd_only = (flags & K_CG_EVENT_FLAG_MASK_COMMAND) != 0
            && (flags & (K_CG_EVENT_FLAG_MASK_CONTROL | K_CG_EVENT_FLAG_MASK_ALTERNATE)) == 0;
        let shift_held = (flags & K_CG_EVENT_FLAG_MASK_SHIFT) != 0;
        if cmd_only {
            if keycode == K_VK_ANSI_Z {
                let ev = if shift_held {
                    InputEvent::Redo
                } else {
                    InputEvent::Undo
                };
                let _ = shared.tx.send(ev);
                return std::ptr::null_mut();
            }
            if keycode == K_VK_ANSI_S && !shift_held {
                let _ = shared.tx.send(InputEvent::SaveBoard);
                return std::ptr::null_mut();
            }
            if keycode == K_VK_DELETE && !shift_held {
                let _ = shared.tx.send(InputEvent::ClearAll);
                return std::ptr::null_mut();
            }
            if !shift_held {
                let cmd_ev = match keycode {
                    K_VK_ANSI_L => Some(InputEvent::ToggleSpotlight),
                    K_VK_ANSI_H => Some(InputEvent::ToggleHighlighter),
                    K_VK_ANSI_P => Some(InputEvent::ToggleHold),
                    K_VK_ANSI_E => Some(InputEvent::ToggleEraser),
                    K_VK_ANSI_K => Some(InputEvent::PinSpotlight),
                    K_VK_ANSI_G => Some(InputEvent::CycleSpotlightShape),
                    K_VK_ANSI_D => Some(InputEvent::AddFocusStop),
                    K_VK_ANSI_1 => Some(InputEvent::PickPinnedStyle(0)),
                    K_VK_ANSI_2 => Some(InputEvent::PickPinnedStyle(1)),
                    K_VK_ANSI_3 => Some(InputEvent::PickPinnedStyle(2)),
                    K_VK_ANSI_4 => Some(InputEvent::PickPinnedStyle(3)),
                    K_VK_ANSI_5 => Some(InputEvent::PickPinnedStyle(4)),
                    K_VK_ANSI_6 => Some(InputEvent::PickPinnedStyle(5)),
                    K_VK_ANSI_7 => Some(InputEvent::PickPinnedStyle(6)),
                    K_VK_ANSI_8 => Some(InputEvent::PickPinnedStyle(7)),
                    K_VK_ANSI_LEFT_BRACKET => Some(InputEvent::PenWidthStep(-1)),
                    K_VK_ANSI_RIGHT_BRACKET => Some(InputEvent::PenWidthStep(1)),
                    _ => None,
                };
                if let Some(ev) = cmd_ev {
                    let _ = shared.tx.send(ev);
                    return std::ptr::null_mut();
                }
            }
        }
        let non_shift_mods = flags
            & (K_CG_EVENT_FLAG_MASK_COMMAND
                | K_CG_EVENT_FLAG_MASK_CONTROL
                | K_CG_EVENT_FLAG_MASK_ALTERNATE);
        if !shared.typing_mode.load(Ordering::SeqCst) {
            if keycode == K_VK_TAB
                && non_shift_mods == 0
                && shared.tab_capture.load(Ordering::SeqCst)
            {
                let ev = if shift_held {
                    InputEvent::PrevFocusStop
                } else {
                    InputEvent::NextFocusStop
                };
                let _ = shared.tx.send(ev);
                return std::ptr::null_mut();
            }
            return event;
        }
        if keycode == K_VK_RETURN || keycode == K_VK_KP_ENTER {
            let no_ctrl_alt =
                (flags & (K_CG_EVENT_FLAG_MASK_CONTROL | K_CG_EVENT_FLAG_MASK_ALTERNATE)) == 0;
            let shift_or_cmd =
                (flags & (K_CG_EVENT_FLAG_MASK_SHIFT | K_CG_EVENT_FLAG_MASK_COMMAND)) != 0;
            if no_ctrl_alt && shift_or_cmd {
                let _ = shared.tx.send(InputEvent::KeyPin);
                return std::ptr::null_mut();
            }
            if non_shift_mods == 0 {
                let _ = shared.tx.send(InputEvent::KeyEnter);
                return std::ptr::null_mut();
            }
            return event;
        }
        if keycode == K_VK_DELETE && non_shift_mods == 0 {
            let _ = shared.tx.send(InputEvent::KeyBackspace);
            return std::ptr::null_mut();
        }
        let ctrl_only = (flags & K_CG_EVENT_FLAG_MASK_CONTROL) != 0
            && (flags & (K_CG_EVENT_FLAG_MASK_COMMAND | K_CG_EVENT_FLAG_MASK_ALTERNATE)) == 0;
        if keycode == K_VK_ANSI_A && !shift_held && (cmd_only || ctrl_only) {
            let _ = shared.tx.send(InputEvent::KeySelectAll);
            return std::ptr::null_mut();
        }
        // Allow Option+key international diacritics in typing mode whenever Option is not
        // reserved as the Interact key (already checked via `ik_mask` above).
        let cmd_or_ctrl = flags & (K_CG_EVENT_FLAG_MASK_COMMAND | K_CG_EVENT_FLAG_MASK_CONTROL);
        if cmd_or_ctrl == 0 {
            let mut buf = [0u16; 8];
            let mut actual_len: usize = 0;
            unsafe {
                CGEventKeyboardGetUnicodeString(
                    event,
                    buf.len(),
                    &mut actual_len,
                    buf.as_mut_ptr(),
                );
            }
            let len = actual_len.min(buf.len());
            let mut sent_any = false;
            for ch in char::decode_utf16(buf[..len].iter().copied()).flatten() {
                if !ch.is_control() {
                    let _ = shared.tx.send(InputEvent::KeyChar(ch));
                    sent_any = true;
                }
            }
            if sent_any {
                return std::ptr::null_mut();
            }
        }
        return event;
    }

    if ev_type == K_CG_EVENT_FLAGS_CHANGED {
        let flags = unsafe { CGEventGetFlags(event) };
        let cur_arrow = (flags & K_CG_EVENT_FLAG_MASK_COMMAND) != 0;

        if let Ok(mut st) = shared.state.lock() {
            if st.last_arrow_mod != Some(cur_arrow) {
                st.last_arrow_mod = Some(cur_arrow);
                let _ = shared.tx.send(InputEvent::ArrowModifier(cur_arrow));
            }
            let ik_mask = interact_key_mask(st.interact_key);
            let cur_interact = ik_mask != 0 && (flags & ik_mask) != 0;
            if st.last_interact_mod != Some(cur_interact) {
                st.last_interact_mod = Some(cur_interact);
                let _ = shared.tx.send(InputEvent::InteractModifier(cur_interact));
            }

            if shared.double_shift_enabled.load(Ordering::SeqCst)
                && !shared.typing_mode.load(Ordering::SeqCst)
            {
                let mod_bits = flags
                    & (K_CG_EVENT_FLAG_MASK_SHIFT
                        | K_CG_EVENT_FLAG_MASK_CONTROL
                        | K_CG_EVENT_FLAG_MASK_ALTERNATE
                        | K_CG_EVENT_FLAG_MASK_COMMAND);
                if st.double_shift.on_flags_changed(
                    Instant::now(),
                    mod_bits == K_CG_EVENT_FLAG_MASK_SHIFT,
                    mod_bits == 0,
                ) {
                    let _ = shared.tx.send(InputEvent::ToggleClickThrough);
                }
            }
        }
        return event;
    }

    if ev_type == K_CG_EVENT_SCROLL_WHEEL {
        if !shared.scroll_capture.load(Ordering::SeqCst)
            || shared.click_through.load(Ordering::SeqCst)
        {
            return event;
        }
        let loc = unsafe { CGEventGetLocation(event) };
        let flags = unsafe { CGEventGetFlags(event) };
        let Ok(st) = shared.state.lock() else {
            return event;
        };
        let ik_mask = interact_key_mask(st.interact_key);
        if (ik_mask != 0 && (flags & ik_mask) != 0)
            || is_in_menu_bar(loc.x, loc.y)
            || st.pass_through_rects.iter().any(|r| r.contains(loc.x, loc.y))
        {
            return event;
        }
        let pt_delta = unsafe {
            CGEventGetIntegerValueField(event, K_CG_SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1)
        };
        let line_delta = unsafe {
            CGEventGetIntegerValueField(event, K_CG_SCROLL_WHEEL_EVENT_DELTA_AXIS_1)
        };
        let delta_y = if pt_delta != 0 {
            (pt_delta as f32).clamp(-60.0, 60.0)
        } else {
            (line_delta as f32 * 8.0).clamp(-60.0, 60.0)
        };
        if delta_y.abs() > 0.01 {
            let shift = (flags & K_CG_EVENT_FLAG_MASK_SHIFT) != 0;
            let _ = shared.tx.send(InputEvent::Scroll { delta_y, shift });
            return std::ptr::null_mut();
        }
        return event;
    }

    let is_down = matches!(
        ev_type,
        K_CG_EVENT_LEFT_MOUSE_DOWN | K_CG_EVENT_RIGHT_MOUSE_DOWN | K_CG_EVENT_OTHER_MOUSE_DOWN
    );
    let is_up = matches!(
        ev_type,
        K_CG_EVENT_LEFT_MOUSE_UP | K_CG_EVENT_RIGHT_MOUSE_UP | K_CG_EVENT_OTHER_MOUSE_UP
    );
    let is_drag = matches!(
        ev_type,
        K_CG_EVENT_LEFT_MOUSE_DRAGGED
            | K_CG_EVENT_RIGHT_MOUSE_DRAGGED
            | K_CG_EVENT_OTHER_MOUSE_DRAGGED
    );

    let btn = match ev_type {
        K_CG_EVENT_LEFT_MOUSE_DOWN | K_CG_EVENT_LEFT_MOUSE_UP | K_CG_EVENT_LEFT_MOUSE_DRAGGED => {
            BTN_LEFT
        }
        K_CG_EVENT_RIGHT_MOUSE_DOWN
        | K_CG_EVENT_RIGHT_MOUSE_UP
        | K_CG_EVENT_RIGHT_MOUSE_DRAGGED => BTN_RIGHT,
        K_CG_EVENT_OTHER_MOUSE_DOWN
        | K_CG_EVENT_OTHER_MOUSE_UP
        | K_CG_EVENT_OTHER_MOUSE_DRAGGED => {
            let button_num =
                unsafe { CGEventGetIntegerValueField(event, K_CG_MOUSE_EVENT_BUTTON_NUMBER) };
            if button_num == 2 {
                BTN_MIDDLE
            } else {
                BTN_OTHER
            }
        }
        _ => return event,
    };

    let loc = unsafe { CGEventGetLocation(event) };
    let flags = unsafe { CGEventGetFlags(event) };

    let Ok(mut st) = shared.state.lock() else {
        return event;
    };

    if is_down {
        st.double_shift.interrupt();
    }

    let ik_mask = interact_key_mask(st.interact_key);
    let click_through = shared.click_through.load(Ordering::SeqCst);

    if is_down {
        let via_key = ik_mask != 0 && (flags & ik_mask) != 0;
        let pass_through = is_in_menu_bar(loc.x, loc.y)
            || st.pass_through_rects.iter().any(|r| r.contains(loc.x, loc.y));
        match st.buttons.on_down(btn, via_key || click_through, pass_through) {
            ButtonRoute::Interact => {
                if ik_mask != 0 {
                    unsafe {
                        CGEventSetFlags(event, flags & !ik_mask);
                    }
                }
                let _ = shared.tx.send(InputEvent::InteractDown);
                return event;
            }
            ButtonRoute::PassThrough => return event,
            ButtonRoute::Swallow => {
                match btn {
                    BTN_RIGHT => {
                        let _ = shared
                            .tx
                            .send(InputEvent::RightClick { x: loc.x, y: loc.y });
                    }
                    BTN_LEFT | BTN_MIDDLE => {
                        let _ = shared.tx.send(InputEvent::MouseDown { x: loc.x, y: loc.y });
                    }
                    _ => {
                        // Swallow side/extra mouse buttons without interrupting drawing.
                    }
                }
                return std::ptr::null_mut();
            }
        }
    }

    if is_up {
        match st.buttons.on_up(btn) {
            ButtonRoute::Interact => {
                if ik_mask != 0 {
                    unsafe {
                        CGEventSetFlags(event, flags & !ik_mask);
                    }
                }
                let _ = shared.tx.send(InputEvent::InteractUp);
                return event;
            }
            ButtonRoute::PassThrough => return event,
            ButtonRoute::Swallow => {
                if matches!(btn, BTN_LEFT | BTN_MIDDLE) {
                    let _ = shared.tx.send(InputEvent::MouseUp);
                }
                return std::ptr::null_mut();
            }
        }
    }

    if is_drag {
        match st.buttons.route_drag(btn) {
            ButtonRoute::Interact => {
                if ik_mask != 0 {
                    unsafe {
                        CGEventSetFlags(event, flags & !ik_mask);
                    }
                }
                return event;
            }
            ButtonRoute::PassThrough => return event,
            ButtonRoute::Swallow => {
                if btn == BTN_LEFT {
                    let _ = shared
                        .tx
                        .send(InputEvent::MouseDragged { x: loc.x, y: loc.y });
                }
                unsafe {
                    CGEventSetType(event, K_CG_EVENT_MOUSE_MOVED);
                }
                return event;
            }
        }
    }

    event
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_shift_fast_tap_triggers_once_then_resets() {
        let mut d = DoubleShiftDetector::new();
        let t0 = Instant::now();
        // Tap 1: press + release in 80ms
        assert!(!d.on_flags_changed(t0, true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(80), false, true));
        // Tap 2: 120ms later, press + release in 70ms -> triggers!
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(200), true, false));
        assert!(d.on_flags_changed(t0 + Duration::from_millis(270), false, true));
        // Tap 3 immediately after does NOT double-fire (starts fresh sequence)
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(320), true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(360), false, true));
    }

    #[test]
    fn double_shift_slow_gap_starts_new_tap_sequence() {
        let mut d = DoubleShiftDetector::new();
        let t0 = Instant::now();
        assert!(!d.on_flags_changed(t0, true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(60), false, true));
        // Gap of 450ms (> 350ms) does not trigger, but records this as the new first tap
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(510), true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(560), false, true));
        // Next fast tap 100ms later triggers cleanly
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(660), true, false));
        assert!(d.on_flags_changed(t0 + Duration::from_millis(710), false, true));
    }

    #[test]
    fn double_shift_ignores_held_shift_and_duplicate_down_events() {
        let mut d = DoubleShiftDetector::new();
        let t0 = Instant::now();
        // Hold Shift for 400ms (> 300ms MAX_HOLD), with a duplicate flags-changed at 250ms
        assert!(!d.on_flags_changed(t0, true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(250), true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(400), false, true));
        // A quick tap right after should NOT trigger because the held Shift was rejected
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(480), true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(520), false, true));
    }

    #[test]
    fn double_shift_cancels_on_interrupt_and_other_modifiers() {
        let mut d = DoubleShiftDetector::new();
        let t0 = Instant::now();
        // Tap 1
        assert!(!d.on_flags_changed(t0, true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(50), false, true));
        // Intervening key/click cancels tap 1
        d.interrupt();
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(120), true, false));
        assert!(!d.on_flags_changed(t0 + Duration::from_millis(160), false, true));

        // Shift + key while Shift is down cancels that tap
        let mut d2 = DoubleShiftDetector::new();
        assert!(!d2.on_flags_changed(t0, true, false));
        d2.interrupt();
        assert!(!d2.on_flags_changed(t0 + Duration::from_millis(40), false, true));
        assert!(!d2.on_flags_changed(t0 + Duration::from_millis(100), true, false));
        assert!(!d2.on_flags_changed(t0 + Duration::from_millis(140), false, true));

        // Non-shift modifier chord (e.g. Shift+Cmd) cancels sequence
        let mut d3 = DoubleShiftDetector::new();
        assert!(!d3.on_flags_changed(t0, true, false));
        assert!(!d3.on_flags_changed(t0 + Duration::from_millis(40), false, true));
        assert!(!d3.on_flags_changed(t0 + Duration::from_millis(80), false, false));
        assert!(!d3.on_flags_changed(t0 + Duration::from_millis(120), true, false));
        assert!(!d3.on_flags_changed(t0 + Duration::from_millis(160), false, true));
    }

    #[test]
    fn double_shift_handles_backwards_timestamps_without_panicking() {
        let mut d = DoubleShiftDetector::new();
        let t_later = Instant::now() + Duration::from_millis(500);
        let t_earlier = Instant::now();
        assert!(!d.on_flags_changed(t_later, true, false));
        // Release timestamp earlier than press timestamp -> safely ignored, no panic
        assert!(!d.on_flags_changed(t_earlier, false, true));
    }

    #[test]
    fn mouse_button_tracker_routes_multi_button_chords_independently() {
        let mut t = MouseButtonTracker::default();
        // Left click swallowed on canvas, then Right click in menu bar passes through:
        // releasing Right must NOT lose Left's swallowed drag/up routing!
        assert_eq!(t.on_down(BTN_LEFT, false, false), ButtonRoute::Swallow);
        assert_eq!(t.on_down(BTN_RIGHT, false, true), ButtonRoute::PassThrough);
        assert_eq!(t.on_up(BTN_RIGHT), ButtonRoute::PassThrough);
        assert_eq!(t.route_drag(BTN_LEFT), ButtonRoute::Swallow);
        assert_eq!(t.on_up(BTN_LEFT), ButtonRoute::Swallow);

        // Interact-key Left down, then Right click swallowed -> Left up still routes Interact.
        assert_eq!(t.on_down(BTN_LEFT, true, false), ButtonRoute::Interact);
        assert_eq!(t.on_down(BTN_RIGHT, false, false), ButtonRoute::Swallow);
        assert_eq!(t.on_up(BTN_RIGHT), ButtonRoute::Swallow);
        assert_eq!(t.on_up(BTN_LEFT), ButtonRoute::Interact);

        // Unknown/orphan up safely passes through.
        assert_eq!(t.on_up(BTN_OTHER), ButtonRoute::PassThrough);
    }

    #[test]
    fn mouse_button_tracker_timeout_clear_reports_and_resets_stuck_buttons() {
        let mut t = MouseButtonTracker::default();
        assert_eq!(t.clear_and_report_releases(), (false, false));

        // Swallowed left drag + interact right click active when tap times out.
        assert_eq!(t.on_down(BTN_LEFT, false, false), ButtonRoute::Swallow);
        assert_eq!(t.on_down(BTN_RIGHT, true, false), ButtonRoute::Interact);
        assert_eq!(t.clear_and_report_releases(), (true, true));
        // Subsequent drags/ups pass through cleanly after reset.
        assert_eq!(t.route_drag(BTN_LEFT), ButtonRoute::PassThrough);
        assert_eq!(t.on_up(BTN_LEFT), ButtonRoute::PassThrough);
        assert_eq!(t.clear_and_report_releases(), (false, false));

        // Pure pass-through (toolbar/menu bar) or side-button press emits no synthetic MouseUp.
        assert_eq!(t.on_down(BTN_LEFT, false, true), ButtonRoute::PassThrough);
        assert_eq!(t.on_down(BTN_OTHER, false, false), ButtonRoute::Swallow);
        assert_eq!(t.clear_and_report_releases(), (false, false));
    }
}
