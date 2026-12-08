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
use objc2_app_kit::{NSColor, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior};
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
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
const K_VK_ANSI_S: i64 = 1;
const K_VK_ANSI_Z: i64 = 6;
const K_VK_RETURN: i64 = 36;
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
static MENU_BAR_RECTS: OnceLock<Mutex<Vec<Rect>>> = OnceLock::new();

fn lock_unpoison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn menu_bar_rects() -> &'static Mutex<Vec<Rect>> {
    MENU_BAR_RECTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn is_in_menu_bar(x: f64, y: f64) -> bool {
    let rects = lock_unpoison(menu_bar_rects());
    if rects.is_empty() {
        // Fallback before first screen query: primary display menu bar only (never negative Y).
        y >= 0.0 && y <= 26.0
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
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return ScreenInfo::default();
    };
    let screens = NSScreen::screens(mtm);
    if screens.is_empty() {
        return ScreenInfo::default();
    }
    let primary_h = screens.objectAtIndex(0).frame().size.height;
    let count = screens.count();
    let mut infos = Vec::with_capacity(count);
    let mut bar_rects = Vec::with_capacity(count);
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
        bar_rects.push(cocoa_menu_bar_rect(
            primary_h,
            f.origin.x,
            f.origin.y,
            f.size.width,
            f.size.height,
            vf.origin.y,
            vf.size.height,
        ));
        infos.push(ScreenInfo {
            frame,
            scale_factor: screen.backingScaleFactor(),
        });
    }
    *lock_unpoison(menu_bar_rects()) = bar_rects;
    select_screen_for_cursor(&infos, cx, cy)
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

pub fn interact_modifier_held(key: InteractKey) -> bool {
    let mask = interact_key_mask(key);
    if mask == 0 {
        return false;
    }
    unsafe { (CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_HID_SYSTEM_STATE) & mask) != 0 }
}

struct TapShared {
    active: AtomicBool,
    shutdown: AtomicBool,
    click_through: AtomicBool,
    typing_mode: AtomicBool,
    keys_pass_through: AtomicBool,
    double_shift_enabled: AtomicBool,
    state: Mutex<TapMutable>,
    tx: Sender<InputEvent>,
    tap_port: Mutex<usize>,
    run_loop: Mutex<usize>,
}

struct TapMutable {
    interact_key: InteractKey,
    pass_through_rects: Vec<Rect>,
    interact_pressing: bool,
    passing_through: bool,
    shift_down_at: Option<Instant>,
    last_shift_tap: Option<Instant>,
    input_interrupted_shift: bool,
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
            shutdown: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
            typing_mode: AtomicBool::new(false),
            keys_pass_through: AtomicBool::new(false),
            double_shift_enabled: AtomicBool::new(true),
            state: Mutex::new(TapMutable {
                interact_key: InteractKey::Alt,
                pass_through_rects: Vec::new(),
                interact_pressing: false,
                passing_through: false,
                shift_down_at: None,
                last_shift_tap: None,
                input_interrupted_shift: false,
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
            .name("tinytypehand-event-tap".into())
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
            st.interact_pressing = false;
            st.passing_through = false;
            st.shift_down_at = None;
            st.last_shift_tap = None;
        }
        let port = *lock_unpoison(&self.shared.tap_port);
        if port != 0 {
            unsafe {
                CGEventTapEnable(port as CFMachPortRef, active);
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
        if shared.active.load(Ordering::SeqCst) && !shared.shutdown.load(Ordering::SeqCst) {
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

    if event.is_null() || !shared.active.load(Ordering::SeqCst) {
        return event;
    }

    if ev_type == K_CG_EVENT_KEY_DOWN {
        let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
        let flags = unsafe { CGEventGetFlags(event) };
        let ik_mask = if let Ok(mut st) = shared.state.lock() {
            st.input_interrupted_shift = true;
            st.last_shift_tap = None;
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
        }
        if !shared.typing_mode.load(Ordering::SeqCst) {
            return event;
        }
        let non_shift_mods = flags
            & (K_CG_EVENT_FLAG_MASK_COMMAND
                | K_CG_EVENT_FLAG_MASK_CONTROL
                | K_CG_EVENT_FLAG_MASK_ALTERNATE);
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
        if non_shift_mods == 0 {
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
        let _ = shared
            .tx
            .send(InputEvent::ArrowModifier((flags & K_CG_EVENT_FLAG_MASK_COMMAND) != 0));

        if let Ok(mut st) = shared.state.lock() {
            let ik_mask = interact_key_mask(st.interact_key);
            let _ = shared
                .tx
                .send(InputEvent::InteractModifier(ik_mask != 0 && (flags & ik_mask) != 0));

            if shared.double_shift_enabled.load(Ordering::SeqCst)
                && !shared.typing_mode.load(Ordering::SeqCst)
            {
                let mod_bits = flags
                    & (K_CG_EVENT_FLAG_MASK_SHIFT
                        | K_CG_EVENT_FLAG_MASK_CONTROL
                        | K_CG_EVENT_FLAG_MASK_ALTERNATE
                        | K_CG_EVENT_FLAG_MASK_COMMAND);
                if mod_bits == K_CG_EVENT_FLAG_MASK_SHIFT {
                    st.shift_down_at = Some(Instant::now());
                    st.input_interrupted_shift = false;
                } else if mod_bits == 0 {
                    if let Some(down) = st.shift_down_at.take() {
                        let now = Instant::now();
                        if !st.input_interrupted_shift
                            && now.duration_since(down) < Duration::from_millis(300)
                        {
                            if let Some(prev) = st.last_shift_tap {
                                if down.duration_since(prev) < Duration::from_millis(350) {
                                    st.last_shift_tap = None;
                                    let _ = shared.tx.send(InputEvent::ToggleClickThrough);
                                } else {
                                    st.last_shift_tap = Some(now);
                                }
                            } else {
                                st.last_shift_tap = Some(now);
                            }
                        } else {
                            st.last_shift_tap = None;
                        }
                    }
                } else {
                    st.shift_down_at = None;
                    st.last_shift_tap = None;
                }
            }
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

    let loc = unsafe { CGEventGetLocation(event) };
    let flags = unsafe { CGEventGetFlags(event) };

    let Ok(mut st) = shared.state.lock() else {
        return event;
    };

    if is_down {
        st.input_interrupted_shift = true;
    }

    let ik_mask = interact_key_mask(st.interact_key);
    let click_through = shared.click_through.load(Ordering::SeqCst);

    if is_down {
        let via_key = ik_mask != 0 && (flags & ik_mask) != 0;
        if via_key || click_through {
            st.interact_pressing = true;
            let _ = shared.tx.send(InputEvent::InteractDown);
        }
    }
    if st.interact_pressing {
        if ik_mask != 0 {
            unsafe {
                CGEventSetFlags(event, flags & !ik_mask);
            }
        }
        if is_up {
            st.interact_pressing = false;
            let _ = shared.tx.send(InputEvent::InteractUp);
        }
        return event;
    }

    if is_down {
        // Also let clicks in any display's top menu bar or pass-through rects (toolbar) go through.
        st.passing_through = is_in_menu_bar(loc.x, loc.y)
            || st.pass_through_rects.iter().any(|r| r.contains(loc.x, loc.y));
    }
    if st.passing_through {
        if is_up {
            st.passing_through = false;
        }
        return event;
    }

    if is_down {
        if ev_type == K_CG_EVENT_RIGHT_MOUSE_DOWN {
            let _ = shared
                .tx
                .send(InputEvent::RightClick { x: loc.x, y: loc.y });
        } else {
            let _ = shared.tx.send(InputEvent::MouseDown { x: loc.x, y: loc.y });
        }
        return std::ptr::null_mut();
    }
    if is_up {
        if ev_type != K_CG_EVENT_RIGHT_MOUSE_UP {
            let _ = shared.tx.send(InputEvent::MouseUp);
        }
        return std::ptr::null_mut();
    }
    if is_drag {
        if ev_type == K_CG_EVENT_LEFT_MOUSE_DRAGGED {
            let _ = shared
                .tx
                .send(InputEvent::MouseDragged { x: loc.x, y: loc.y });
        }
        unsafe {
            CGEventSetType(event, K_CG_EVENT_MOUSE_MOVED);
        }
        return event;
    }

    event
}
