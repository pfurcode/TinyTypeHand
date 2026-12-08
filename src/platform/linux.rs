use crate::platform::{InputEvent, Rect, ScreenInfo};
use crate::preferences::InteractKey;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as ShapeExt};
use x11rb::protocol::xfixes::ConnectionExt as XFixesExt;
use x11rb::protocol::xproto::ConnectionExt as XProtoExt;
use x11rb::rust_connection::RustConnection;

static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn has_input_permission() -> bool {
    true
}

pub fn request_input_permission() {}

fn connect_x11() -> Option<(RustConnection, usize)> {
    RustConnection::connect(None).ok()
}

pub fn cursor_position() -> (f64, f64) {
    if let Some((conn, screen_num)) = connect_x11() {
        let root = conn.setup().roots[screen_num].root;
        if let Ok(cookie) = conn.query_pointer(root) {
            if let Ok(reply) = cookie.reply() {
                return (reply.root_x as f64, reply.root_y as f64);
            }
        }
    }
    (0.0, 0.0)
}

pub fn active_screen_for_cursor(_cx: f64, _cy: f64) -> ScreenInfo {
    if let Some((conn, screen_num)) = connect_x11() {
        let screen = &conn.setup().roots[screen_num];
        return ScreenInfo {
            frame: Rect::new(
                0.0,
                0.0,
                screen.width_in_pixels as f64,
                screen.height_in_pixels as f64,
            ),
            scale_factor: 1.0,
        };
    }
    ScreenInfo::default()
}

pub fn hide_cursor() {
    if !CURSOR_HIDDEN.swap(true, Ordering::SeqCst) {
        if let Some((conn, screen_num)) = connect_x11() {
            let root = conn.setup().roots[screen_num].root;
            let _ = conn.xfixes_hide_cursor(root);
            let _ = conn.flush();
        }
    }
}

pub fn show_cursor() {
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        if let Some((conn, screen_num)) = connect_x11() {
            let root = conn.setup().roots[screen_num].root;
            let _ = conn.xfixes_show_cursor(root);
            let _ = conn.flush();
        }
    }
}

pub fn reassert_cursor_hidden() {}

pub fn configure_overlay_window(window: &winit::window::Window) {
    let _ = window.set_cursor_hittest(false);
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Xlib(xlib) = handle.as_raw() {
            if let Some((conn, _)) = connect_x11() {
                let win = xlib.window as u32;
                let _ = conn.shape_rectangles(
                    shape::SO::SET,
                    shape::SK::INPUT,
                    x11rb::protocol::xproto::ClipOrdering::UNSORTED,
                    win,
                    0,
                    0,
                    &[],
                );
                let _ = conn.flush();
            }
        }
    }
}

pub fn configure_toolbar_window(_window: &winit::window::Window) {}

pub fn arrow_modifier_held() -> bool {
    query_x11_mask(0x04) // ControlMask
}

pub fn interact_modifier_held(key: InteractKey) -> bool {
    match key {
        InteractKey::Alt => query_x11_mask(0x08),  // Mod1Mask
        InteractKey::Meta => query_x11_mask(0x40), // Mod4Mask
        InteractKey::Ctrl => query_x11_mask(0x04), // ControlMask
        InteractKey::Off => false,
    }
}

fn query_x11_mask(bit: u16) -> bool {
    if let Some((conn, screen_num)) = connect_x11() {
        let root = conn.setup().roots[screen_num].root;
        if let Ok(cookie) = conn.query_pointer(root) {
            if let Ok(reply) = cookie.reply() {
                return (u16::from(reply.mask) & bit) != 0;
            }
        }
    }
    false
}

pub struct InputHook {
    active: Arc<AtomicBool>,
    click_through: Arc<AtomicBool>,
    pass_through_rects: Arc<Mutex<Vec<Rect>>>,
    rx: Receiver<InputEvent>,
    _tx: Sender<InputEvent>,
    installed: bool,
}

impl InputHook {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            active: Arc::new(AtomicBool::new(false)),
            click_through: Arc::new(AtomicBool::new(false)),
            pass_through_rects: Arc::new(Mutex::new(Vec::new())),
            rx,
            _tx: tx,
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
        let active = self.active.clone();
        let click_through = self.click_through.clone();
        let rects = self.pass_through_rects.clone();
        let tx = self._tx.clone();
        let _ = std::thread::Builder::new()
            .name("tinytypehand-x11-poll".into())
            .spawn(move || {
                let Ok((conn, screen_num)) = RustConnection::connect(None) else {
                    return;
                };
                let root = conn.setup().roots[screen_num].root;
                let mut was_down = false;
                let mut passing = false;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                    if !active.load(Ordering::SeqCst) {
                        was_down = false;
                        continue;
                    }
                    let Ok(cookie) = conn.query_pointer(root) else {
                        continue;
                    };
                    let Ok(reply) = cookie.reply() else {
                        continue;
                    };
                    let x = reply.root_x as f64;
                    let y = reply.root_y as f64;
                    let down = (u16::from(reply.mask) & 0x0100) != 0; // Button1Mask
                    if down && !was_down {
                        was_down = true;
                        let over_rect = rects
                            .lock()
                            .map(|r| r.iter().any(|rc| rc.contains(x, y)))
                            .unwrap_or(false);
                        passing = over_rect || click_through.load(Ordering::SeqCst);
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
            });
        self.installed = true;
        true
    }

    pub fn set_active(&self, active: bool) {
        self.active.store(active, Ordering::SeqCst);
    }

    pub fn set_click_through(&self, on: bool) {
        self.click_through.store(on, Ordering::SeqCst);
    }

    pub fn set_interact_key(&self, _key: InteractKey) {}

    pub fn set_double_shift_enabled(&self, _enabled: bool) {}

    pub fn set_pass_through_rects(&self, rects: Vec<Rect>) {
        if let Ok(mut guard) = self.pass_through_rects.lock() {
            *guard = rects;
        }
    }

    pub fn try_recv(&self) -> Option<InputEvent> {
        self.rx.try_recv().ok()
    }
}
