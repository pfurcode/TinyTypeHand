use crate::platform::{InputEvent, Rect, ScreenInfo};
use crate::preferences::InteractKey;
use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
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
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFTypeRef);
    fn CFRunLoopRun();
}

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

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
    enable_background_cursor_hiding();
    if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
        unsafe {
            let _ = CGDisplayHideCursor(CGMainDisplayID());
        }
    }
}

pub fn show_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        unsafe {
            let _ = CGDisplayShowCursor(CGMainDisplayID());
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
    let mut fallback = ScreenInfo::default();
    for i in 0..screens.count() {
        let screen = screens.objectAtIndex(i);
        let f = screen.frame();
        let top_y = primary_h - (f.origin.y + f.size.height);
        let info = ScreenInfo {
            frame: Rect::new(f.origin.x, top_y, f.size.width, f.size.height),
            scale_factor: screen.backingScaleFactor(),
        };
        if i == 0 {
            fallback = info;
        }
        if info.frame.contains(cx, cy) {
            return info;
        }
    }
    fallback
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
    click_through: AtomicBool,
    double_shift_enabled: AtomicBool,
    state: Mutex<TapMutable>,
    tx: Sender<InputEvent>,
    tap_port: Mutex<usize>,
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
    installed: bool,
}

impl InputHook {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(TapShared {
            active: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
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
        });
        Self {
            shared,
            rx,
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
            return false;
        }

        unsafe {
            CGEventTapEnable(port, false);
        }
        *self.shared.tap_port.lock().unwrap() = port as usize;

        let port_addr = port as usize;
        let _ = thread::Builder::new()
            .name("tinytypehand-event-tap".into())
            .spawn(move || unsafe {
                let src = CFMachPortCreateRunLoopSource(
                    std::ptr::null(),
                    port_addr as CFMachPortRef,
                    0,
                );
                let rl = CFRunLoopGetCurrent();
                CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
                CFRunLoopRun();
            });

        self.installed = true;
        true
    }

    pub fn set_active(&self, active: bool) {
        self.shared.active.store(active, Ordering::SeqCst);
        if let Ok(mut st) = self.shared.state.lock() {
            st.interact_pressing = false;
            st.passing_through = false;
            st.shift_down_at = None;
            st.last_shift_tap = None;
        }
        let port = *self.shared.tap_port.lock().unwrap();
        if port != 0 {
            unsafe {
                CGEventTapEnable(port as CFMachPortRef, active);
            }
        }
    }

    pub fn set_click_through(&self, on: bool) {
        self.shared.click_through.store(on, Ordering::SeqCst);
    }

    pub fn set_interact_key(&self, key: InteractKey) {
        if let Ok(mut st) = self.shared.state.lock() {
            st.interact_key = key;
        }
    }

    pub fn set_double_shift_enabled(&self, enabled: bool) {
        self.shared
            .double_shift_enabled
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        if let Ok(mut st) = self.shared.state.lock() {
            st.pass_through_rects = rects;
        }
    }

    pub fn try_recv(&self) -> Option<InputEvent> {
        self.rx.try_recv().ok()
    }
}

extern "C" fn tap_callback(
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
        if shared.active.load(Ordering::SeqCst) {
            let port = *shared.tap_port.lock().unwrap();
            if port != 0 {
                unsafe {
                    CGEventTapEnable(port as CFMachPortRef, true);
                }
            }
        }
        return event;
    }

    if !shared.active.load(Ordering::SeqCst) {
        return event;
    }

    if ev_type == K_CG_EVENT_KEY_DOWN {
        let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
        let flags = unsafe { CGEventGetFlags(event) };
        let ik_mask = if let Ok(mut st) = shared.state.lock() {
            st.input_interrupted_shift = true;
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
        let non_shift_mods = flags
            & (K_CG_EVENT_FLAG_MASK_COMMAND
                | K_CG_EVENT_FLAG_MASK_CONTROL
                | K_CG_EVENT_FLAG_MASK_ALTERNATE);
        if keycode == K_VK_RETURN || keycode == K_VK_KP_ENTER {
            if (flags & K_CG_EVENT_FLAG_MASK_COMMAND) != 0
                && (flags & (K_CG_EVENT_FLAG_MASK_CONTROL | K_CG_EVENT_FLAG_MASK_ALTERNATE)) == 0
            {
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

            if shared.double_shift_enabled.load(Ordering::SeqCst) {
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
        // Also let clicks in top menu bar (y <= 26) or pass-through rects (toolbar) go through.
        st.passing_through =
            loc.y <= 26.0 || st.pass_through_rects.iter().any(|r| r.contains(loc.x, loc.y));
    }
    if st.passing_through {
        if is_up {
            st.passing_through = false;
        }
        return event;
    }

    if is_down {
        let _ = shared.tx.send(InputEvent::MouseDown { x: loc.x, y: loc.y });
        return std::ptr::null_mut();
    }
    if is_up {
        let _ = shared.tx.send(InputEvent::MouseUp);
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
