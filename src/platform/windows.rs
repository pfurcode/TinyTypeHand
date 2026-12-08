use crate::platform::{InputEvent, Rect, ScreenInfo};
use crate::preferences::InteractKey;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW, KillTimer,
    SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowCursor, TranslateMessage,
    UnhookWindowsHookEx, GWL_EXSTYLE, HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static GLOBAL_HOOK_STATE: OnceLock<RwLock<Option<Arc<HookShared>>>> = OnceLock::new();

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

pub fn cursor_position() -> (f64, f64) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt) != 0 {
            return (pt.x as f64, pt.y as f64);
        }
    }
    (0.0, 0.0)
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> ScreenInfo {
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
                let r = info.rcMonitor;
                return ScreenInfo {
                    frame: Rect::new(
                        r.left as f64,
                        r.top as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                    ),
                    scale_factor: 1.0,
                };
            }
        }
    }
    ScreenInfo::default()
}

pub fn hide_cursor() {
    if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
        unsafe {
            // Bound iterations so headless/RDP sessions without a pointing device cannot hang.
            for _ in 0..32 {
                if ShowCursor(0) < 0 {
                    break;
                }
            }
        }
    }
}

pub fn show_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        unsafe {
            for _ in 0..32 {
                if ShowCursor(1) >= 0 {
                    break;
                }
            }
        }
    }
}

pub fn reassert_cursor_hidden() {}

fn hwnd_from_winit(window: &winit::window::Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return None;
    };
    Some(win32.hwnd.get() as HWND)
}

pub fn configure_overlay_window(window: &winit::window::Window) {
    let _ = window.set_cursor_hittest(false);
    if let Some(hwnd) = hwnd_from_winit(window) {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE) as isize,
            );
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    if let Some(hwnd) = hwnd_from_winit(window) {
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize,
            );
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

pub fn arrow_modifier_held() -> bool {
    key_down(VK_CONTROL)
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    match key {
        InteractKey::Alt => key_down(VK_MENU),
        InteractKey::Meta => key_down(VK_LWIN) || key_down(VK_RWIN),
        InteractKey::Ctrl => key_down(VK_CONTROL),
        InteractKey::Off => false,
    }
}

fn is_interact_vk(key: InteractKey, vk: u16) -> bool {
    match key {
        InteractKey::Alt => matches!(vk, VK_MENU | VK_LMENU | VK_RMENU),
        InteractKey::Meta => matches!(vk, VK_LWIN | VK_RWIN),
        InteractKey::Ctrl => matches!(vk, VK_CONTROL | VK_LCONTROL | VK_RCONTROL),
        InteractKey::Off => false,
    }
}

struct HookShared {
    active: AtomicBool,
    shutdown: AtomicBool,
    click_through: AtomicBool,
    keys_pass_through: AtomicBool,
    double_shift_enabled: AtomicBool,
    state: Mutex<HookMutable>,
    tx: Sender<InputEvent>,
}

struct HookMutable {
    interact_key: InteractKey,
    pass_through_rects: Vec<Rect>,
    interact_pressing: bool,
    passing_through: bool,
    left_dragging: bool,
    shift_down_at: Option<Instant>,
    last_shift_tap: Option<Instant>,
    input_interrupted_shift: bool,
}

pub struct InputHook {
    shared: Arc<HookShared>,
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
        let shared = Arc::new(HookShared {
            active: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            click_through: AtomicBool::new(false),
            keys_pass_through: AtomicBool::new(false),
            double_shift_enabled: AtomicBool::new(true),
            state: Mutex::new(HookMutable {
                interact_key: InteractKey::Alt,
                pass_through_rects: Vec::new(),
                interact_pressing: false,
                passing_through: false,
                left_dragging: false,
                shift_down_at: None,
                last_shift_tap: None,
                input_interrupted_shift: false,
            }),
            tx,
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
        self.shared.shutdown.store(false, Ordering::SeqCst);
        *hook_state_slot().write().unwrap_or_else(|e| e.into_inner()) = Some(self.shared.clone());

        let shutdown = self.shared.shutdown.clone();
        let (init_tx, init_rx) = mpsc::channel::<bool>();
        match thread::Builder::new()
            .name("tinytypehand-win-hooks".into())
            .spawn(move || unsafe {
                let hmod = GetModuleHandleW(std::ptr::null());
                let mouse: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hmod, 0);
                let kbd: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), hmod, 0);
                if mouse.is_null() {
                    log::warn!("SetWindowsHookExW(WH_MOUSE_LL) failed");
                }
                if kbd.is_null() {
                    log::warn!("SetWindowsHookExW(WH_KEYBOARD_LL) failed");
                }
                let ok = !mouse.is_null() || !kbd.is_null();
                let _ = init_tx.send(ok);
                if !ok {
                    return;
                }

                // Periodic 100ms timer wakes GetMessageW so Drop can cleanly unhook and join.
                let timer_id = SetTimer(std::ptr::null_mut(), 0, 100, None);
                let mut msg: MSG = std::mem::zeroed();
                while !shutdown.load(Ordering::SeqCst)
                    && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0
                {
                    if shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if timer_id != 0 {
                    KillTimer(std::ptr::null_mut(), timer_id);
                }
                if !mouse.is_null() {
                    UnhookWindowsHookEx(mouse);
                }
                if !kbd.is_null() {
                    UnhookWindowsHookEx(kbd);
                }
            }) {
            Ok(handle) => {
                let ok = init_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or(false);
                if ok {
                    self.thread = Some(handle);
                    self.installed = true;
                    true
                } else {
                    self.shared.shutdown.store(true, Ordering::SeqCst);
                    let _ = handle.join();
                    *hook_state_slot().write().unwrap_or_else(|e| e.into_inner()) = None;
                    false
                }
            }
            Err(e) => {
                log::error!("Failed to spawn Windows hook thread: {e}");
                *hook_state_slot().write().unwrap_or_else(|e| e.into_inner()) = None;
                false
            }
        }
    }

    pub fn set_active(&self, active: bool) {
        self.shared.active.store(active, Ordering::SeqCst);
        if !active {
            self.shared.keys_pass_through.store(false, Ordering::SeqCst);
        }
        let mut st = self
            .shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        st.interact_pressing = false;
        st.passing_through = false;
        st.left_dragging = false;
        st.shift_down_at = None;
        st.last_shift_tap = None;
    }

    pub fn set_click_through(&self, on: bool) {
        self.shared.click_through.store(on, Ordering::SeqCst);
    }

    pub fn set_typing_mode(&self, _on: bool) {}

    pub fn set_keys_pass_through(&self, on: bool) {
        self.shared.keys_pass_through.store(on, Ordering::SeqCst);
    }

    pub fn set_interact_key(&self, key: InteractKey) {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .interact_key = key;
    }

    pub fn set_double_shift_enabled(&self, enabled: bool) {
        self.shared
            .double_shift_enabled
            .store(enabled, Ordering::SeqCst);
    }

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pass_through_rects = rects;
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
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        let mut slot = hook_state_slot().write().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cur) = *slot {
            if Arc::ptr_eq(cur, &self.shared) {
                *slot = None;
            }
        }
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
    if !shared.active.load(Ordering::SeqCst) {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let info = &*(lparam as *const MSLLHOOKSTRUCT);
    let x = info.pt.x as f64;
    let y = info.pt.y as f64;
    let msg = wparam as u32;

    let is_down = matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN);
    let is_up = matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP);

    let Ok(mut st) = shared.state.lock() else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };

    if is_down {
        st.input_interrupted_shift = true;
        let via_key = interact_modifier_held(st.interact_key);
        if via_key || shared.click_through.load(Ordering::SeqCst) {
            st.interact_pressing = true;
            let _ = shared.tx.send(InputEvent::InteractDown);
        }
    }

    if st.interact_pressing {
        if is_up {
            st.interact_pressing = false;
            let _ = shared.tx.send(InputEvent::InteractUp);
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    if is_down {
        st.passing_through = st.pass_through_rects.iter().any(|r| r.contains(x, y));
    }
    if st.passing_through {
        if is_up {
            st.passing_through = false;
        }
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    if is_down {
        if msg == WM_RBUTTONDOWN {
            let _ = shared.tx.send(InputEvent::RightClick { x, y });
        } else {
            if msg == WM_LBUTTONDOWN {
                st.left_dragging = true;
            }
            let _ = shared.tx.send(InputEvent::MouseDown { x, y });
        }
        return 1; // swallow click
    }
    if is_up {
        if msg != WM_RBUTTONUP {
            st.left_dragging = false;
            let _ = shared.tx.send(InputEvent::MouseUp);
        }
        return 1; // swallow release
    }
    if msg == WM_MOUSEMOVE && st.left_dragging {
        let _ = shared.tx.send(InputEvent::MouseDragged { x, y });
    }

    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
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

unsafe fn kbd_proc_inner(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || lparam == 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }
    let Some(shared) = current_hook_state() else {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    };
    if !shared.active.load(Ordering::SeqCst) {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    let info = &*(lparam as *const KBDLLHOOKSTRUCT);
    let vk = info.vkCode as u16;
    let msg = wparam as u32;
    let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
    let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);

    let interact_key = shared
        .state
        .lock()
        .map(|st| st.interact_key)
        .unwrap_or(InteractKey::Alt);

    if down
        && !shared.click_through.load(Ordering::SeqCst)
        && !interact_modifier_held(interact_key)
    {
        if vk == VK_ESCAPE {
            let _ = shared.tx.send(InputEvent::EscapePressed);
            return 1;
        }
        if !shared.keys_pass_through.load(Ordering::SeqCst)
            && key_down(VK_CONTROL)
            && !key_down(VK_MENU)
        {
            const VK_BACK_KEY: u16 = 0x08;
            const VK_S_KEY: u16 = 0x53;
            const VK_Z_KEY: u16 = 0x5A;
            let shift = key_down(VK_SHIFT);
            if vk == VK_Z_KEY {
                let ev = if shift {
                    InputEvent::Redo
                } else {
                    InputEvent::Undo
                };
                let _ = shared.tx.send(ev);
                return 1;
            }
            if vk == VK_S_KEY && !shift {
                let _ = shared.tx.send(InputEvent::SaveBoard);
                return 1;
            }
            if vk == VK_BACK_KEY && !shift {
                let _ = shared.tx.send(InputEvent::ClearAll);
                return 1;
            }
        }
    }

    if matches!(vk, VK_CONTROL | VK_LCONTROL | VK_RCONTROL) {
        let _ = shared.tx.send(InputEvent::ArrowModifier(down));
    }
    if is_interact_vk(interact_key, vk) {
        let _ = shared.tx.send(InputEvent::InteractModifier(down));
    }

    if let Ok(mut st) = shared.state.lock() {
        let is_shift = matches!(vk, VK_SHIFT | VK_LSHIFT | VK_RSHIFT);
        if is_shift && shared.double_shift_enabled.load(Ordering::SeqCst) {
            if down {
                if st.shift_down_at.is_none() {
                    st.shift_down_at = Some(Instant::now());
                    st.input_interrupted_shift = false;
                }
            } else if up {
                if let Some(down_at) = st.shift_down_at.take() {
                    let now = Instant::now();
                    if !st.input_interrupted_shift
                        && now.duration_since(down_at) < Duration::from_millis(300)
                    {
                        if let Some(prev) = st.last_shift_tap {
                            if down_at.duration_since(prev) < Duration::from_millis(350) {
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
            }
        } else if down {
            st.input_interrupted_shift = true;
        }
    }

    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}
