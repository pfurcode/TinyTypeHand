use crate::platform::{hyprland, InputEvent, Rect, ScreenInfo};
use crate::preferences::InteractKey;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as ShapeExt};
use x11rb::protocol::xfixes::ConnectionExt as XFixesExt;
use x11rb::protocol::xproto::ConnectionExt as XProtoExt;
use x11rb::rust_connection::RustConnection;

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static X11_CONN: OnceLock<Mutex<Option<(RustConnection, usize)>>> = OnceLock::new();
static WAYLAND_CURSOR: OnceLock<Mutex<(f64, f64)>> = OnceLock::new();
static WAYLAND_CTRL: AtomicBool = AtomicBool::new(false);
static WAYLAND_ALT: AtomicBool = AtomicBool::new(false);
static WAYLAND_META: AtomicBool = AtomicBool::new(false);
static WAYLAND_SHIFT: AtomicBool = AtomicBool::new(false);

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        && std::env::var("WINIT_UNIX_BACKEND")
            .map(|v| !v.eq_ignore_ascii_case("x11"))
            .unwrap_or(true)
}

pub fn update_wayland_cursor(x: f64, y: f64) {
    let slot = WAYLAND_CURSOR.get_or_init(|| Mutex::new((0.0, 0.0)));
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = (x, y);
}

pub fn update_wayland_modifiers(ctrl: bool, alt: bool, meta: bool, shift: bool) {
    WAYLAND_CTRL.store(ctrl, Ordering::SeqCst);
    WAYLAND_ALT.store(alt, Ordering::SeqCst);
    WAYLAND_META.store(meta, Ordering::SeqCst);
    WAYLAND_SHIFT.store(shift, Ordering::SeqCst);
}

pub fn has_input_permission() -> bool {
    true
}

pub fn request_input_permission() {}

fn x11_conn_slot() -> &'static Mutex<Option<(RustConnection, usize)>> {
    X11_CONN.get_or_init(|| Mutex::new(None))
}

fn open_x11() -> Option<(RustConnection, usize)> {
    let (conn, screen_num) = RustConnection::connect(None).ok()?;
    // Negotiate XFixes version so XFixesHideCursor / XFixesShowCursor are honored by the server.
    if let Ok(cookie) = conn.xfixes_query_version(4, 0) {
        let _ = cookie.reply();
    }
    Some((conn, screen_num))
}

/// Executes an X11 operation using a persistent cached connection so that XFixes cursor hiding
/// remains active across calls and we avoid opening a new X11 socket on every frame.
fn with_x11<T, F>(mut f: F) -> Option<T>
where
    F: FnMut(&RustConnection, usize) -> Option<T>,
{
    let mut guard = x11_conn_slot().lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = open_x11();
    }
    if let Some((conn, screen_num)) = guard.as_ref() {
        if let Some(val) = f(conn, *screen_num) {
            return Some(val);
        }
    }
    // Reconnect once in case the X server connection was dropped.
    *guard = open_x11();
    let (conn, screen_num) = guard.as_ref()?;
    f(conn, *screen_num)
}

pub fn cursor_position() -> (f64, f64) {
    if is_wayland() {
        if hyprland::is_hyprland() {
            if let Some(pos) = hyprland::cursor_position() {
                return pos;
            }
        }
        let slot = WAYLAND_CURSOR.get_or_init(|| Mutex::new((0.0, 0.0)));
        return *slot.lock().unwrap_or_else(|e| e.into_inner());
    }
    with_x11(|conn, screen_num| {
        let root = conn.setup().roots.get(screen_num)?.root;
        let reply = conn.query_pointer(root).ok()?.reply().ok()?;
        Some((reply.root_x as f64, reply.root_y as f64))
    })
    .unwrap_or((0.0, 0.0))
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> ScreenInfo {
    if is_wayland() && hyprland::is_hyprland() {
        if let Some(info) = hyprland::active_screen_for_cursor(cx, cy) {
            return info;
        }
    }
    with_x11(|conn, screen_num| {
        let screen = conn.setup().roots.get(screen_num)?;
        if screen.width_in_pixels == 0 || screen.height_in_pixels == 0 {
            return None;
        }
        Some(ScreenInfo {
            frame: Rect::new(
                0.0,
                0.0,
                screen.width_in_pixels as f64,
                screen.height_in_pixels as f64,
            ),
            scale_factor: 1.0,
        })
    })
    .unwrap_or_default()
}

pub fn active_work_area(screen: ScreenInfo) -> Rect {
    if is_wayland() && hyprland::is_hyprland() {
        if let Some(work) = hyprland::work_area_for_screen(screen) {
            return work;
        }
    }
    screen.frame
}

pub fn is_in_system_bar(x: f64, y: f64) -> bool {
    if is_wayland() && hyprland::is_hyprland() {
        return hyprland::is_in_reserved_area(x, y);
    }
    false
}

pub fn hide_cursor() {
    if is_wayland() {
        return;
    }
    if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
        let hidden = with_x11(|conn, screen_num| {
            let root = conn.setup().roots.get(screen_num)?.root;
            conn.xfixes_hide_cursor(root).ok()?;
            conn.flush().ok()?;
            Some(())
        })
        .is_some();
        if !hidden {
            CURSOR_HIDDEN.store(false, Ordering::SeqCst);
        }
    }
}

pub fn show_cursor() {
    if is_wayland() {
        return;
    }
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        let _ = with_x11(|conn, screen_num| {
            let root = conn.setup().roots.get(screen_num)?.root;
            conn.xfixes_show_cursor(root).ok()?;
            conn.flush().ok()?;
            Some(())
        });
    }
}

pub fn reassert_cursor_hidden() {}

pub fn prepare_for_windows() {
    if hyprland::is_hyprland() {
        hyprland::install_runtime_window_rules();
    }
}

pub fn configure_overlay_window(window: &winit::window::Window) {
    window.set_decorations(false);
    let _ = window.set_cursor_hittest(false);
    if let Ok(handle) = window.window_handle() {
        let x11_win = match handle.as_raw() {
            RawWindowHandle::Xlib(xlib) => Some(xlib.window as u32),
            RawWindowHandle::Xcb(xcb) => Some(xcb.window.get()),
            _ => None,
        };
        if let Some(win) = x11_win {
            let _ = with_x11(|conn, _| {
                conn.shape_rectangles(
                    shape::SO::SET,
                    shape::SK::INPUT,
                    x11rb::protocol::xproto::ClipOrdering::UNSORTED,
                    win,
                    0,
                    0,
                    &[],
                )
                .ok()?;
                conn.flush().ok()?;
                Some(())
            });
        }
    }
}

pub fn configure_toolbar_window(window: &winit::window::Window) {
    window.set_decorations(false);
    if is_wayland() {
        // Undo the empty input region set by `release_hidden_window_input`.
        let _ = window.set_cursor_hittest(true);
    }
}

/// `Window::set_visible(false)` is a no-op on Wayland, so a "hidden" overlay or
/// toolbar stays mapped (fullscreen and pinned, for the overlay) and swallows every
/// click. Give it an empty input region so clicks reach the windows underneath.
pub fn release_hidden_window_input(window: &winit::window::Window) {
    if is_wayland() {
        let _ = window.set_cursor_hittest(false);
    }
}

pub fn position_overlay_window(_window: &winit::window::Window, frame: Rect) {
    if is_wayland() && hyprland::is_hyprland() {
        hyprland::place_window(
            "tappy-overlay",
            frame.x,
            frame.y,
            Some(frame.width),
            Some(frame.height),
        );
        hyprland::raise_window("tappy-overlay");
    }
}

pub fn position_toolbar_window(_window: &winit::window::Window, rect: Rect) {
    if is_wayland() && hyprland::is_hyprland() {
        hyprland::place_window(
            "tappy-toolbar",
            rect.x,
            rect.y,
            Some(rect.width),
            Some(rect.height),
        );
        hyprland::raise_window("tappy-toolbar");
    }
}

/// On Hyprland a move sent before the compositor maps the toolbar is dropped and the
/// window lands at the default float position (screen center). Reports whether the
/// toolbar is floating and sits at `rect`; also triggers runtime rule re-injection if
/// Hyprland tiled the toolbar after a `hyprctl reload`.
pub fn toolbar_window_placed(rect: Rect) -> bool {
    if !(is_wayland() && hyprland::is_hyprland()) {
        return true;
    }
    let Some(state) = hyprland::window_state("tappy-toolbar") else {
        return false;
    };
    if state.floating == Some(false) {
        hyprland::reinstall_runtime_window_rules_after_reload();
        return false;
    }
    state.matches_rect(rect)
}

pub fn set_overlay_click_through(window: &winit::window::Window, click_through: bool) {
    if is_wayland() {
        let _ = window.set_cursor_hittest(!click_through);
    }
}

pub fn set_window_capture_excluded(_window: &winit::window::Window, _excluded: bool) {}

pub fn set_toolbar_focusable(_window: &winit::window::Window, _focusable: bool) {}

pub fn set_toolbar_click_through(window: &winit::window::Window, click_through: bool) {
    if is_wayland() {
        let _ = window.set_cursor_hittest(!click_through);
    }
}

pub fn set_high_res_timer(_on: bool) {}

fn interact_key_x11_mask(key: InteractKey) -> u16 {
    match key {
        InteractKey::Alt => 0x08,  // Mod1Mask
        InteractKey::Meta => 0x40, // Mod4Mask
        InteractKey::Ctrl => 0x04, // ControlMask
        InteractKey::Off => 0,
    }
}

pub fn arrow_modifier_held() -> bool {
    if is_wayland() {
        return WAYLAND_CTRL.load(Ordering::SeqCst);
    }
    query_x11_mask(0x04) // ControlMask
}

pub fn shift_modifier_held() -> bool {
    if is_wayland() {
        return WAYLAND_SHIFT.load(Ordering::SeqCst);
    }
    query_x11_mask(0x01) // ShiftMask
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    if is_wayland() {
        return match key {
            InteractKey::Alt => WAYLAND_ALT.load(Ordering::SeqCst),
            InteractKey::Meta => WAYLAND_META.load(Ordering::SeqCst),
            InteractKey::Ctrl => WAYLAND_CTRL.load(Ordering::SeqCst),
            InteractKey::Off => false,
        };
    }
    let bit = interact_key_x11_mask(key);
    bit != 0 && query_x11_mask(bit)
}

fn query_x11_mask(bit: u16) -> bool {
    with_x11(|conn, screen_num| {
        let root = conn.setup().roots.get(screen_num)?.root;
        let reply = conn.query_pointer(root).ok()?.reply().ok()?;
        Some((u16::from(reply.mask) & bit) != 0)
    })
    .unwrap_or(false)
}

pub struct InputHook {
    active: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    click_through: Arc<AtomicBool>,
    interact_key: Arc<Mutex<InteractKey>>,
    pass_through_rects: Arc<Mutex<Vec<Rect>>>,
    rx: Receiver<InputEvent>,
    _tx: Sender<InputEvent>,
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
        Self {
            active: Arc::new(AtomicBool::new(false)),
            shutdown: Arc::new(AtomicBool::new(false)),
            click_through: Arc::new(AtomicBool::new(false)),
            interact_key: Arc::new(Mutex::new(InteractKey::Alt)),
            pass_through_rects: Arc::new(Mutex::new(Vec::new())),
            rx,
            _tx: tx,
            thread: None,
            installed: false,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn install(&mut self) -> bool {
        // Best-effort X11 pointer state polling thread for tap/draw when X11 is available.
        if self.installed {
            return true;
        }
        // On Wayland, overlay input arrives directly via winit window events (`push_event`).
        // Never spawn an XWayland X11 polling thread alongside Wayland events, or clicks/drags
        // will be delivered twice!
        if is_wayland() {
            self.installed = true;
            return true;
        }
        let Ok((conn, screen_num)) = RustConnection::connect(None) else {
            log::warn!("X11 display unavailable; running in Wayland best-effort fallback mode");
            return false;
        };
        let Some(root) = conn.setup().roots.get(screen_num).map(|s| s.root) else {
            return false;
        };

        self.shutdown.store(false, Ordering::SeqCst);
        let active = self.active.clone();
        let shutdown = self.shutdown.clone();
        let click_through = self.click_through.clone();
        let interact_key = self.interact_key.clone();
        let rects = self.pass_through_rects.clone();
        let tx = self._tx.clone();
        match thread::Builder::new()
            .name("tappy-x11-poll".into())
            .spawn(move || {
                let mut was_down = false;
                let mut was_right_down = false;
                let mut passing = false;
                while !shutdown.load(Ordering::SeqCst) {
                    if !active.load(Ordering::SeqCst) {
                        was_down = false;
                        was_right_down = false;
                        passing = false;
                        thread::sleep(std::time::Duration::from_millis(80));
                        continue;
                    }
                    thread::sleep(std::time::Duration::from_millis(8));
                    let Ok(cookie) = conn.query_pointer(root) else {
                        continue;
                    };
                    let Ok(reply) = cookie.reply() else {
                        continue;
                    };
                    let x = reply.root_x as f64;
                    let y = reply.root_y as f64;
                    let mask = u16::from(reply.mask);
                    let down = (mask & 0x0100) != 0; // Button1Mask
                    let right_down = (mask & 0x0400) != 0; // Button3Mask
                    let ik = *interact_key.lock().unwrap_or_else(|e| e.into_inner());
                    let ik_mask = interact_key_x11_mask(ik);
                    let via_key = ik_mask != 0 && (mask & ik_mask) != 0;
                    if right_down && !was_right_down {
                        was_right_down = true;
                        let over_rect = rects
                            .lock()
                            .map(|r| r.iter().any(|rc| rc.contains(x, y)))
                            .unwrap_or(false);
                        if !over_rect && !click_through.load(Ordering::SeqCst) && !via_key {
                            let _ = tx.send(InputEvent::RightClick { x, y });
                        }
                    } else if !right_down {
                        was_right_down = false;
                    }
                    if down && !was_down {
                        was_down = true;
                        let over_rect = rects
                            .lock()
                            .map(|r| r.iter().any(|rc| rc.contains(x, y)))
                            .unwrap_or(false);
                        passing = over_rect || click_through.load(Ordering::SeqCst) || via_key;
                        if !passing {
                            let _ = tx.send(InputEvent::MouseDown { x, y });
                        } else {
                            let _ = tx.send(InputEvent::InteractDown);
                        }
                    } else if down && was_down && !passing {
                        let _ = tx.send(InputEvent::MouseDragged { x, y });
                    } else if !down && was_down {
                        was_down = false;
                        if !passing {
                            let _ = tx.send(InputEvent::MouseUp);
                        } else {
                            let _ = tx.send(InputEvent::InteractUp);
                        }
                        passing = false;
                    }
                }
            }) {
            Ok(handle) => {
                self.thread = Some(handle);
                self.installed = true;
                true
            }
            Err(e) => {
                log::error!("Failed to spawn X11 polling thread: {e}");
                false
            }
        }
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::SeqCst);
    }

    pub fn set_intro_escape_only(&self, _on: bool) {}

    pub fn set_click_through(&self, on: bool) {
        self.click_through.store(on, Ordering::SeqCst);
    }

    pub fn set_typing_mode(&self, _on: bool) {}

    pub fn set_keys_pass_through(&self, _on: bool) {}

    pub fn set_scroll_capture(&self, _on: bool) {}

    pub fn set_tab_capture(&self, _on: bool) {}

    pub fn set_interact_key(&self, key: InteractKey) {
        *self.interact_key.lock().unwrap_or_else(|e| e.into_inner()) = key;
    }

    pub fn set_double_shift_enabled(&self, _enabled: bool) {}

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        let mut guard = self
            .pass_through_rects
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *guard = rects;
    }

    pub fn set_global_hotkeys(&self, _shortcuts: &[crate::preferences::Shortcut]) {}

    pub fn push_event(&self, ev: InputEvent) {
        let _ = self._tx.send(ev);
    }

    pub fn try_recv(&self) -> Option<InputEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for InputHook {
    fn drop(&mut self) {
        show_cursor();
        self.active.store(false, Ordering::SeqCst);
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
