use crate::platform::{
    compose_dead_key, is_altgr_synthetic_lctrl, shortcut_key_to_windows_vk, windows_dpi_to_scale,
    DoubleShiftDetector, InputEvent, Rect, ScreenInfo,
};
use crate::preferences::{InteractKey, Shortcut};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Once, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Console::{
    SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT, CTRL_LOGOFF_EVENT,
    CTRL_SHUTDOWN_EVENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VK_BACK, VK_CAPITAL,
    VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NUMLOCK,
    VK_OEM_4, VK_OEM_6, VK_PACKET, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, FindWindowExW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    PeekMessageW, PostThreadMessageW, SetLayeredWindowAttributes, SetWindowDisplayAffinity,
    SetWindowLongW, SetWindowPos, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    GWL_EXSTYLE, HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, LWA_ALPHA, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_USER, WM_XBUTTONDOWN, WM_XBUTTONUP, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

// Null-terminated UTF-16 class names for zero-allocation Win32 system bar / popup menu checks.
const CLASS_POPUP_MENU: &[u16] = &[b'#' as u16, b'3' as u16, b'2' as u16, b'7' as u16, b'6' as u16, b'8' as u16, 0];
const CLASS_WIN11_OVERFLOW: &[u16] = &[
    b'T' as u16, b'o' as u16, b'p' as u16, b'L' as u16, b'e' as u16, b'v' as u16, b'e' as u16,
    b'l' as u16, b'W' as u16, b'i' as u16, b'n' as u16, b'd' as u16, b'o' as u16, b'w' as u16,
    b'F' as u16, b'o' as u16, b'r' as u16, b'O' as u16, b'v' as u16, b'e' as u16, b'r' as u16,
    b'f' as u16, b'l' as u16, b'o' as u16, b'w' as u16, b'X' as u16, b'a' as u16, b'm' as u16,
    b'l' as u16, b'I' as u16, b's' as u16, b'l' as u16, b'a' as u16, b'n' as u16, b'd' as u16, 0,
];
const CLASS_WIN10_OVERFLOW: &[u16] = &[
    b'N' as u16, b'o' as u16, b't' as u16, b'i' as u16, b'f' as u16, b'y' as u16, b'I' as u16,
    b'c' as u16, b'o' as u16, b'n' as u16, b'O' as u16, b'v' as u16, b'e' as u16, b'r' as u16,
    b'f' as u16, b'l' as u16, b'o' as u16, b'w' as u16, b'W' as u16, b'i' as u16, b'n' as u16,
    b'd' as u16, b'o' as u16, b'w' as u16, 0,
];
const CLASS_TASKBAR: &[u16] = &[
    b'S' as u16, b'h' as u16, b'e' as u16, b'l' as u16, b'l' as u16, b'_' as u16, b'T' as u16,
    b'r' as u16, b'a' as u16, b'y' as u16, b'W' as u16, b'n' as u16, b'd' as u16, 0,
];
const CLASS_SECONDARY_TASKBAR: &[u16] = &[
    b'S' as u16, b'h' as u16, b'e' as u16, b'l' as u16, b'l' as u16, b'_' as u16, b'S' as u16,
    b'e' as u16, b'c' as u16, b'o' as u16, b'n' as u16, b'd' as u16, b'a' as u16, b'r' as u16,
    b'y' as u16, b'T' as u16, b'r' as u16, b'a' as u16, b'y' as u16, b'W' as u16, b'n' as u16,
    b'd' as u16, 0,
];

const MOD_CTRL: u8 = 1 << 0;
const MOD_ALT: u8 = 1 << 1;
const MOD_SHIFT: u8 = 1 << 2;
const MOD_WIN: u8 = 1 << 3;

const BTN_LEFT: u8 = 1 << 0;
const BTN_RIGHT: u8 = 1 << 1;
const BTN_MIDDLE: u8 = 1 << 2;
const BTN_X1: u8 = 1 << 3;
const BTN_X2: u8 = 1 << 4;

static HIGH_RES_TIMER_ACTIVE: AtomicBool = AtomicBool::new(false);
static OVERLAY_CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
static TOOLBAR_FOCUSABLE: AtomicBool = AtomicBool::new(false);
static TOOLBAR_CLICK_THROUGH: AtomicBool = AtomicBool::new(true);
static CLEANUP_GUARD_INSTALLED: Once = Once::new();
static GLOBAL_HOOK_STATE: OnceLock<RwLock<Option<Arc<HookShared>>>> = OnceLock::new();

unsafe extern "system" fn console_ctrl_handler(ctrl_type: u32) -> BOOL {
    if matches!(
        ctrl_type,
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        set_high_res_timer(false);
    }
    0 // Let default handler / process exit proceed
}

fn install_cleanup_guards() {
    CLEANUP_GUARD_INSTALLED.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            set_high_res_timer(false);
            prev(info);
        }));
        unsafe {
            let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), 1);
        }
    });
}

pub fn set_high_res_timer(on: bool) {
    if on {
        install_cleanup_guards();
        if !HIGH_RES_TIMER_ACTIVE.swap(true, Ordering::SeqCst) {
            unsafe {
                timeBeginPeriod(1);
            }
        }
    } else if HIGH_RES_TIMER_ACTIVE.swap(false, Ordering::SeqCst) {
        unsafe {
            timeEndPeriod(1);
        }
    }
}

fn any_visible_window_of_class_contains_point(class_wide: &[u16], px: i32, py: i32) -> bool {
    unsafe {
        let mut prev: HWND = std::ptr::null_mut();
        // Bound walk so hostile/deep Z-orders can never stall WH_MOUSE_LL.
        for _ in 0..32 {
            let hwnd = FindWindowExW(
                std::ptr::null_mut(),
                prev,
                class_wide.as_ptr(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                break;
            }
            prev = hwnd;
            if IsWindowVisible(hwnd) == 0 {
                continue;
            }
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut r) != 0
                && px >= r.left
                && px < r.right
                && py >= r.top
                && py < r.bottom
            {
                return true;
            }
        }
    }
    false
}

/// Returns true when `(x, y)` (physical virtual-screen pixels) lies on the Windows taskbar
/// (including auto-hidden taskbars), an open Win32 popup menu (such as the Tappy tray
/// context menu), or the Windows 10/11 system tray overflow flyout.
pub fn is_in_system_bar(x: f64, y: f64) -> bool {
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    let px = x.round() as i32;
    let py = y.round() as i32;
    unsafe {
        let pt = POINT { x: px, y: py };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut info) != 0 {
                let w = info.rcWork;
                if px < w.left || px >= w.right || py < w.top || py >= w.bottom {
                    return true;
                }
            }
        }
    }
    any_visible_window_of_class_contains_point(CLASS_POPUP_MENU, px, py)
        || any_visible_window_of_class_contains_point(CLASS_WIN11_OVERFLOW, px, py)
        || any_visible_window_of_class_contains_point(CLASS_WIN10_OVERFLOW, px, py)
        || any_visible_window_of_class_contains_point(CLASS_TASKBAR, px, py)
        || any_visible_window_of_class_contains_point(CLASS_SECONDARY_TASKBAR, px, py)
}

fn hook_state_slot() -> &'static RwLock<Option<Arc<HookShared>>> {
    GLOBAL_HOOK_STATE.get_or_init(|| RwLock::new(None))
}

fn current_hook_state() -> Option<Arc<HookShared>> {
    hook_state_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn has_input_permission() -> bool {
    true
}

pub fn request_input_permission() {}

/// Returns the live cursor position in physical virtual-screen pixels.
pub fn cursor_position() -> (f64, f64) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) != 0 {
            return (pt.x as f64, pt.y as f64);
        }
    }
    (0.0, 0.0)
}

/// Returns the monitor frame in physical virtual-screen pixels along with its effective
/// per-monitor DPI scale factor (`dpi / 96.0`).
pub fn active_screen_for_cursor(cx: f64, cy: f64) -> ScreenInfo {
    let cx = if cx.is_finite() { cx } else { 0.0 };
    let cy = if cy.is_finite() { cy } else { 0.0 };
    unsafe {
        let pt = POINT {
            x: cx.round() as i32,
            y: cy.round() as i32,
        };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut info) != 0 {
                let mut dpi_x: u32 = 96;
                let mut dpi_y: u32 = 96;
                let scale_factor = if GetDpiForMonitor(
                    mon,
                    MDT_EFFECTIVE_DPI,
                    &mut dpi_x,
                    &mut dpi_y,
                ) == 0
                {
                    windows_dpi_to_scale(dpi_x)
                } else {
                    1.0
                };
                let r = info.rcMonitor;
                return ScreenInfo {
                    frame: Rect::new(
                        r.left as f64,
                        r.top as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                    ),
                    scale_factor,
                };
            }
        }
    }
    ScreenInfo::default()
}

/// Returns the monitor work area (excluding docked taskbars) in physical virtual-screen pixels.
pub fn active_work_area(screen: ScreenInfo) -> Rect {
    if !screen.frame.x.is_finite()
        || !screen.frame.y.is_finite()
        || !screen.frame.width.is_finite()
        || !screen.frame.height.is_finite()
    {
        return screen.frame;
    }
    unsafe {
        let pt = POINT {
            x: (screen.frame.x + screen.frame.width * 0.5).round() as i32,
            y: (screen.frame.y + screen.frame.height * 0.5).round() as i32,
        };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if !mon.is_null() {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut info) != 0 {
                let w = info.rcWork;
                let width = (w.right - w.left) as f64;
                let height = (w.bottom - w.top) as f64;
                if width > 0.0 && height > 0.0 {
                    return Rect::new(w.left as f64, w.top as f64, width, height);
                }
            }
        }
    }
    screen.frame
}

// On Windows, cursor hiding over the active overlay is handled cleanly by attaching a 1x1
// transparent CustomCursor to the fullscreen overlay HWND (via `WM_SETCURSOR`). This avoids
// fighting `winit`'s internal `ShowCursor` counter AND avoids mutating global system cursors
// (`SetSystemCursor`), which could leave the user's cursor permanently invisible on hard kill.
pub fn hide_cursor() {}

pub fn show_cursor() {}

pub fn reassert_cursor_hidden() {}

fn hwnd_from_winit(window: &winit::window::Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    Some(win32.hwnd.get() as HWND)
}

fn apply_overlay_exstyle(hwnd: HWND, click_through: bool) -> bool {
    unsafe {
        let raw = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mut next = (raw & !WS_EX_APPWINDOW) | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if click_through {
            next |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        } else {
            next &= !(WS_EX_LAYERED | WS_EX_TRANSPARENT);
        }
        let changed = next != raw;
        if changed {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
        }
        if click_through {
            // Mandatory whenever `WS_EX_LAYERED` is applied to an HWND: without
            // `SetLayeredWindowAttributes`, Windows initializes layered opacity to 0
            // and renders the entire overlay invisible. `LWA_ALPHA = 255` preserves
            // DWM per-pixel alpha while enabling cross-process `WS_EX_TRANSPARENT`.
            let _ = SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        }
        changed
    }
}

fn apply_toolbar_exstyle(hwnd: HWND, focusable: bool, click_through: bool) {
    unsafe {
        let raw = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mut next = (raw & !WS_EX_APPWINDOW) | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if focusable {
            next &= !WS_EX_NOACTIVATE;
        } else {
            next |= WS_EX_NOACTIVATE;
        }
        if click_through && !focusable {
            next |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        } else {
            next &= !(WS_EX_LAYERED | WS_EX_TRANSPARENT);
        }
        if next != raw {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
        }
        if click_through && !focusable {
            let _ = SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        }
    }
}

pub fn prepare_for_windows() {}

pub fn configure_overlay_window(window: &winit::window::Window) {
    if let Some(hwnd) = hwnd_from_winit(window) {
        let click_through = OVERLAY_CLICK_THROUGH.load(Ordering::SeqCst);
        apply_overlay_exstyle(hwnd, click_through);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    if let Some(hwnd) = hwnd_from_winit(window) {
        let focusable = TOOLBAR_FOCUSABLE.load(Ordering::SeqCst);
        let click_through = TOOLBAR_CLICK_THROUGH.load(Ordering::SeqCst);
        apply_toolbar_exstyle(hwnd, focusable, click_through);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn position_overlay_window(window: &winit::window::Window, frame: Rect) {
    if let Some(hwnd) = hwnd_from_winit(window) {
        let click_through = OVERLAY_CLICK_THROUGH.load(Ordering::SeqCst);
        apply_overlay_exstyle(hwnd, click_through);
        let x = frame.x.round() as i32;
        let y = frame.y.round() as i32;
        let w = (frame.width.round() as i32).max(1);
        let h = (frame.height.round() as i32).max(1);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            // If moving across a mixed-DPI boundary triggered synchronous `WM_DPICHANGED`, winit
            // may have overwritten the position/size with a suggested rect. Re-snap once now that
            // the HWND is already on the destination monitor's DPI.
            let mut actual: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut actual) != 0
                && (actual.left != x
                    || actual.top != y
                    || (actual.right - actual.left) != w
                    || (actual.bottom - actual.top) != h)
            {
                apply_overlay_exstyle(hwnd, click_through);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

pub fn position_toolbar_window(window: &winit::window::Window, rect: Rect) {
    // Atomically place and resize the toolbar in physical virtual-screen pixels and keep it
    // strictly above the fullscreen overlay in topmost Z-order.
    if let Some(hwnd) = hwnd_from_winit(window) {
        let focusable = TOOLBAR_FOCUSABLE.load(Ordering::SeqCst);
        let click_through = TOOLBAR_CLICK_THROUGH.load(Ordering::SeqCst);
        apply_toolbar_exstyle(hwnd, focusable, click_through);
        let x = rect.x.round() as i32;
        let y = rect.y.round() as i32;
        let w = (rect.width.round() as i32).max(1);
        let h = (rect.height.round() as i32).max(1);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let mut actual: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut actual) != 0
                && (actual.left != x
                    || actual.top != y
                    || (actual.right - actual.left) != w
                    || (actual.bottom - actual.top) != h)
            {
                apply_toolbar_exstyle(hwnd, focusable, click_through);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

pub fn set_toolbar_focusable(window: &winit::window::Window, focusable: bool) {
    let prev = TOOLBAR_FOCUSABLE.swap(focusable, Ordering::SeqCst);
    let click_through = TOOLBAR_CLICK_THROUGH.load(Ordering::SeqCst);
    if let Some(hwnd) = hwnd_from_winit(window) {
        apply_toolbar_exstyle(hwnd, focusable, click_through);
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
        if focusable && !prev {
            window.focus_window();
        }
    }
}

pub fn set_toolbar_click_through(window: &winit::window::Window, click_through: bool) {
    let prev = TOOLBAR_CLICK_THROUGH.swap(click_through, Ordering::SeqCst);
    if prev == click_through {
        return;
    }
    let focusable = TOOLBAR_FOCUSABLE.load(Ordering::SeqCst);
    if let Some(hwnd) = hwnd_from_winit(window) {
        apply_toolbar_exstyle(hwnd, focusable, click_through);
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

pub fn set_overlay_click_through(window: &winit::window::Window, click_through: bool) {
    // Manage `GWL_EXSTYLE` directly instead of calling `winit::Window::set_cursor_hittest`:
    // winit's `apply_diff` rewrites the entire `GWL_EXSTYLE` bitmask (wiping `WS_EX_TOOLWINDOW`
    // and `WS_EX_NOACTIVATE`) and sets `WS_EX_LAYERED` without `SetLayeredWindowAttributes`.
    OVERLAY_CLICK_THROUGH.store(click_through, Ordering::SeqCst);
    if let Some(hwnd) = hwnd_from_winit(window) {
        if apply_overlay_exstyle(hwnd, click_through) {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }
}

pub fn set_window_capture_excluded(window: &winit::window::Window, excluded: bool) {
    if let Some(hwnd) = hwnd_from_winit(window) {
        unsafe {
            let affinity = if excluded {
                WDA_EXCLUDEFROMCAPTURE
            } else {
                WDA_NONE
            };
            if SetWindowDisplayAffinity(hwnd, affinity) == 0 {
                if excluded && SetWindowDisplayAffinity(hwnd, WDA_MONITOR) != 0 {
                    log::info!("WDA_EXCLUDEFROMCAPTURE unavailable; fell back to WDA_MONITOR");
                } else {
                    log::warn!("SetWindowDisplayAffinity({affinity}) failed");
                }
            }
        }
    }
}

pub fn is_wayland() -> bool {
    false
}

pub fn update_wayland_cursor(_x: f64, _y: f64) {}

pub fn update_wayland_modifiers(_ctrl: bool, _alt: bool, _meta: bool, _shift: bool) {}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Returns true when Ctrl is physically held (excluding synthetic AltGr Ctrl+RightAlt).
pub fn arrow_modifier_held() -> bool {
    let lctrl = key_down(VK_LCONTROL);
    let rctrl = key_down(VK_RCONTROL);
    let ralt = key_down(VK_RMENU);
    rctrl || (lctrl && !ralt)
}

pub fn shift_modifier_held() -> bool {
    key_down(VK_SHIFT)
}

/// Returns true when the configured interact key is held (excluding AltGr so European layouts
/// can type AltGr characters without accidentally triggering click-through).
pub fn interact_modifier_held(key: InteractKey) -> bool {
    match key {
        InteractKey::Alt => {
            let lalt = key_down(VK_LMENU);
            let ralt = key_down(VK_RMENU);
            let lctrl = key_down(VK_LCONTROL);
            lalt || (ralt && !lctrl)
        }
        InteractKey::Meta => key_down(VK_LWIN) || key_down(VK_RWIN),
        InteractKey::Ctrl => arrow_modifier_held(),
        InteractKey::Off => false,
    }
}

fn interact_key_to_u8(key: InteractKey) -> u8 {
    match key {
        InteractKey::Alt => 0,
        InteractKey::Meta => 1,
        InteractKey::Ctrl => 2,
        InteractKey::Off => 3,
    }
}

fn interact_key_from_u8(v: u8) -> InteractKey {
    match v {
        0 => InteractKey::Alt,
        1 => InteractKey::Meta,
        2 => InteractKey::Ctrl,
        _ => InteractKey::Off,
    }
}

struct HookShared {
    active: AtomicBool,
    intro_escape_only: AtomicBool,
    click_through: AtomicBool,
    typing_mode: AtomicBool,
    keys_pass_through: AtomicBool,
    scroll_capture: AtomicBool,
    tab_capture: AtomicBool,
    double_shift_enabled: AtomicBool,
    left_dragging: AtomicBool,
    interact_key: AtomicU8,
    pass_through_rects: RwLock<Vec<Rect>>,
    global_hotkeys: RwLock<Vec<(u8, u16)>>,
    tx: Sender<InputEvent>,
}

struct HookThreadHandle {
    thread_id: u32,
    join: JoinHandle<()>,
}

#[derive(Default)]
struct HookLocalState {
    swallowed_buttons: u8,
    passthrough_buttons: u8,
    interact_buttons: u8,
    lctrl: bool,
    rctrl: bool,
    lalt: bool,
    ralt: bool,
    lshift: bool,
    rshift: bool,
    lwin: bool,
    rwin: bool,
    altgr_lctrl_synthetic: bool,
    last_arrow_mod: bool,
    last_interact_mod: bool,
    swallowed_vks: [u64; 4],
    pending_dead_key: Option<char>,
    pending_high_surrogate: Option<u16>,
    double_shift: DoubleShiftDetector,
}

impl HookLocalState {
    fn sync_modifiers_from_os(&mut self) {
        self.lctrl = key_down(VK_LCONTROL);
        self.rctrl = key_down(VK_RCONTROL);
        self.lalt = key_down(VK_LMENU);
        self.ralt = key_down(VK_RMENU);
        self.lshift = key_down(VK_LSHIFT);
        self.rshift = key_down(VK_RSHIFT);
        self.lwin = key_down(VK_LWIN);
        self.rwin = key_down(VK_RWIN);
        self.altgr_lctrl_synthetic = self.lctrl && self.ralt;
        self.last_arrow_mod = self.real_ctrl();
        self.last_interact_mod = false;
    }

    fn altgr_active(&self) -> bool {
        self.ralt && (self.altgr_lctrl_synthetic || self.lctrl)
    }

    fn real_ctrl(&self) -> bool {
        self.rctrl || (self.lctrl && !self.altgr_lctrl_synthetic && !self.ralt)
    }

    fn real_alt(&self) -> bool {
        self.lalt || (self.ralt && !self.altgr_active())
    }

    fn shift(&self) -> bool {
        self.lshift || self.rshift
    }

    fn win(&self) -> bool {
        self.lwin || self.rwin
    }

    fn interact_held(&self, key: InteractKey) -> bool {
        match key {
            InteractKey::Alt => self.real_alt(),
            InteractKey::Meta => self.win(),
            InteractKey::Ctrl => self.real_ctrl(),
            InteractKey::Off => false,
        }
    }

    fn mark_vk_swallowed(&mut self, vk: u16) {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = vk % 64;
            self.swallowed_vks[word] |= 1u64 << bit;
        }
    }

    fn take_vk_swallowed(&mut self, vk: u16) -> bool {
        if vk < 256 {
            let word = (vk / 64) as usize;
            let bit = vk % 64;
            let mask = 1u64 << bit;
            let was = (self.swallowed_vks[word] & mask) != 0;
            self.swallowed_vks[word] &= !mask;
            was
        } else {
            false
        }
    }

    fn current_hotkey_mods(&self) -> u8 {
        let mut m = 0u8;
        if self.lctrl || self.rctrl {
            m |= MOD_CTRL;
        }
        if self.lalt || self.ralt {
            m |= MOD_ALT;
        }
        if self.shift() {
            m |= MOD_SHIFT;
        }
        if self.win() {
            m |= MOD_WIN;
        }
        m
    }
}

thread_local! {
    static HOOK_LOCAL: RefCell<HookLocalState> = RefCell::new(HookLocalState::default());
}

pub struct InputHook {
    shared: Arc<HookShared>,
    rx: Receiver<InputEvent>,
    thread: Mutex<Option<HookThreadHandle>>,
    installed: AtomicBool,
}

impl Default for InputHook {
    fn default() -> Self {
        Self::new()
    }
}

impl InputHook {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(HookShared {
            active: AtomicBool::new(false),
            intro_escape_only: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
            typing_mode: AtomicBool::new(false),
            keys_pass_through: AtomicBool::new(false),
            scroll_capture: AtomicBool::new(false),
            tab_capture: AtomicBool::new(false),
            double_shift_enabled: AtomicBool::new(true),
            left_dragging: AtomicBool::new(false),
            interact_key: AtomicU8::new(interact_key_to_u8(InteractKey::Alt)),
            pass_through_rects: RwLock::new(Vec::new()),
            global_hotkeys: RwLock::new(Vec::new()),
            tx,
        });
        Self {
            shared,
            rx,
            thread: Mutex::new(None),
            installed: AtomicBool::new(false),
        }
    }

    pub fn is_installed(&self) -> bool {
        self.installed.load(Ordering::SeqCst)
    }

    fn start_hook_thread(&self) -> bool {
        let mut guard = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_some() {
            self.installed.store(true, Ordering::SeqCst);
            return true;
        }
        *hook_state_slot().write().unwrap_or_else(|e| e.into_inner()) = Some(self.shared.clone());

        let tid_slot = Arc::new(AtomicU32::new(0));
        let tid_for_thread = tid_slot.clone();
        let (init_tx, init_rx) = mpsc::channel::<bool>();

        match thread::Builder::new()
            .name("tappy-win-hooks".into())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                tid_for_thread.store(tid, Ordering::SeqCst);

                HOOK_LOCAL.with(|cell| {
                    let mut st = cell.borrow_mut();
                    *st = HookLocalState::default();
                    st.sync_modifiers_from_os();
                });

                let hmod = GetModuleHandleW(std::ptr::null());
                let mouse: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0);
                let kbd: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), hmod, 0);
                if mouse.is_null() || kbd.is_null() {
                    if mouse.is_null() {
                        log::warn!("SetWindowsHookExW(WH_MOUSE_LL) failed");
                    } else {
                        UnhookWindowsHookEx(mouse);
                    }
                    if kbd.is_null() {
                        log::warn!("SetWindowsHookExW(WH_KEYBOARD_LL) failed");
                    } else {
                        UnhookWindowsHookEx(kbd);
                    }
                    let _ = init_tx.send(false);
                    return;
                }

                // Force Win32 message queue creation BEFORE signaling ready so
                // `PostThreadMessageW(tid, WM_QUIT, 0, 0)` can never race queue initialization.
                let mut msg: MSG = std::mem::zeroed();
                PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE);
                let _ = init_tx.send(true);

                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                UnhookWindowsHookEx(mouse);
                UnhookWindowsHookEx(kbd);
            }) {
            Ok(join) => {
                let ok = init_rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false);
                if ok {
                    let thread_id = tid_slot.load(Ordering::SeqCst);
                    *guard = Some(HookThreadHandle { thread_id, join });
                    self.installed.store(true, Ordering::SeqCst);
                    true
                } else {
                    let tid = tid_slot.load(Ordering::SeqCst);
                    if tid != 0 {
                        unsafe {
                            let _ = PostThreadMessageW(tid, WM_QUIT, 0, 0);
                        }
                    }
                    let _ = join.join();
                    self.installed.store(false, Ordering::SeqCst);
                    false
                }
            }
            Err(e) => {
                log::error!("Failed to spawn Windows hook thread: {e}");
                self.installed.store(false, Ordering::SeqCst);
                false
            }
        }
    }

    fn stop_hook_thread(&self) {
        let handle = self
            .thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.installed.store(false, Ordering::SeqCst);
        if let Some(h) = handle {
            if h.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(h.thread_id, WM_QUIT, 0, 0);
                }
            }
            let _ = h.join.join();
        }
    }

    pub fn install(&mut self) -> bool {
        self.start_hook_thread()
    }

    pub fn set_active(&self, active: bool) {
        self.shared.left_dragging.store(false, Ordering::SeqCst);
        if active {
            if self.start_hook_thread() {
                self.shared.active.store(true, Ordering::SeqCst);
            } else {
                self.shared.active.store(false, Ordering::SeqCst);
            }
        } else {
            self.shared.active.store(false, Ordering::SeqCst);
            self.shared.typing_mode.store(false, Ordering::SeqCst);
            self.shared.keys_pass_through.store(false, Ordering::SeqCst);
            set_high_res_timer(false);
            // Unhook WH_MOUSE_LL / WH_KEYBOARD_LL completely while inactive so Tappy
            // adds zero system-wide input latency and zero idle wakeups in the tray.
            if !self.shared.intro_escape_only.load(Ordering::SeqCst) {
                self.stop_hook_thread();
            }
        }
    }

    pub fn set_intro_escape_only(&self, on: bool) {
        self.shared.intro_escape_only.store(on, Ordering::SeqCst);
        if on {
            let _ = self.start_hook_thread();
        } else if !self.shared.active.load(Ordering::SeqCst) {
            self.stop_hook_thread();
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
        self.shared
            .interact_key
            .store(interact_key_to_u8(key), Ordering::SeqCst);
    }

    pub fn set_double_shift_enabled(&self, enabled: bool) {
        self.shared
            .double_shift_enabled
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        *self
            .shared
            .pass_through_rects
            .write()
            .unwrap_or_else(|e| e.into_inner()) = rects;
    }

    pub fn set_global_hotkeys(&self, shortcuts: &[Shortcut]) {
        let mut encoded = Vec::with_capacity(shortcuts.len());
        for s in shortcuts {
            if let Some(vk) = shortcut_key_to_windows_vk(&s.key) {
                let mut mods = 0u8;
                if s.ctrl {
                    mods |= MOD_CTRL;
                }
                if s.alt {
                    mods |= MOD_ALT;
                }
                if s.shift {
                    mods |= MOD_SHIFT;
                }
                if s.meta {
                    mods |= MOD_WIN;
                }
                encoded.push((mods, vk));
            }
        }
        *self
            .shared
            .global_hotkeys
            .write()
            .unwrap_or_else(|e| e.into_inner()) = encoded;
    }

    pub fn push_event(&self, ev: InputEvent) {
        let _ = self.shared.tx.send(ev);
    }

    pub fn try_recv(&self) -> Option<InputEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for InputHook {
    fn drop(&mut self) {
        set_high_res_timer(false);
        self.shared.active.store(false, Ordering::SeqCst);
        self.stop_hook_thread();
        let mut slot = hook_state_slot().write().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cur) = *slot {
            if Arc::ptr_eq(cur, &self.shared) {
                *slot = None;
            }
        }
    }
}

fn point_in_pass_through(shared: &HookShared, x: f64, y: f64) -> bool {
    shared
        .pass_through_rects
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|r| r.contains(x, y))
}

fn button_bit_for_msg(msg: u32, mouse_data: u32) -> Option<(u8, bool)> {
    match msg {
        WM_LBUTTONDOWN => Some((BTN_LEFT, true)),
        WM_LBUTTONUP => Some((BTN_LEFT, false)),
        WM_RBUTTONDOWN => Some((BTN_RIGHT, true)),
        WM_RBUTTONUP => Some((BTN_RIGHT, false)),
        WM_MBUTTONDOWN => Some((BTN_MIDDLE, true)),
        WM_MBUTTONUP => Some((BTN_MIDDLE, false)),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let xbtn = (mouse_data >> 16) as u16;
            let bit = if xbtn == 1 { BTN_X1 } else { BTN_X2 };
            Some((bit, msg == WM_XBUTTONDOWN))
        }
        _ => None,
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match catch_unwind(AssertUnwindSafe(|| mouse_proc_inner(code, wparam, lparam))) {
        Ok(res) => res,
        Err(_) => {
            log::error!("Panic caught inside Windows mouse hook");
            CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
        }
    }
}

unsafe fn mouse_proc_inner(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || lparam == 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let Some(shared) = current_hook_state() else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };
    if !shared.active.load(Ordering::Relaxed) {
        if shared.intro_escape_only.load(Ordering::Relaxed) {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            let vk = info.vkCode as u16;
            let msg = wparam as u32;
            if vk == VK_ESCAPE && matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                let _ = shared.tx.send(InputEvent::EscapePressed);
                return 1;
            }
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let info = &*(lparam as *const MSLLHOOKSTRUCT);
    let x = info.pt.x as f64;
    let y = info.pt.y as f64;
    let msg = wparam as u32;

    // Fast lock-free path for raw mouse movement so WH_MOUSE_LL never introduces cursor jitter.
    if msg == WM_MOUSEMOVE {
        if shared.left_dragging.load(Ordering::Relaxed) {
            let _ = shared.tx.send(InputEvent::MouseDragged { x, y });
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    if msg == WM_MOUSEWHEEL || msg == WM_MOUSEHWHEEL {
        if !shared.scroll_capture.load(Ordering::Relaxed)
            || shared.click_through.load(Ordering::Relaxed)
        {
            return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
        }
        let ik = interact_key_from_u8(shared.interact_key.load(Ordering::Relaxed));
        if interact_modifier_held(ik)
            || is_in_system_bar(x, y)
            || point_in_pass_through(&shared, x, y)
        {
            return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
        }
        if msg == WM_MOUSEHWHEEL {
            // Swallow horizontal tilt/touchpad scroll while scroll capture is active so apps
            // underneath don't pan sideways when adjusting Spotlight/Eraser.
            return 1;
        }
        let wheel_delta = ((info.mouseData >> 16) as i16) as f32;
        let delta_y = (wheel_delta / 120.0 * 14.0).clamp(-60.0, 60.0);
        if delta_y.abs() > 0.01 {
            let shift = key_down(VK_SHIFT);
            let _ = shared.tx.send(InputEvent::Scroll { delta_y, shift });
            return 1;
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let Some((btn, is_down)) = button_bit_for_msg(msg, info.mouseData) else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };

    let swallow = HOOK_LOCAL.with(|cell| {
        let mut st = cell.borrow_mut();

        if is_down {
            st.double_shift.interrupt();
            let ik = interact_key_from_u8(shared.interact_key.load(Ordering::Relaxed));
            if interact_modifier_held(ik) || shared.click_through.load(Ordering::Relaxed) {
                st.interact_buttons |= btn;
                let _ = shared.tx.send(InputEvent::InteractDown);
                return false;
            }
            if is_in_system_bar(x, y) || point_in_pass_through(&shared, x, y) {
                st.passthrough_buttons |= btn;
                return false;
            }

            st.swallowed_buttons |= btn;
            match btn {
                BTN_RIGHT => {
                    shared.left_dragging.store(false, Ordering::Relaxed);
                    let _ = shared.tx.send(InputEvent::RightClick { x, y });
                }
                BTN_LEFT => {
                    shared.left_dragging.store(true, Ordering::Relaxed);
                    let _ = shared.tx.send(InputEvent::MouseDown { x, y });
                }
                BTN_MIDDLE => {
                    let _ = shared.tx.send(InputEvent::MouseDown { x, y });
                }
                _ => {
                    // Swallow X1/X2 browser Back/Forward clicks on the active canvas.
                }
            }
            true
        } else {
            // Always route button-up identically to how its matching button-down was routed.
            if (st.interact_buttons & btn) != 0 {
                st.interact_buttons &= !btn;
                let _ = shared.tx.send(InputEvent::InteractUp);
                return false;
            }
            if (st.passthrough_buttons & btn) != 0 {
                st.passthrough_buttons &= !btn;
                return false;
            }
            if (st.swallowed_buttons & btn) != 0 {
                st.swallowed_buttons &= !btn;
                if btn == BTN_LEFT {
                    shared.left_dragging.store(false, Ordering::Relaxed);
                    let _ = shared.tx.send(InputEvent::MouseUp);
                } else if btn == BTN_MIDDLE {
                    let _ = shared.tx.send(InputEvent::MouseUp);
                }
                return true;
            }
            false
        }
    });

    if swallow {
        1
    } else {
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

unsafe extern "system" fn kbd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match catch_unwind(AssertUnwindSafe(|| kbd_proc_inner(code, wparam, lparam))) {
        Ok(res) => res,
        Err(_) => {
            log::error!("Panic caught inside Windows keyboard hook");
            CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
        }
    }
}

fn matches_global_hotkey(shared: &HookShared, mods: u8, vk: u16) -> bool {
    shared
        .global_hotkeys
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|&(hm, hvk)| hm == mods && hvk == vk)
}

fn emit_typed_char(shared: &HookShared, st: &mut HookLocalState, ch: char) -> bool {
    if ch.is_control() {
        return false;
    }
    if let Some(dead) = st.pending_dead_key.take() {
        if let Some(composed) = compose_dead_key(dead, ch) {
            let _ = shared.tx.send(InputEvent::KeyChar(composed));
        } else {
            let _ = shared.tx.send(InputEvent::KeyChar(dead));
            let _ = shared.tx.send(InputEvent::KeyChar(ch));
        }
        return true;
    }
    let _ = shared.tx.send(InputEvent::KeyChar(ch));
    true
}

unsafe fn kbd_proc_inner(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || lparam == 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let Some(shared) = current_hook_state() else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };
    if !shared.active.load(Ordering::Relaxed) {
        if shared.intro_escape_only.load(Ordering::Relaxed) {
            let info = &*(lparam as *const KBDLLHOOKSTRUCT);
            let vk = info.vkCode as u16;
            let msg = wparam as u32;
            if vk == VK_ESCAPE && matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
                let _ = shared.tx.send(InputEvent::EscapePressed);
                return 1;
            }
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
    let vk = info.vkCode as u16;
    let msg = wparam as u32;
    let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
    let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
    if !down && !up {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let swallow = HOOK_LOCAL.with(|cell| {
        let mut st = cell.borrow_mut();

        // Update tracked left/right modifier states (with accurate AltGr synthetic-LCtrl detection).
        let synthetic_altgr_lctrl = is_altgr_synthetic_lctrl(vk, info.scanCode);
        match vk {
            k if k == VK_LCONTROL => {
                st.lctrl = down;
                if down {
                    st.altgr_lctrl_synthetic = synthetic_altgr_lctrl;
                } else if !st.ralt {
                    // Keep `altgr_lctrl_synthetic` set while `VK_RMENU` is still releasing
                    // (Windows releases synthetic `VK_LCONTROL` before `VK_RMENU`), avoiding
                    // a spurious `InteractModifier(true)` flicker on every AltGr release.
                    st.altgr_lctrl_synthetic = false;
                }
            }
            k if k == VK_RCONTROL => st.rctrl = down,
            k if k == VK_LMENU => st.lalt = down,
            k if k == VK_RMENU => {
                st.ralt = down;
                if !down {
                    st.altgr_lctrl_synthetic = false;
                }
            }
            k if k == VK_LSHIFT => st.lshift = down,
            k if k == VK_RSHIFT => st.rshift = down,
            k if k == VK_LWIN => st.lwin = down,
            k if k == VK_RWIN => st.rwin = down,
            _ => {}
        }

        // Emit arrow/interact modifier notifications ONLY when logical combined state changes.
        let interact_key = interact_key_from_u8(shared.interact_key.load(Ordering::Relaxed));
        let cur_arrow = st.real_ctrl();
        if cur_arrow != st.last_arrow_mod {
            st.last_arrow_mod = cur_arrow;
            let _ = shared.tx.send(InputEvent::ArrowModifier(cur_arrow));
        }
        let cur_interact = st.interact_held(interact_key);
        if cur_interact != st.last_interact_mod {
            st.last_interact_mod = cur_interact;
            let _ = shared.tx.send(InputEvent::InteractModifier(cur_interact));
        }

        let is_shift = matches!(vk, VK_SHIFT | VK_LSHIFT | VK_RSHIFT);
        let keys_pass_through = shared.keys_pass_through.load(Ordering::Relaxed);
        let typing_mode = shared.typing_mode.load(Ordering::Relaxed);
        let click_through = shared.click_through.load(Ordering::Relaxed);

        // Update double-Shift detector BEFORE any early returns so chords like Shift+Tab,
        // Ctrl+Shift+Z, or Alt+Shift layout switching never falsely toggle click-through.
        if is_shift {
            if shared.double_shift_enabled.load(Ordering::Relaxed)
                && !typing_mode
                && !keys_pass_through
            {
                let shift_held = st.shift();
                let other_mods =
                    st.real_ctrl() || st.real_alt() || st.altgr_active() || st.win();
                if st
                    .double_shift
                    .on_shift_change(shift_held, other_mods, Instant::now())
                {
                    let _ = shared.tx.send(InputEvent::ToggleClickThrough);
                }
            } else {
                st.double_shift.reset();
            }
            return false;
        } else if down {
            st.double_shift.interrupt();
        }

        // Always swallow the matching KEYUP for any KEYDOWN we swallowed so background apps
        // never see orphan key-up events.
        if up {
            return st.take_vk_swallowed(vk);
        }

        // Never swallow any registered global hotkey (`toggle_shortcut` / `clear_shortcut`)
        // so `RegisterHotKey` (`WM_HOTKEY`) can always fire even when rebound.
        if matches_global_hotkey(&shared, st.current_hotkey_mods(), vk) {
            return false;
        }

        if click_through || cur_interact {
            return false;
        }

        if vk == VK_ESCAPE {
            st.pending_dead_key = None;
            st.pending_high_surrogate = None;
            st.mark_vk_swallowed(vk);
            let _ = shared.tx.send(InputEvent::EscapePressed);
            return true;
        }

        if keys_pass_through {
            return false;
        }

        let ctrl = st.real_ctrl();
        let alt = st.real_alt();
        let altgr = st.altgr_active();
        let win = st.win();
        let shift = st.shift();

        // Overlay command shortcuts (Ctrl+*, excluding AltGr / Win).
        if ctrl && !alt && !altgr && !win {
            const VK_S_KEY: u16 = 0x53;
            const VK_Y_KEY: u16 = 0x59;
            const VK_Z_KEY: u16 = 0x5A;
            if vk == VK_Z_KEY {
                let ev = if shift {
                    InputEvent::Redo
                } else {
                    InputEvent::Undo
                };
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(ev);
                return true;
            }
            if vk == VK_Y_KEY && !shift {
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(InputEvent::Redo);
                return true;
            }
            if vk == VK_S_KEY && !shift {
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(InputEvent::SaveBoard);
                return true;
            }
            if vk == VK_BACK && !shift {
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(InputEvent::ClearAll);
                return true;
            }
            if !shift {
                let cmd_ev = match vk {
                    0x4C => Some(InputEvent::ToggleSpotlight),     // L
                    0x48 => Some(InputEvent::ToggleHighlighter),   // H
                    0x50 => Some(InputEvent::ToggleHold),          // P
                    0x45 => Some(InputEvent::ToggleEraser),        // E
                    0x4B => Some(InputEvent::PinSpotlight),        // K
                    0x47 => Some(InputEvent::CycleSpotlightShape), // G
                    0x44 => Some(InputEvent::AddFocusStop),        // D
                    0x31 => Some(InputEvent::PickPinnedStyle(0)),
                    0x32 => Some(InputEvent::PickPinnedStyle(1)),
                    0x33 => Some(InputEvent::PickPinnedStyle(2)),
                    0x34 => Some(InputEvent::PickPinnedStyle(3)),
                    0x35 => Some(InputEvent::PickPinnedStyle(4)),
                    0x36 => Some(InputEvent::PickPinnedStyle(5)),
                    0x37 => Some(InputEvent::PickPinnedStyle(6)),
                    0x38 => Some(InputEvent::PickPinnedStyle(7)),
                    k if k == VK_OEM_4 => Some(InputEvent::PenWidthStep(-1)),
                    k if k == VK_OEM_6 => Some(InputEvent::PenWidthStep(1)),
                    _ => None,
                };
                if let Some(ev) = cmd_ev {
                    st.mark_vk_swallowed(vk);
                    let _ = shared.tx.send(ev);
                    return true;
                }
            }
        }

        if !typing_mode
            && vk == VK_TAB
            && !ctrl
            && !alt
            && !altgr
            && !win
            && shared.tab_capture.load(Ordering::Relaxed)
        {
            let ev = if shift {
                InputEvent::PrevFocusStop
            } else {
                InputEvent::NextFocusStop
            };
            st.mark_vk_swallowed(vk);
            let _ = shared.tx.send(ev);
            return true;
        }

        if typing_mode {
            if vk == VK_RETURN {
                st.pending_dead_key = None;
                st.pending_high_surrogate = None;
                if !alt && !altgr && !win && (shift || ctrl) {
                    st.mark_vk_swallowed(vk);
                    let _ = shared.tx.send(InputEvent::KeyPin);
                    return true;
                }
                if !ctrl && !alt && !altgr && !win {
                    st.mark_vk_swallowed(vk);
                    let _ = shared.tx.send(InputEvent::KeyEnter);
                    return true;
                }
            } else if vk == VK_BACK && !ctrl && !alt && !altgr && !win {
                if st.pending_dead_key.take().is_some() {
                    st.mark_vk_swallowed(vk);
                    return true;
                }
                st.pending_high_surrogate = None;
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(InputEvent::KeyBackspace);
                return true;
            } else if vk == 0x41 && ctrl && !shift && !alt && !altgr && !win {
                st.pending_dead_key = None;
                st.pending_high_surrogate = None;
                st.mark_vk_swallowed(vk);
                let _ = shared.tx.send(InputEvent::KeySelectAll);
                return true;
            } else if vk == VK_PACKET {
                // Windows Emoji Picker (Win+.), Voice Typing (Win+H), Touch Keyboard, and IMEs
                // inject UTF-16 code units via `VK_PACKET` (`scanCode`).
                let unit = info.scanCode as u16;
                if (0xD800..=0xDBFF).contains(&unit) {
                    st.pending_high_surrogate = Some(unit);
                    st.mark_vk_swallowed(vk);
                    return true;
                }
                if (0xDC00..=0xDFFF).contains(&unit) {
                    if let Some(hi) = st.pending_high_surrogate.take() {
                        if let Some(Ok(ch)) = char::decode_utf16([hi, unit]).next() {
                            if emit_typed_char(&shared, &mut st, ch) {
                                st.mark_vk_swallowed(vk);
                                return true;
                            }
                        }
                    }
                    return false;
                }
                st.pending_high_surrogate = None;
                if let Some(ch) = char::from_u32(unit as u32) {
                    if emit_typed_char(&shared, &mut st, ch) {
                        st.mark_vk_swallowed(vk);
                        return true;
                    }
                }
            } else if (!ctrl && !alt && !win) || (altgr && !win) {
                // Build a clean 256-byte keyboard state array (avoiding stale `GetKeyboardState`
                // on the hook thread) and translate against the foreground window's layout (`HKL`)
                // with flag `0x04` (Win10 1607+) so we NEVER corrupt Windows' kernel dead-key state.
                let mut key_state = [0u8; 256];
                if shift {
                    key_state[VK_SHIFT as usize] = 0x80;
                }
                if st.lshift {
                    key_state[VK_LSHIFT as usize] = 0x80;
                }
                if st.rshift {
                    key_state[VK_RSHIFT as usize] = 0x80;
                }
                if altgr {
                    key_state[VK_CONTROL as usize] = 0x80;
                    key_state[VK_LCONTROL as usize] = 0x80;
                    key_state[VK_MENU as usize] = 0x80;
                    key_state[VK_RMENU as usize] = 0x80;
                }
                if (GetKeyState(VK_CAPITAL as i32) & 0x0001) != 0 {
                    key_state[VK_CAPITAL as usize] = 0x01;
                }
                if (GetKeyState(VK_NUMLOCK as i32) & 0x0001) != 0 {
                    key_state[VK_NUMLOCK as usize] = 0x01;
                }

                let fg = GetForegroundWindow();
                let fg_tid = if !fg.is_null() {
                    GetWindowThreadProcessId(fg, std::ptr::null_mut())
                } else {
                    0
                };
                let hkl = GetKeyboardLayout(fg_tid);

                let mut buf = [0u16; 8];
                let count = ToUnicodeEx(
                    info.vkCode,
                    info.scanCode,
                    key_state.as_ptr(),
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                    0x04,
                    hkl,
                );
                if count < 0 {
                    // Dead key: capture spacing dead char locally and swallow so it doesn't leak
                    // to the background app. Double-pressing the same dead key emits both chars
                    // and clears pending state.
                    if let Some(Ok(dead_ch)) = char::decode_utf16([buf[0]]).next() {
                        if !dead_ch.is_control() {
                            if let Some(prev_dead) = st.pending_dead_key.take() {
                                let _ = shared.tx.send(InputEvent::KeyChar(prev_dead));
                                if prev_dead == dead_ch {
                                    let _ = shared.tx.send(InputEvent::KeyChar(dead_ch));
                                } else {
                                    st.pending_dead_key = Some(dead_ch);
                                }
                            } else {
                                st.pending_dead_key = Some(dead_ch);
                            }
                        }
                    }
                    st.mark_vk_swallowed(vk);
                    return true;
                }
                if count > 0 {
                    let len = (count as usize).min(buf.len());
                    let mut sent_any = false;
                    for ch in char::decode_utf16(buf[..len].iter().copied()).flatten() {
                        if emit_typed_char(&shared, &mut st, ch) {
                            sent_any = true;
                        }
                    }
                    if sent_any {
                        st.mark_vk_swallowed(vk);
                        return true;
                    }
                }
            }
        } else {
            st.pending_dead_key = None;
            st.pending_high_surrogate = None;
        }

        false
    });

    if swallow {
        1
    } else {
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}
