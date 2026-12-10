use crate::arm_physics::ArmPhysics;
use crate::audio::TapSound;
use crate::automation::{Automation, Command};
use crate::export;
use crate::hotkeys::{HotKeyAction, HotKeyController};
use crate::ink::{snap_straight_endpoint, InkCanvas, Point, TapRipple};
use crate::intro::{IntroAudioCue, IntroShowcase, INTRO_CHAPTERS, INTRO_PREWARM_STYLES};
use crate::platform::{self, InputEvent, InputHook, Rect, ScreenInfo};
use crate::pointer_style::AssetStore;
use crate::preferences::{
    Preferences, Shortcut, ERASER_RADIUS_MAX, ERASER_RADIUS_MIN, PEN_WIDTH_SCALE_MAX,
    PEN_WIDTH_SCALE_MIN, TYPEWRITER_SCALE_MAX, TYPEWRITER_SCALE_MIN,
};
use crate::renderer::{EguiWindow, GpuContext, OverlayRenderer, PresentationVisuals};
use crate::scene::{BoardSnapshot, BoardStore, HistoryAction, SavedStrip, UndoHistory};
use crate::spotlight::{SpotlightController, SpotlightShape};
use crate::tray::{TrayAction, TrayController, TrayMenuState};
use crate::typewriter::{StripPhase, TypewriterAudioEvent, TypewriterFrame, TypewriterOverlay};
use crate::ui::intro_hud::{IntroHudAction, IntroHudUi};
use crate::ui::settings::{SettingsAction, SettingsSection, SettingsUi};
use crate::ui::toolbar::{ToolbarAction, ToolbarState, ToolbarUi};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
#[cfg(not(target_os = "windows"))]
use winit::dpi::LogicalPosition;
use winit::dpi::LogicalSize;
#[cfg(target_os = "windows")]
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Icon as WindowIcon, Theme, Window, WindowAttributes, WindowId, WindowLevel};

const DRAG_START_THRESHOLD_PX: f32 = 4.0;
const SMART_SHAPE_PAUSE: Duration = Duration::from_millis(380);
const AUTOSAVE_DEBOUNCE: Duration = Duration::from_secs(2);
const SLEEP_GAP_THRESHOLD: Duration = Duration::from_secs(3);
const BUSY_MAILBOX_INTERVAL: Duration = Duration::from_micros(8000);
const ACTIVE_IDLE_INTERVAL: Duration = Duration::from_millis(20);
const INACTIVE_INTERVAL: Duration = Duration::from_millis(80);
const INACTIVE_WAYLAND_INTERVAL: Duration = Duration::from_millis(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FramePacing {
    request_overlay_redraw: bool,
    wait_interval: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EscapeAction {
    CloseTrays,
    CancelTyping,
    DismissActiveStrips,
    DeactivateOverlay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IntroOutcome {
    Dismiss,
    StartPointing,
    OpenGuide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MouseDownAction {
    Ignore,
    StartEraser,
    StartDraw,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AutomationStateKey {
    active: bool,
    style: String,
    sound_on: bool,
    hold_mode: bool,
    spotlight: bool,
    style_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrayStateKey {
    menu_state: TrayMenuState,
    sound_on: bool,
    double_shift_click_through: bool,
    toggle_shortcut: Shortcut,
    clear_shortcut: Shortcut,
}

fn resolve_escape_action(
    any_tray_open: bool,
    has_typing_strip: bool,
    has_dismissable_strips: bool,
) -> EscapeAction {
    if any_tray_open {
        EscapeAction::CloseTrays
    } else if has_typing_strip {
        EscapeAction::CancelTyping
    } else if has_dismissable_strips {
        EscapeAction::DismissActiveStrips
    } else {
        EscapeAction::DeactivateOverlay
    }
}

fn resolve_mouse_down(click_through: bool, eraser_active: bool) -> MouseDownAction {
    if click_through {
        MouseDownAction::Ignore
    } else if eraser_active {
        MouseDownAction::StartEraser
    } else {
        MouseDownAction::StartDraw
    }
}

fn should_drag_start(start: Point, current: Point, already_drawing: bool) -> bool {
    !already_drawing && current.dist(start) >= DRAG_START_THRESHOLD_PX
}

fn compute_toolbar_rect_scaled(
    screen: Rect,
    desired_logical_w: f64,
    desired_logical_h: f64,
    coord_scale: f64,
) -> Rect {
    let s = if coord_scale.is_finite() && coord_scale > 0.0 {
        coord_scale
    } else {
        1.0
    };
    let margin_x = 8.0 * s;
    let margin_top = 8.0 * s;
    let margin_bottom = 24.0 * s;
    let max_w = (screen.width - margin_x * 2.0).max(1.0);
    let max_h = (screen.height - margin_top * 2.0).max(1.0);
    let w = (desired_logical_w * s).clamp(1.0, max_w);
    let h = (desired_logical_h * s).clamp(1.0, max_h);

    let min_x = screen.x + margin_x;
    let max_x = (screen.x + screen.width - w - margin_x).max(min_x);
    let x = (screen.x + (screen.width - w) * 0.5).clamp(min_x, max_x);

    let min_y = screen.y + margin_top;
    let max_y = (screen.y + screen.height - h - margin_top).max(min_y);
    let y = (screen.y + screen.height - h - margin_bottom).clamp(min_y, max_y);

    Rect::new(x, y, w, h)
}

/// Up to ~1 s of 50 ms retries for Hyprland to accept window placement after mapping.
const TOOLBAR_PLACE_RETRIES: u8 = 20;
#[cfg(target_os = "linux")]
const OVERLAY_PLACE_RETRIES: u8 = 20;
const PLACE_RETRY_INTERVAL: Duration = Duration::from_millis(50);

#[cfg_attr(not(test), allow(dead_code))]
fn compute_toolbar_rect(screen: Rect, desired_w: f64, desired_h: f64) -> Rect {
    compute_toolbar_rect_scaled(screen, desired_w, desired_h, 1.0)
}

fn default_export_dir() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| {
        u.picture_dir()
            .or_else(|| u.desktop_dir())
            .or_else(|| u.download_dir())
            .map(Path::to_path_buf)
    })
}

fn load_app_window_icon() -> Option<WindowIcon> {
    let img = image::load_from_memory(platform::APP_ICON_PNG).ok()?.to_rgba8();
    let resized = image::imageops::resize(&img, 64, 64, image::imageops::FilterType::Lanczos3);
    let (w, h) = resized.dimensions();
    WindowIcon::from_rgba(resized.into_raw(), w, h).ok()
}

fn pen_stroke_width(screen_height: f64) -> f32 {
    let h = if screen_height.is_finite() && screen_height > 0.0 {
        screen_height as f32
    } else {
        900.0
    };
    (h * 0.0055).max(3.0)
}

fn next_board_name(requested: Option<String>, existing: &[String]) -> String {
    requested
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let mut n = existing.len() + 1;
            loop {
                let candidate = format!("Board {n}");
                if !existing.iter().any(|b| b.eq_ignore_ascii_case(&candidate)) {
                    break candidate;
                }
                n += 1;
            }
        })
}

fn should_flush_autosave(
    preserve: bool,
    dirty_since: Option<Instant>,
    is_drawing: bool,
    now: Instant,
) -> bool {
    if !preserve || is_drawing {
        return false;
    }
    dirty_since.is_some_and(|since| now.saturating_duration_since(since) >= AUTOSAVE_DEBOUNCE)
}

fn compute_frame_pacing_for_period(
    active: bool,
    busy: bool,
    is_fifo: bool,
    overlay_dirty: bool,
    is_wayland: bool,
    last_frame_elapsed: Duration,
    target_period: Duration,
) -> FramePacing {
    if !active {
        return FramePacing {
            request_overlay_redraw: false,
            wait_interval: if is_wayland {
                INACTIVE_WAYLAND_INTERVAL
            } else {
                INACTIVE_INTERVAL
            },
        };
    }

    if busy {
        // On macOS/Linux Fifo (e.g. ProMotion / Display VSync), request a redraw every cycle so
        // the swapchain paces natively; on Windows, pace redraws to `target_period` (matching the
        // monitor's refresh rate) so high-rate WM_MOUSEMOVE bursts never flood the swapchain.
        #[cfg(target_os = "windows")]
        let request = {
            let _ = is_fifo;
            last_frame_elapsed >= target_period
        };
        #[cfg(not(target_os = "windows"))]
        let request = is_fifo || last_frame_elapsed >= target_period;
        // Align wait to the remaining slice until `last_frame + target_period` so a mouse event
        // arriving just before the deadline never slips by a full frame period (halving 120Hz!).
        let wait_interval = if request {
            target_period
        } else {
            target_period
                .saturating_sub(last_frame_elapsed)
                .max(Duration::from_micros(500))
        };
        FramePacing {
            request_overlay_redraw: request,
            wait_interval,
        }
    } else {
        // When active but completely settled, only redraw when visual state actually changed.
        FramePacing {
            request_overlay_redraw: overlay_dirty,
            wait_interval: ACTIVE_IDLE_INTERVAL,
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn compute_frame_pacing(
    active: bool,
    busy: bool,
    is_fifo: bool,
    overlay_dirty: bool,
    is_wayland: bool,
    last_frame_elapsed: Duration,
) -> FramePacing {
    compute_frame_pacing_for_period(
        active,
        busy,
        is_fifo,
        overlay_dirty,
        is_wayland,
        last_frame_elapsed,
        BUSY_MAILBOX_INTERVAL,
    )
}

fn clamp_wait_for_deadline(wait: Duration, deadline: Option<Instant>, now: Instant) -> Duration {
    let Some(at) = deadline else {
        return wait;
    };
    let until = at.saturating_duration_since(now);
    if until < wait {
        until.max(Duration::from_millis(1))
    } else {
        wait
    }
}

/// Applies occlusion gating to an overlay frame pacing decision so occluded windows burn zero
/// GPU redraws and drop back to calm idle polling until un-occluded.
fn apply_occlusion_gating(pacing: FramePacing, occluded: bool) -> FramePacing {
    if occluded {
        FramePacing {
            request_overlay_redraw: false,
            wait_interval: pacing.wait_interval.max(ACTIVE_IDLE_INTERVAL),
        }
    } else {
        pacing
    }
}

/// Detects a wall-clock sleep/hibernation gap between consecutive active ticks.
fn detect_sleep_wake_gap(last_tick: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_tick) >= SLEEP_GAP_THRESHOLD
}

struct CanvasStores<'a> {
    ink: &'a mut InkCanvas,
    typewriter: &'a mut TypewriterOverlay,
    spotlight: &'a mut SpotlightController,
    undo_history: &'a mut UndoHistory,
}

/// Swaps live canvas state and undo history between monitors so each display keeps its own
/// independent coordinate space and undo/redo stack.
fn swap_monitor_state(
    prev_key: (i32, i32, i32, i32),
    next_key: (i32, i32, i32, i32),
    preserve: bool,
    screen_boards: &mut HashMap<(i32, i32, i32, i32), BoardSnapshot>,
    screen_histories: &mut HashMap<(i32, i32, i32, i32), UndoHistory>,
    canvas: &mut CanvasStores<'_>,
    now: Instant,
) {
    let outgoing = BoardSnapshot::capture_with_stops(
        "_screen",
        canvas.ink,
        canvas.typewriter,
        canvas.spotlight.stops(),
    );
    let prev_history = std::mem::take(canvas.undo_history);
    if preserve && !outgoing.is_empty() {
        screen_boards.insert(prev_key, outgoing);
        screen_histories.insert(prev_key, prev_history);
    } else {
        screen_boards.remove(&prev_key);
        screen_histories.remove(&prev_key);
    }

    if let Some(saved) = screen_boards.remove(&next_key) {
        saved.apply_to(canvas.ink, canvas.typewriter, now);
        canvas.spotlight.set_stops(saved.focus_stops);
        *canvas.undo_history = screen_histories.remove(&next_key).unwrap_or_default();
    } else {
        canvas.ink.clear();
        canvas.typewriter.clear();
        canvas.spotlight.clear_stops();
        canvas.undo_history.clear();
        screen_histories.remove(&next_key);
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Default)]
struct WaylandInputState {
    modifiers: winit::keyboard::ModifiersState,
    left_down: bool,
    double_shift: platform::DoubleShiftDetector,
}

#[cfg(any(target_os = "linux", test))]
impl WaylandInputState {
    fn reset_on_focus_loss(&mut self) {
        self.left_down = false;
        self.modifiers = winit::keyboard::ModifiersState::empty();
        self.double_shift.reset();
    }
}

/// Resolves whether the overlay window should pass pointer input through to apps underneath.
/// Evaluated independently of cursor visibility so `interact_keeps_hand` still toggles and
/// restores Wayland pass-through cleanly.
fn resolve_overlay_click_through(
    click_through: bool,
    normal_cursor: bool,
    interacting: bool,
) -> bool {
    click_through || normal_cursor || interacting
}

/// Maps a pressed Wayland logical key + modifier state into an `InputEvent` (if it is a command
/// or navigation key rather than plain printable text). Kept pure for unit testing and cross-OS
/// shortcut parity with Windows and macOS.
#[cfg(any(target_os = "linux", test))]
fn wayland_key_to_input_event(
    logical_key: &winit::keyboard::Key,
    ctrl: bool,
    alt: bool,
    meta: bool,
    shift: bool,
    has_typing_strip: bool,
    has_focus_stops: bool,
) -> Option<InputEvent> {
    use winit::keyboard::{Key, NamedKey};

    match logical_key {
        Key::Named(NamedKey::Escape) => Some(InputEvent::EscapePressed),
        Key::Named(NamedKey::Backspace) => {
            if ctrl && !alt && !meta {
                Some(InputEvent::ClearAll)
            } else if !ctrl && !alt && !meta {
                Some(InputEvent::KeyBackspace)
            } else {
                None
            }
        }
        Key::Named(NamedKey::Enter) => {
            if !alt && !meta && (shift || ctrl) {
                Some(InputEvent::KeyPin)
            } else if !ctrl && !alt && !meta {
                Some(InputEvent::KeyEnter)
            } else {
                None
            }
        }
        Key::Named(NamedKey::Tab) if !ctrl && !alt && !meta => {
            if !has_typing_strip && has_focus_stops {
                Some(if shift {
                    InputEvent::PrevFocusStop
                } else {
                    InputEvent::NextFocusStop
                })
            } else {
                None
            }
        }
        Key::Character(s) if ctrl && !alt && !meta => {
            if s.eq_ignore_ascii_case("a") && !shift && has_typing_strip {
                Some(InputEvent::KeySelectAll)
            } else if s.eq_ignore_ascii_case("z") {
                Some(if shift {
                    InputEvent::Redo
                } else {
                    InputEvent::Undo
                })
            } else if s.eq_ignore_ascii_case("y") {
                Some(InputEvent::Redo)
            } else if s.eq_ignore_ascii_case("s") && !shift {
                Some(InputEvent::SaveBoard)
            } else if !shift {
                match s.to_ascii_lowercase().as_str() {
                    "l" => Some(InputEvent::ToggleSpotlight),
                    "h" => Some(InputEvent::ToggleHighlighter),
                    "p" => Some(InputEvent::ToggleHold),
                    "e" => Some(InputEvent::ToggleEraser),
                    "k" => Some(InputEvent::PinSpotlight),
                    "g" => Some(InputEvent::CycleSpotlightShape),
                    "d" => Some(InputEvent::AddFocusStop),
                    "1" => Some(InputEvent::PickPinnedStyle(0)),
                    "2" => Some(InputEvent::PickPinnedStyle(1)),
                    "3" => Some(InputEvent::PickPinnedStyle(2)),
                    "4" => Some(InputEvent::PickPinnedStyle(3)),
                    "5" => Some(InputEvent::PickPinnedStyle(4)),
                    "6" => Some(InputEvent::PickPinnedStyle(5)),
                    "7" => Some(InputEvent::PickPinnedStyle(6)),
                    "8" => Some(InputEvent::PickPinnedStyle(7)),
                    "[" => Some(InputEvent::PenWidthStep(-1)),
                    "]" => Some(InputEvent::PenWidthStep(1)),
                    _ => None,
                }
            } else {
                None
            }
        }
        Key::Character(s) if meta && !ctrl && !alt && !shift && s.eq_ignore_ascii_case("a") => {
            has_typing_strip.then_some(InputEvent::KeySelectAll)
        }
        _ => None,
    }
}

fn screen_key(frame: Rect) -> (i32, i32, i32, i32) {
    (
        frame.x.round() as i32,
        frame.y.round() as i32,
        frame.width.round() as i32,
        frame.height.round() as i32,
    )
}

pub struct TappyApp {
    prefs: Preferences,
    assets: AssetStore,
    audio: TapSound,
    physics: ArmPhysics,
    ink: InkCanvas,
    typewriter: TypewriterOverlay,
    spotlight: SpotlightController,
    tap_ripples: Vec<TapRipple>,
    screen_boards: HashMap<(i32, i32, i32, i32), BoardSnapshot>,
    screen_histories: HashMap<(i32, i32, i32, i32), UndoHistory>,
    input_hook: InputHook,
    tray: Option<TrayController>,
    hotkeys: Option<HotKeyController>,

    gpu: Option<GpuContext>,
    overlay_window: Option<Arc<Window>>,
    overlay_renderer: Option<OverlayRenderer>,

    toolbar_window: Option<EguiWindow>,
    toolbar_ui: ToolbarUi,
    toolbar_rect: Rect,
    toolbar_visible: bool,
    toolbar_focusable: bool,
    toolbar_reveal_until: Instant,
    hint_until: Option<Instant>,

    settings_window: Option<EguiWindow>,
    settings_ui: SettingsUi,
    settings_visible: bool,
    intro: Option<IntroShowcase>,
    intro_hud_ui: IntroHudUi,
    intro_last_frame: Instant,
    intro_last_hud_redraw: Instant,
    intro_hud_last_finished: bool,
    pending_export_png: bool,
    pending_import_hand_name: Option<String>,
    gpu_recovery_needed: bool,
    next_gpu_retry_at: Option<Instant>,
    windows_resnap_needed: bool,
    /// Re-send the toolbar position after it renders until Hyprland has applied it.
    toolbar_place_retries: u8,
    next_toolbar_place_check: Option<Instant>,
    #[cfg(target_os = "linux")]
    overlay_place_retries: u8,
    #[cfg(target_os = "linux")]
    overlay_needs_focus: bool,
    #[cfg(target_os = "linux")]
    next_overlay_place_check: Option<Instant>,
    has_resumed: bool,
    was_over_toolbar: bool,
    cached_frame_period: Duration,

    active: bool,
    click_through: bool,
    normal_cursor: bool,
    overlay_click_through_applied: Option<bool>,
    toolbar_click_through_applied: Option<bool>,
    down_point: Option<Point>,
    stroke_last_moved: Instant,
    stroke_last_point: Option<Point>,
    smart_shape_snapped: bool,
    erasing_drag: bool,
    last_erase_point: Option<Point>,
    hold_mode: bool,
    eraser_active: bool,
    highlighter_mode: bool,
    hovered_stroke_index: Option<usize>,
    board_store: BoardStore,
    undo_history: UndoHistory,
    cached_boards: Vec<String>,
    current_screen: ScreenInfo,
    last_cursor: (f64, f64),
    still_since: Instant,
    last_frame: Instant,
    last_active_tick: Instant,
    last_ipc_poll: Instant,
    last_cursor_reassert: Instant,
    last_screen_check: Instant,
    toolbar_dirty: bool,
    toolbar_repaint_at: Option<Instant>,
    settings_repaint_at: Option<Instant>,
    overlay_dirty: bool,
    overlay_occluded: bool,
    was_busy: bool,
    autosave_dirty_since: Option<Instant>,
    last_pass_through: Option<(bool, Vec<Rect>)>,
    registered_shortcuts: (Shortcut, Shortcut),
    last_automation_state: Option<AutomationStateKey>,
    last_tray_state: Option<TrayStateKey>,
    applied_dock_icon_visible: Option<bool>,
    #[cfg(target_os = "linux")]
    wayland_input: WaylandInputState,
    startup_command: Option<Command>,
}

impl TappyApp {
    pub fn new(startup_command: Option<Command>) -> Self {
        let prefs = Preferences::load();
        let assets = AssetStore::new();
        let style_rgba = assets
            .resolve_style(&prefs.selected_style)
            .map(|s| s.ink)
            .unwrap_or([0.53, 0.33, 0.95, 1.0]);
        let ink_color = prefs.ink_choice.resolved(style_rgba);
        let now = Instant::now();
        let hold_mode = prefs.hold_annotations;
        let highlighter_mode = prefs.highlighter_mode;
        let mut spotlight = SpotlightController::new(
            prefs.spotlight_enabled,
            prefs.spotlight_shape,
            prefs.spotlight_radius,
            prefs.spotlight_dim_opacity,
        );

        let mut ink = InkCanvas::new(ink_color);
        ink.set_hold_mode(hold_mode);
        let mut typewriter = TypewriterOverlay::new();
        typewriter.set_hold_mode(hold_mode);
        typewriter.set_font_scale(prefs.typewriter_scale);

        let board_store = BoardStore::new();
        let cached_boards: Vec<String> = board_store
            .list()
            .into_iter()
            .map(|b| b.name)
            .collect();
        if prefs.keep_annotations_on_hide {
            if let Ok(snap) = board_store.load_autosave() {
                if !snap.is_empty() {
                    snap.apply_to(&mut ink, &mut typewriter, now);
                    spotlight.set_stops(snap.focus_stops);
                }
            }
        }

        let registered_shortcuts = (prefs.toggle_shortcut.clone(), prefs.clear_shortcut.clone());

        Self {
            prefs,
            assets,
            audio: TapSound::new(),
            physics: ArmPhysics::new(),
            ink,
            typewriter,
            spotlight,
            tap_ripples: Vec::new(),
            screen_boards: HashMap::new(),
            screen_histories: HashMap::new(),
            input_hook: InputHook::new(),
            tray: None,
            hotkeys: None,
            gpu: None,
            overlay_window: None,
            overlay_renderer: None,
            toolbar_window: None,
            toolbar_ui: ToolbarUi::new(),
            toolbar_rect: Rect::default(),
            toolbar_visible: false,
            toolbar_focusable: false,
            toolbar_reveal_until: now,
            hint_until: None,
            settings_window: None,
            settings_ui: SettingsUi::new(),
            settings_visible: false,
            intro: None,
            intro_hud_ui: IntroHudUi::new(),
            intro_last_frame: now,
            intro_last_hud_redraw: now,
            intro_hud_last_finished: false,
            pending_export_png: false,
            pending_import_hand_name: None,
            gpu_recovery_needed: false,
            next_gpu_retry_at: None,
            windows_resnap_needed: false,
            toolbar_place_retries: 0,
            next_toolbar_place_check: None,
            #[cfg(target_os = "linux")]
            overlay_place_retries: 0,
            #[cfg(target_os = "linux")]
            overlay_needs_focus: false,
            #[cfg(target_os = "linux")]
            next_overlay_place_check: None,
            has_resumed: false,
            was_over_toolbar: false,
            cached_frame_period: BUSY_MAILBOX_INTERVAL,
            active: false,
            click_through: false,
            normal_cursor: false,
            overlay_click_through_applied: None,
            toolbar_click_through_applied: None,
            down_point: None,
            stroke_last_moved: now,
            stroke_last_point: None,
            smart_shape_snapped: false,
            erasing_drag: false,
            last_erase_point: None,
            hold_mode,
            eraser_active: false,
            highlighter_mode,
            hovered_stroke_index: None,
            board_store,
            undo_history: UndoHistory::new(),
            cached_boards,
            current_screen: ScreenInfo::default(),
            last_cursor: (0.0, 0.0),
            still_since: now,
            last_frame: now,
            last_active_tick: now,
            last_ipc_poll: now,
            last_cursor_reassert: now,
            last_screen_check: now,
            toolbar_dirty: true,
            toolbar_repaint_at: None,
            settings_repaint_at: None,
            overlay_dirty: true,
            overlay_occluded: false,
            was_busy: false,
            autosave_dirty_since: None,
            last_pass_through: None,
            registered_shortcuts,
            last_automation_state: None,
            last_tray_state: None,
            applied_dock_icon_visible: None,
            #[cfg(target_os = "linux")]
            wayland_input: WaylandInputState::default(),
            startup_command,
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    const ERASER_RADIUS: f32 = 22.0;

    /// On Windows, global screen coordinates (`ScreenInfo.frame`, `GetCursorPos`,
    /// `MSLLHOOKSTRUCT.pt`, `active_work_area`) are physical virtual-screen pixels under
    /// Per-Monitor DPI Awareness V2, while canvas/ink/physics/spotlight/typewriter operate in
    /// logical display coordinates (`physical / scale_factor`). On macOS/Linux they are already
    /// in logical coordinates (`coord_scale == 1.0`).
    fn coord_scale(&self) -> f64 {
        if cfg!(target_os = "windows") {
            self.current_screen.scale_factor.clamp(1.0, 4.0)
        } else {
            1.0
        }
    }

    fn screen_local_logical(&self, gx: f64, gy: f64) -> (f32, f32) {
        let s = self.coord_scale();
        (
            ((gx - self.current_screen.frame.x) / s) as f32,
            ((gy - self.current_screen.frame.y) / s) as f32,
        )
    }

    fn logical_screen_size(&self) -> (f32, f32) {
        let s = self.coord_scale();
        (
            (self.current_screen.frame.width / s).max(1.0) as f32,
            (self.current_screen.frame.height / s).max(1.0) as f32,
        )
    }

    fn refresh_target_frame_period(&mut self) {
        let hz = self
            .overlay_window
            .as_ref()
            .and_then(|w| w.current_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
            .map(|mhz| (mhz as f64 / 1000.0).clamp(60.0, 240.0))
            .unwrap_or(120.0);
        self.cached_frame_period = Duration::from_secs_f64(1.0 / hz);
    }

    fn target_frame_period(&self) -> Duration {
        self.cached_frame_period
    }

    fn sync_hook_global_hotkeys(&self) {
        self.input_hook.set_global_hotkeys(&[
            self.prefs.toggle_shortcut.clone(),
            self.prefs.clear_shortcut.clone(),
        ]);
    }

    /// Maps the floating toolbar's exact rendered interactive dark-glass surfaces (main pill +
    /// any open interactive tray) into global screen coordinates, excluding transparent window
    /// padding and non-interactive toasts/badges.
    fn toolbar_interactive_screen_rects(&self) -> Vec<Rect> {
        let cs = self.coord_scale();
        if self.toolbar_ui.interactive_rects.is_empty() {
            return vec![self.toolbar_rect];
        }
        self.toolbar_ui
            .interactive_rects
            .iter()
            .filter_map(|r| {
                let w = (r.width() as f64) * cs;
                let h = (r.height() as f64) * cs;
                if w > 1.0 && h > 1.0 {
                    Some(Rect::new(
                        self.toolbar_rect.x + (r.min.x as f64) * cs,
                        self.toolbar_rect.y + (r.min.y as f64) * cs,
                        w,
                        h,
                    ))
                } else {
                    None
                }
            })
            .collect()
    }

    fn eraser_radius(&self) -> f32 {
        self.prefs
            .eraser_radius
            .clamp(ERASER_RADIUS_MIN, ERASER_RADIUS_MAX)
    }

    fn should_preserve_annotations(&self) -> bool {
        self.prefs.keep_annotations_on_hide || self.hold_mode
    }

    fn any_toolbar_tray_open(&self) -> bool {
        self.toolbar_ui.has_open_tray()
    }

    fn mark_annotations_dirty(&mut self) {
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        if self.should_preserve_annotations() {
            self.autosave_dirty_since.get_or_insert_with(Instant::now);
        }
        self.sync_tray_state();
    }

    fn flush_autosave_now(&mut self) {
        self.autosave_dirty_since = None;
        if !self.should_preserve_annotations() {
            return;
        }
        if self.ink.strokes.is_empty()
            && self.typewriter.export_strips().is_empty()
            && self.spotlight.stops().is_empty()
        {
            let _ = self.board_store.clear_autosave();
        } else if let Err(e) = self.board_store.save_autosave_with_stops(
            &self.ink,
            &self.typewriter,
            self.spotlight.stops(),
        ) {
            log::warn!("Failed to save autosave board: {e}");
        }
    }

    fn sync_from_preferences(&mut self) {
        self.prefs.sanitize();
        self.prefs.save();
        self.sync_ink_color();
        self.hold_mode = self.prefs.hold_annotations;
        self.spotlight.set_enabled(self.prefs.spotlight_enabled);
        self.spotlight.set_shape(self.prefs.spotlight_shape);
        self.spotlight.set_target_radius(self.prefs.spotlight_radius);
        self.spotlight
            .set_target_dim_opacity(self.prefs.spotlight_dim_opacity);
        self.highlighter_mode = self.prefs.highlighter_mode;
        self.ink.set_hold_mode(self.hold_mode);
        self.typewriter.set_hold_mode(self.hold_mode);
        self.typewriter.set_font_scale(self.prefs.typewriter_scale);
        if let Some(ref tb) = self.toolbar_window {
            platform::set_window_capture_excluded(
                &tb.window,
                self.prefs.hide_toolbar_from_capture,
            );
        }
        if self.applied_dock_icon_visible != Some(self.prefs.show_dock_icon) {
            platform::set_dock_icon_visible(self.prefs.show_dock_icon);
            self.applied_dock_icon_visible = Some(self.prefs.show_dock_icon);
        }
        self.input_hook.set_interact_key(self.prefs.interact_key);
        self.input_hook
            .set_double_shift_enabled(self.prefs.double_shift_click_through);

        let next_shortcuts = (
            self.prefs.toggle_shortcut.clone(),
            self.prefs.clear_shortcut.clone(),
        );
        if next_shortcuts != self.registered_shortcuts {
            self.registered_shortcuts = next_shortcuts;
            self.sync_hook_global_hotkeys();
            if let Some(ref mut hk) = self.hotkeys {
                hk.register_from_prefs(&self.prefs);
                let warnings = hk.registration_warnings();
                if !warnings.is_empty() {
                    let joined = warnings.join(" • ");
                    log::warn!("Hotkey re-registration warning: {joined}");
                    self.settings_ui.hotkey_warning = Some(joined);
                } else {
                    self.settings_ui.hotkey_warning = None;
                }
            }
        }

        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.write_state();
    }

    fn set_sound(&mut self, enabled: bool) {
        let style = self.prefs.selected_style.clone();
        self.prefs.set_sound_for(&style, enabled);
        self.prefs.save();
        self.toolbar_dirty = true;
        self.write_state();
    }

    fn update_stroke_drag(&mut self, start: Point, p: Point) {
        let now = Instant::now();
        if should_drag_start(start, p, self.ink.is_drawing()) {
            let (_, sh) = self.logical_screen_size();
            let width = pen_stroke_width(sh as f64) * self.prefs.pen_width_scale;
            if self.highlighter_mode {
                // `InkCanvas::begin_highlighter` scales `width` by 3x internally.
                self.ink.begin_highlighter(start, width);
            } else {
                self.ink.begin(start, width);
            }
            self.stroke_last_moved = now;
            self.stroke_last_point = Some(p);
            self.smart_shape_snapped = false;
        }
        if self.ink.is_drawing() {
            let ver_before = self.ink.version();
            let moved = self
                .stroke_last_point
                .map(|prev| prev.dist(p) >= 2.0)
                .unwrap_or(true);
            if moved {
                self.stroke_last_moved = now;
                self.stroke_last_point = Some(p);
            }

            let shift = platform::shift_modifier_held();
            let arrow_mod = platform::arrow_modifier_held();
            if shift && arrow_mod {
                self.ink.extend_rectangle(p);
                self.smart_shape_snapped = false;
            } else if shift {
                self.ink.extend_straight_line(snap_straight_endpoint(start, p));
                self.ink.set_arrow(false);
                self.smart_shape_snapped = false;
            } else if !self.smart_shape_snapped {
                self.ink.set_arrow(arrow_mod);
                self.ink.extend(p);
                if self.prefs.smart_shapes
                    && now.saturating_duration_since(self.stroke_last_moved) >= SMART_SHAPE_PAUSE
                {
                    if let Some(kind) = self.ink.try_snap_active_smart_shape() {
                        self.smart_shape_snapped = true;
                        self.physics.micro_tap();
                        if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
                            self.audio.play_typewriter_key(1.22, 0.55);
                        }
                        self.show_toast(format!("Snapped to {kind}"));
                    }
                }
            }
            if self.ink.version() != ver_before {
                self.overlay_dirty = true;
            }
        }
    }

    fn toolbar_state(&self) -> ToolbarState {
        ToolbarState {
            needs_permission: !self.input_hook.is_installed() && !platform::has_input_permission(),
            click_through: self.click_through,
            hold_mode: self.hold_mode,
            eraser_mode: self.eraser_active,
            spotlight_mode: self.spotlight.enabled,
            spotlight_shape: self.spotlight.shape,
            spotlight_pinned: self.spotlight.pinned,
            focus_stop_count: self.spotlight.stops().len(),
            active_focus_stop: self.spotlight.active_stop_index(),
            highlighter_mode: self.highlighter_mode,
            can_undo: self.undo_history.can_undo(),
            can_redo: self.undo_history.can_redo(),
            has_annotations: !self.ink.strokes.is_empty() || !self.typewriter.strips().is_empty(),
            saved_boards: self.cached_boards.clone(),
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        let now = Instant::now();
        let until = now + Duration::from_millis(2200);
        self.toolbar_ui.hint_text = Some(msg.into());
        self.hint_until = Some(until);
        if self.toolbar_reveal_until < until {
            self.toolbar_reveal_until = until;
        }
        self.toolbar_dirty = true;
    }

    fn refresh_board_list(&mut self) {
        self.cached_boards = self
            .board_store
            .list()
            .into_iter()
            .map(|b| b.name)
            .collect();
        self.toolbar_dirty = true;
    }

    fn set_hold_mode(&mut self, on: bool) {
        self.hold_mode = on;
        self.prefs.hold_annotations = on;
        self.prefs.save();
        self.ink.set_hold_mode(on);
        self.typewriter.set_hold_mode(on);
        self.overlay_dirty = true;
        if on {
            self.autosave_dirty_since.get_or_insert_with(Instant::now);
        }
        self.show_toast(if on {
            "Hold ON — annotations stay on screen"
        } else {
            "Hold OFF — strokes fade normally"
        });
        self.write_state();
    }

    fn set_spotlight(&mut self, on: bool) {
        self.spotlight.set_enabled(on);
        self.prefs.spotlight_enabled = on;
        self.prefs.save();
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.show_toast(if on {
            format!("Spotlight ON ({} · scroll to resize)", self.spotlight.shape.title())
        } else {
            "Spotlight OFF".into()
        });
        self.write_state();
    }

    fn set_spotlight_shape(&mut self, shape: SpotlightShape) {
        self.spotlight.set_shape(shape);
        self.prefs.spotlight_shape = shape;
        self.prefs.save();
        if !self.spotlight.enabled {
            self.spotlight.set_enabled(true);
            self.prefs.spotlight_enabled = true;
            self.prefs.save();
        }
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.show_toast(format!("Spotlight: {}", shape.title()));
        self.write_state();
    }

    fn set_spotlight_pinned(&mut self, pinned: bool) {
        let (lx, ly) = self.screen_local_logical(self.last_cursor.0, self.last_cursor.1);
        self.spotlight.set_pinned(pinned, lx, ly);
        if pinned && !self.prefs.spotlight_enabled {
            self.prefs.spotlight_enabled = true;
            self.prefs.save();
        }
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.show_toast(if pinned {
            "Spotlight pinned — move hand freely"
        } else {
            "Spotlight following cursor"
        });
        self.write_state();
    }

    fn adjust_spotlight_radius(&mut self, delta: f32) {
        let next = self.spotlight.adjust_radius_by(delta);
        self.prefs.spotlight_radius = next;
        self.prefs.save();
        self.overlay_dirty = true;
        self.show_toast(format!("Spotlight size: {:.0} px", next));
    }

    fn add_focus_stop(&mut self, caption: Option<String>) {
        let (sw, sh) = self.logical_screen_size();
        let over_toolbar = self.toolbar_visible
            && self
                .toolbar_rect
                .contains(self.last_cursor.0, self.last_cursor.1);
        let (lx, ly) = if over_toolbar {
            (sw * 0.5, sh * 0.45)
        } else {
            self.screen_local_logical(self.last_cursor.0, self.last_cursor.1)
        };
        if let Some(idx) = self.spotlight.add_stop(lx, ly, caption) {
            self.physics.micro_tap();
            if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
                self.audio.play_typewriter_key(1.15, 0.7);
            }
            self.mark_annotations_dirty();
            self.show_toast(format!(
                "Dropped Focus Stop #{} (Tab to glide)",
                idx + 1
            ));
        } else {
            self.show_toast("Maximum Focus Stops reached");
        }
    }

    fn activate_focus_stop(&mut self, idx: usize, caption: Option<String>) {
        self.prefs.spotlight_enabled = true;
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
            self.audio.play_typewriter_key(1.06, 0.65);
        }
        let total = self.spotlight.stops().len();
        self.show_toast(format!("Focus Stop {} / {}", idx + 1, total));
        if let Some(cap) = caption {
            self.stamp_phrase(&cap);
        }
        self.write_state();
    }

    fn next_focus_stop(&mut self) {
        if let Some((idx, stop)) = self.spotlight.next_stop() {
            let cap = stop.caption.clone();
            self.activate_focus_stop(idx, cap);
        } else {
            self.show_toast("No Focus Stops yet — press + Stop to add one");
        }
    }

    fn prev_focus_stop(&mut self) {
        if let Some((idx, stop)) = self.spotlight.prev_stop() {
            let cap = stop.caption.clone();
            self.activate_focus_stop(idx, cap);
        }
    }

    fn jump_to_focus_stop(&mut self, idx: usize) {
        if let Some(stop) = self.spotlight.jump_to_stop(idx) {
            let cap = stop.caption.clone();
            self.activate_focus_stop(idx, cap);
        }
    }

    fn clear_focus_stops(&mut self) {
        self.spotlight.clear_stops();
        self.mark_annotations_dirty();
        self.show_toast("Cleared Focus Stops");
    }

    fn set_pen_width_scale(&mut self, scale: f32) {
        self.prefs.pen_width_scale = scale.clamp(PEN_WIDTH_SCALE_MIN, PEN_WIDTH_SCALE_MAX);
        self.prefs.save();
        self.toolbar_dirty = true;
        self.show_toast(format!("Pen thickness: {:.0}%", self.prefs.pen_width_scale * 100.0));
    }

    fn set_typewriter_scale(&mut self, scale: f32) {
        self.prefs.typewriter_scale = scale.clamp(TYPEWRITER_SCALE_MIN, TYPEWRITER_SCALE_MAX);
        self.typewriter.set_font_scale(self.prefs.typewriter_scale);
        self.prefs.save();
        self.toolbar_dirty = true;
        self.show_toast(format!(
            "Typewriter size: {:.0}%",
            self.prefs.typewriter_scale * 100.0
        ));
    }

    fn export_png(&mut self, path_opt: Option<String>, event_loop: &ActiveEventLoop) {
        if self.ink.strokes.is_empty() && self.typewriter.export_strips().is_empty() {
            self.show_toast("Nothing on canvas to export");
            return;
        }
        let target_path = if let Some(p) = path_opt {
            Some(PathBuf::from(p))
        } else {
            self.toolbar_ui.close_trays();
            let was_active = self.active;
            let was_toolbar_visible = self.toolbar_visible;
            if was_active {
                self.input_hook.set_active(false);
                platform::show_cursor();
                // Hide (or unmap on Wayland) topmost overlay/toolbar while the native Save dialog
                // is open so the dialog can never open trapped behind or blocked by the overlay.
                if platform::is_wayland() {
                    self.destroy_toolbar_window(false);
                    self.destroy_overlay_window();
                } else {
                    if let Some(ref win) = self.overlay_window {
                        win.set_visible(false);
                    }
                    if let Some(ref tb) = self.toolbar_window {
                        tb.window.set_visible(false);
                    }
                }
            }
            let mut dialog = rfd::FileDialog::new()
                .add_filter("PNG Image", &["png"])
                .set_file_name("tappy-board.png");
            if let Some(dir) = default_export_dir() {
                dialog = dialog.set_directory(dir);
            }
            let picked = dialog.save_file();
            if was_active {
                if platform::is_wayland() {
                    self.ensure_overlay_window(event_loop);
                }
                if let Some(ref win) = self.overlay_window {
                    win.set_visible(true);
                    platform::configure_overlay_window(win);
                    platform::position_overlay_window(win, self.current_screen.frame);
                    if platform::is_wayland() {
                        win.set_cursor_visible(self.normal_cursor || self.click_through);
                    }
                    win.request_redraw();
                }
                self.overlay_click_through_applied = None;
                self.apply_overlay_click_through(resolve_overlay_click_through(
                    self.click_through,
                    self.normal_cursor,
                    false,
                ));
                self.arm_hyprland_overlay_sync(true);
                if was_toolbar_visible {
                    if platform::is_wayland() {
                        self.ensure_toolbar_window(event_loop);
                    }
                    if let Some(ref tb) = self.toolbar_window {
                        tb.window.set_visible(true);
                        platform::configure_toolbar_window(&tb.window);
                        platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                        self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
                        self.next_toolbar_place_check = None;
                        platform::set_window_capture_excluded(
                            &tb.window,
                            self.prefs.hide_toolbar_from_capture,
                        );
                        tb.window.request_redraw();
                    }
                    self.toolbar_click_through_applied = None;
                }
                self.input_hook.set_active(true);
                if !self.normal_cursor {
                    platform::hide_cursor();
                }
            }
            picked
        };
        let Some(path) = target_path else { return };
        let (sw, sh) = self.logical_screen_size();
        let w = (sw.round() as u32).clamp(320, 8192);
        let h = (sh.round() as u32).clamp(240, 8192);
        match export::export_annotations_png(&path, w, h, &self.ink, &self.typewriter) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("PNG");
                self.show_toast(format!("Exported {name}"));
            }
            Err(e) => {
                log::warn!("PNG export failed: {e}");
                self.show_toast("PNG export failed");
            }
        }
    }

    fn import_custom_hand_from_path(&mut self, path: &Path, name: String) {
        match self.assets.import_custom_hand(path, name) {
            Ok(id) => {
                if let Some(ref mut r) = self.overlay_renderer {
                    r.evict_hand_texture(&id);
                }
                self.toolbar_ui.thumbs.invalidate(&id);
                self.settings_ui.thumbs.invalidate(&id);
                self.prefs.selected_style = id.clone();
                if self.prefs.pinned_styles.len() < crate::preferences::MAX_PINNED
                    && !self.prefs.pinned_styles.contains(&id)
                {
                    self.prefs.pinned_styles.push(id);
                }
                self.prefs.save();
                self.sync_ink_color();
                self.overlay_dirty = true;
                self.toolbar_dirty = true;
                self.settings_ui.status_message = Some("Custom hand imported!".into());
                self.write_state();
            }
            Err(e) => {
                self.settings_ui.status_message = Some(e);
            }
        }
    }

    fn set_eraser(&mut self, on: bool) {
        self.eraser_active = on;
        if on {
            self.release_drag();
        } else {
            self.hovered_stroke_index = None;
            self.erasing_drag = false;
            self.last_erase_point = None;
        }
        self.overlay_dirty = true;
        self.show_toast(if on {
            "Eraser ON — click or drag to erase"
        } else {
            "Eraser OFF"
        });
        self.toolbar_dirty = true;
        self.sync_tray_state();
    }

    fn set_highlighter(&mut self, on: bool) {
        self.highlighter_mode = on;
        self.prefs.highlighter_mode = on;
        self.prefs.save();
        if on && self.eraser_active {
            self.eraser_active = false;
            self.hovered_stroke_index = None;
            self.erasing_drag = false;
            self.last_erase_point = None;
            self.overlay_dirty = true;
        }
        self.show_toast(if on { "Highlighter ON" } else { "Pen mode" });
        self.toolbar_dirty = true;
        self.sync_tray_state();
    }

    fn clear_all_annotations(&mut self) {
        self.release_drag();
        let exported_strips: Vec<SavedStrip> = self
            .typewriter
            .export_strips()
            .iter()
            .map(SavedStrip::from)
            .collect();
        if self.ink.strokes.is_empty() && exported_strips.is_empty() {
            // Also dismiss any empty armed typing cursor without polluting undo history.
            if self.typewriter.cancel_typing() {
                self.overlay_dirty = true;
                self.toolbar_dirty = true;
            }
            return;
        }
        let prev_strokes = self.ink.strokes.clone();
        self.ink.clear();
        self.typewriter.clear();
        self.hovered_stroke_index = None;
        self.undo_history.push(HistoryAction::ClearAll {
            strokes: prev_strokes,
            strips: exported_strips,
        });
        self.autosave_dirty_since = None;
        if self.should_preserve_annotations() {
            // Preserves Spotlight Focus Stops if any exist, or removes `_last_session` when empty.
            self.flush_autosave_now();
        } else {
            let _ = self.board_store.clear_autosave();
        }
        self.overlay_dirty = true;
        self.show_toast("Cleared all annotations");
        self.sync_tray_state();
    }

    fn perform_undo(&mut self) {
        self.release_drag();
        if self
            .undo_history
            .undo_apply(&mut self.ink, &mut self.typewriter, Instant::now())
        {
            self.hovered_stroke_index = None;
            self.mark_annotations_dirty();
            self.show_toast("Undid");
        }
    }

    fn perform_redo(&mut self) {
        self.release_drag();
        if self
            .undo_history
            .redo_apply(&mut self.ink, &mut self.typewriter, Instant::now())
        {
            self.hovered_stroke_index = None;
            self.mark_annotations_dirty();
            self.show_toast("Redid");
        }
    }

    fn save_board(&mut self, name: Option<String>) {
        let board_name = next_board_name(name, &self.cached_boards);
        let snap = BoardSnapshot::capture_with_stops(
            &board_name,
            &self.ink,
            &self.typewriter,
            self.spotlight.stops(),
        );
        match self.board_store.save(&snap) {
            Ok(_) => {
                self.refresh_board_list();
                self.show_toast(format!("Saved '{board_name}'"));
            }
            Err(e) => {
                log::warn!("Failed to save board '{board_name}': {e}");
                self.show_toast("Failed to save board");
            }
        }
    }

    fn load_board(&mut self, name: &str) {
        self.release_drag();
        match self.board_store.load(name) {
            Ok(snap) => {
                let prev_strips: Vec<SavedStrip> = self
                    .typewriter
                    .export_strips()
                    .iter()
                    .map(SavedStrip::from)
                    .collect();
                if !self.ink.strokes.is_empty() || !prev_strips.is_empty() {
                    self.undo_history.push(HistoryAction::ClearAll {
                        strokes: self.ink.strokes.clone(),
                        strips: prev_strips,
                    });
                }
                snap.apply_to(&mut self.ink, &mut self.typewriter, Instant::now());
                self.spotlight.set_stops(snap.focus_stops);
                self.flush_autosave_now();
                self.hovered_stroke_index = None;
                self.overlay_dirty = true;
                self.toolbar_dirty = true;
                self.show_toast(format!("Loaded '{name}'"));
            }
            Err(e) => {
                log::warn!("Failed to load board '{name}': {e}");
                self.show_toast(format!("Could not load '{name}'"));
            }
        }
    }

    fn drain_committed_strips(&mut self) {
        let committed = self.typewriter.drain_committed_strips();
        if !committed.is_empty() {
            for snap in committed {
                self.undo_history
                    .push(HistoryAction::AddStrip(SavedStrip::from(&snap)));
            }
            self.mark_annotations_dirty();
        }
    }

    fn delete_board(&mut self, name: &str) {
        match self.board_store.delete(name) {
            Ok(true) => {
                self.refresh_board_list();
                self.show_toast(format!("Deleted '{name}'"));
            }
            Ok(false) => {}
            Err(e) => {
                log::warn!("Failed to delete board '{name}': {e}");
            }
        }
    }

    fn erase_at(&mut self, lx: f32, ly: f32) -> bool {
        let (sw, sh) = self.logical_screen_size();
        let cur = Point::new(lx, ly);
        let prev = self.last_erase_point.replace(cur);
        let mut erased = false;
        let eraser_r = self.eraser_radius();
        let removed_strokes = if let Some(prev) = prev {
            self.ink
                .erase_along_segment_indexed(prev, cur, eraser_r)
        } else {
            self.ink.erase_near_indexed(cur, eraser_r)
        };
        for (index, stroke) in removed_strokes {
            self.undo_history
                .push(HistoryAction::RemoveStroke { index, stroke });
            erased = true;
        }
        if let Some(snap) = self.typewriter.erase_strip_at(lx, ly, sw, sh) {
            self.undo_history
                .push(HistoryAction::RemoveStrip(SavedStrip::from(&snap)));
            erased = true;
        }
        if erased {
            self.hovered_stroke_index = None;
            self.mark_annotations_dirty();
        }
        erased
    }

    fn stamp_phrase(&mut self, phrase: &str) {
        let trimmed = phrase.trim();
        if trimmed.is_empty() {
            return;
        }
        self.toolbar_ui.close_trays();
        let now = Instant::now();
        let (sw, sh) = self.logical_screen_size();
        let over_toolbar = self.toolbar_visible
            && self
                .toolbar_rect
                .contains(self.last_cursor.0, self.last_cursor.1);
        let (ax, ay) = if over_toolbar {
            (sw * 0.35, sh * 0.42)
        } else {
            self.screen_local_logical(self.last_cursor.0, self.last_cursor.1)
        };
        let mut chars = trimmed.chars();
        if let Some(first) = chars.next() {
            let evs = self
                .typewriter
                .type_char(first, ax, ay, sw, self.ink.color, now);
            for ev in evs {
                self.play_typewriter_audio(ev);
            }
            let rest = format!("{}\n", chars.as_str());
            self.typewriter.enqueue_text(&rest, now);
            self.physics.micro_tap();
            self.overlay_dirty = true;
        }
        self.toolbar_dirty = true;
    }

    fn sync_ink_color(&mut self) {
        let style_rgba = self
            .assets
            .resolve_style(&self.prefs.selected_style)
            .map(|s| s.ink)
            .unwrap_or([0.53, 0.33, 0.95, 1.0]);
        self.ink.color = self.prefs.ink_choice.resolved(style_rgba);
    }

    fn write_state(&mut self) {
        let styles = self.assets.all_styles();
        let sound_on = self.prefs.sound_enabled_for(&self.prefs.selected_style);

        let auto_key = AutomationStateKey {
            active: self.active,
            style: self.prefs.selected_style.clone(),
            sound_on,
            hold_mode: self.hold_mode,
            spotlight: self.spotlight.enabled,
            style_ids: styles.iter().map(|s| s.id.clone()).collect(),
        };
        if self.last_automation_state.as_ref() != Some(&auto_key) {
            Automation::write_state(
                self.active,
                &self.prefs.selected_style,
                sound_on,
                self.hold_mode,
                self.spotlight.enabled,
                &styles,
            );
            self.last_automation_state = Some(auto_key);
        }

        self.sync_tray_state();
    }

    fn sync_tray_state(&mut self) {
        let Some(ref tray) = self.tray else {
            return;
        };
        let sound_on = self.prefs.sound_enabled_for(&self.prefs.selected_style);
        let menu_state = TrayMenuState {
            active: self.active,
            click_through: self.click_through,
            hold_mode: self.hold_mode,
            eraser_active: self.eraser_active,
            spotlight_mode: self.spotlight.enabled,
            spotlight_pinned: self.spotlight.pinned,
            spotlight_shape: self.spotlight.shape,
            has_focus_stops: !self.spotlight.stops().is_empty(),
            can_undo: self.undo_history.can_undo(),
            can_redo: self.undo_history.can_redo(),
        };
        let tray_key = TrayStateKey {
            menu_state,
            sound_on,
            double_shift_click_through: self.prefs.double_shift_click_through,
            toggle_shortcut: self.prefs.toggle_shortcut.clone(),
            clear_shortcut: self.prefs.clear_shortcut.clone(),
        };
        if self.last_tray_state.as_ref() != Some(&tray_key) {
            tray.update_state(menu_state, &self.prefs);
            self.last_tray_state = Some(tray_key);
        }
    }

    fn destroy_overlay_window(&mut self) {
        if self.overlay_renderer.is_some() {
            if let Some(ref gpu) = self.gpu {
                gpu.device.poll(wgpu::Maintain::Wait);
            }
        }
        // Drop `OverlayRenderer` (and its `wgpu::Surface`) BEFORE dropping the `winit::Window`
        // so the Vulkan/EGL surface is always destroyed while the underlying `wl_surface` is alive.
        self.overlay_renderer = None;
        self.overlay_window = None;
        self.overlay_click_through_applied = None;
        #[cfg(target_os = "linux")]
        {
            self.overlay_place_retries = 0;
            self.overlay_needs_focus = false;
            self.next_overlay_place_check = None;
        }
    }

    fn apply_overlay_click_through(&mut self, click_through: bool) {
        if self.overlay_click_through_applied == Some(click_through) {
            return;
        }
        self.overlay_click_through_applied = Some(click_through);
        if let Some(ref win) = self.overlay_window {
            platform::set_overlay_click_through(win, click_through);
            if platform::is_wayland() {
                win.request_redraw();
            }
        }
    }

    fn apply_toolbar_click_through(&mut self, click_through: bool) {
        if self.toolbar_click_through_applied == Some(click_through) {
            return;
        }
        self.toolbar_click_through_applied = Some(click_through);
        if let Some(ref tb) = self.toolbar_window {
            platform::set_toolbar_click_through(&tb.window, click_through);
            if platform::is_wayland() {
                tb.window.request_redraw();
            }
        }
    }

    fn destroy_toolbar_window(&mut self, refocus_overlay: bool) {
        if let Some(ref tb) = self.toolbar_window {
            if self.toolbar_focusable {
                platform::set_toolbar_focusable(&tb.window, false);
            }
            platform::set_toolbar_click_through(&tb.window, true);
            platform::release_hidden_window_input(&tb.window);
            if let Some(ref gpu) = self.gpu {
                gpu.device.poll(wgpu::Maintain::Wait);
            }
        }
        self.toolbar_window = None;
        self.toolbar_click_through_applied = None;
        // Clear egui TextureHandles bound to the dropped EguiWindow's Context so recreating the
        // toolbar re-uploads thumbnails cleanly.
        self.toolbar_ui.thumbs.clear();
        self.intro_hud_ui.thumbs.clear();
        self.toolbar_focusable = false;
        self.toolbar_place_retries = 0;
        self.next_toolbar_place_check = None;
        self.toolbar_repaint_at = None;
        #[cfg(target_os = "linux")]
        if refocus_overlay
            && self.active
            && self.overlay_window.is_some()
            && platform::is_wayland()
            && platform::hyprland::is_hyprland()
        {
            platform::hyprland::focus_window("tappy-overlay");
        }
        #[cfg(not(target_os = "linux"))]
        let _ = refocus_overlay;
    }

    fn close_settings_window(&mut self) {
        if platform::is_wayland() {
            // `set_visible(false)` is a no-op on Wayland; destroy the surface to unmap it cleanly.
            if self.settings_window.is_some() {
                if let Some(ref gpu) = self.gpu {
                    gpu.device.poll(wgpu::Maintain::Wait);
                }
            }
            self.settings_window = None;
            self.settings_ui.thumbs.clear();
        } else if let Some(ref sw) = self.settings_window {
            sw.window.set_visible(false);
        }
        self.settings_visible = false;
        self.settings_repaint_at = None;
    }

    fn raise_toolbar_above_overlay_if_visible(&self) {
        #[cfg(target_os = "linux")]
        if self.toolbar_visible
            && self.toolbar_window.is_some()
            && platform::is_wayland()
            && platform::hyprland::is_hyprland()
        {
            platform::hyprland::raise_window("tappy-toolbar");
        }
    }

    fn arm_hyprland_overlay_sync(&mut self, focus: bool) {
        #[cfg(target_os = "linux")]
        if platform::is_wayland() && platform::hyprland::is_hyprland() {
            self.overlay_place_retries = OVERLAY_PLACE_RETRIES;
            self.next_overlay_place_check = None;
            if focus {
                self.overlay_needs_focus = true;
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = focus;
    }

    #[cfg(target_os = "linux")]
    fn tick_hyprland_overlay_sync(&mut self, now: Instant) {
        if !self.active
            || self.overlay_window.is_none()
            || !platform::is_wayland()
            || !platform::hyprland::is_hyprland()
            || (self.overlay_place_retries == 0 && !self.overlay_needs_focus)
        {
            return;
        }
        if self.next_overlay_place_check.is_some_and(|at| now < at) {
            return;
        }
        let Some(state) = platform::hyprland::window_state("tappy-overlay") else {
            if self.overlay_place_retries > 0 {
                self.overlay_place_retries -= 1;
                self.next_overlay_place_check = now.checked_add(PLACE_RETRY_INTERVAL);
            } else {
                self.overlay_needs_focus = false;
                self.next_overlay_place_check = None;
            }
            return;
        };
        if state.floating == Some(false) {
            platform::hyprland::reinstall_runtime_window_rules_after_reload();
        }
        let frame = self.current_screen.frame;
        if !state.matches_origin(frame) {
            platform::hyprland::place_window(
                "tappy-overlay",
                frame.x,
                frame.y,
                Some(frame.width),
                Some(frame.height),
            );
            platform::hyprland::raise_window("tappy-overlay");
            if self.overlay_place_retries > 0 {
                self.overlay_place_retries -= 1;
                self.next_overlay_place_check = now.checked_add(PLACE_RETRY_INTERVAL);
            } else {
                self.next_overlay_place_check = None;
            }
        } else {
            self.overlay_place_retries = 0;
            self.next_overlay_place_check = None;
        }
        if self.overlay_needs_focus {
            self.overlay_needs_focus = false;
            platform::hyprland::focus_window("tappy-overlay");
        }
        self.raise_toolbar_above_overlay_if_visible();
    }

    fn ensure_overlay_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.overlay_window.is_some() && self.overlay_renderer.is_some() {
            return;
        }
        let (cx, cy) = platform::cursor_position();
        let screen = platform::active_screen_for_cursor(cx, cy);
        self.current_screen = screen;

        let attrs = WindowAttributes::default()
            .with_title("Tappy Overlay")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_visible(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            attrs
                .with_inner_size(PhysicalSize::new(
                    (screen.frame.width.round() as u32).max(1),
                    (screen.frame.height.round() as u32).max(1),
                ))
                .with_position(PhysicalPosition::new(
                    screen.frame.x.round() as i32,
                    screen.frame.y.round() as i32,
                ))
                .with_skip_taskbar(true)
                .with_drag_and_drop(false)
                .with_corner_preference(CornerPreference::DoNotRound)
                .with_border_color(None)
        };
        #[cfg(not(target_os = "windows"))]
        let attrs = attrs
            .with_inner_size(LogicalSize::new(screen.frame.width, screen.frame.height))
            .with_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attrs = WindowAttributesExtWayland::with_name(
                attrs,
                "tappy-overlay",
                "tappy-overlay",
            );
            WindowAttributesExtX11::with_name(
                attrs,
                "tappy-overlay",
                "tappy-overlay",
            )
        };

        let Ok(win) = event_loop.create_window(attrs) else {
            log::error!("Failed to create overlay window");
            return;
        };
        #[cfg(target_os = "windows")]
        {
            if let Ok(src) = winit::window::CustomCursor::from_rgba(vec![0, 0, 0, 0], 1, 1, 0, 0) {
                let blank = event_loop.create_custom_cursor(src);
                win.set_cursor(blank);
            }
        }
        platform::configure_overlay_window(&win);
        platform::position_overlay_window(&win, screen.frame);
        self.raise_toolbar_above_overlay_if_visible();
        let win = Arc::new(win);
        let phys = win.inner_size();

        if let Some(ref gpu) = self.gpu {
            if self.overlay_renderer.is_none() {
                match gpu.instance.create_surface(win.clone()) {
                    Ok(surface) => {
                        let sf = win.scale_factor() as f32;
                        let renderer =
                            OverlayRenderer::new(gpu, surface, phys.width, phys.height, sf);
                        self.overlay_renderer = Some(renderer);
                    }
                    Err(e) => {
                        log::error!("Failed to create overlay GPU surface: {e}");
                        return;
                    }
                }
            }
        } else {
            match GpuContext::new_for_window(win.clone()) {
                Ok((gpu, surface)) => {
                    let sf = win.scale_factor() as f32;
                    let renderer = OverlayRenderer::new(&gpu, surface, phys.width, phys.height, sf);
                    self.gpu = Some(gpu);
                    self.overlay_renderer = Some(renderer);
                }
                Err(e) => {
                    log::error!("Failed to init GPU context: {e}");
                    return;
                }
            }
        }
        self.overlay_window = Some(win);
        self.overlay_click_through_applied = None;
        self.refresh_target_frame_period();
    }

    fn ensure_toolbar_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.toolbar_window.is_some() {
            return;
        }
        let Some(ref gpu) = self.gpu else { return };
        let work = platform::active_work_area(self.current_screen);
        let coord_scale = self.coord_scale();
        let [tw, th] = if let Some(ref intro) = self.intro {
            let snap = intro.hud_snapshot();
            let has_perm = platform::has_input_permission();
            let max_w = ((work.width / coord_scale) as f32 - 24.0).max(360.0);
            self.intro_hud_ui
                .desired_size_for_viewport(&snap, has_perm, max_w)
        } else {
            let tb_state = self.toolbar_state();
            let max_tb_w = ((work.width / coord_scale) as f32 - 16.0).max(320.0);
            self.toolbar_ui
                .desired_size_for_viewport(&self.prefs, &tb_state, max_tb_w)
        };
        let rect = compute_toolbar_rect_scaled(work, tw as f64, th as f64, coord_scale);

        let attrs = WindowAttributes::default()
            .with_title("Tappy Toolbar")
            .with_decorations(false)
            .with_transparent(true)
            // On Wayland, `with_resizable(false)` locks `xdg_toplevel` min_size == max_size to the
            // initial dimensions, preventing trays, toasts, and the Intro HUD from resizing.
            .with_resizable(platform::is_wayland())
            .with_visible(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(target_os = "windows")]
        let attrs = {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
            attrs
                .with_inner_size(PhysicalSize::new(
                    (rect.width.round() as u32).max(1),
                    (rect.height.round() as u32).max(1),
                ))
                .with_position(PhysicalPosition::new(
                    rect.x.round() as i32,
                    rect.y.round() as i32,
                ))
                .with_skip_taskbar(true)
                .with_drag_and_drop(false)
                .with_corner_preference(CornerPreference::DoNotRound)
                .with_border_color(None)
        };
        #[cfg(not(target_os = "windows"))]
        let attrs = attrs
            .with_inner_size(LogicalSize::new(rect.width, rect.height))
            .with_position(LogicalPosition::new(rect.x, rect.y));
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs.with_accepts_first_mouse(true)
        };
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attrs = WindowAttributesExtWayland::with_name(
                attrs,
                "tappy-toolbar",
                "tappy-toolbar",
            );
            WindowAttributesExtX11::with_name(
                attrs,
                "tappy-toolbar",
                "tappy-toolbar",
            )
        };

        let Ok(win) = event_loop.create_window(attrs) else {
            return;
        };
        platform::configure_toolbar_window(&win);
        platform::position_toolbar_window(&win, rect);
        let win = Arc::new(win);
        if let Ok(egui_win) = EguiWindow::new(gpu, win, true) {
            platform::set_window_capture_excluded(
                &egui_win.window,
                self.prefs.hide_toolbar_from_capture,
            );
            self.toolbar_rect = rect;
            self.toolbar_window = Some(egui_win);
            self.toolbar_click_through_applied = None;
        }
    }

    fn update_toolbar_layout(&mut self) {
        if self.intro.is_some() {
            self.update_intro_hud_layout();
            return;
        }
        let tb_state = self.toolbar_state();
        let work = platform::active_work_area(self.current_screen);
        let coord_scale = self.coord_scale();
        let max_tb_w = ((work.width / coord_scale) as f32 - 16.0).max(320.0);
        let [tw, th] = self
            .toolbar_ui
            .desired_size_for_viewport(&self.prefs, &tb_state, max_tb_w);
        let new_rect = compute_toolbar_rect_scaled(work, tw as f64, th as f64, coord_scale);
        let size_changed = (new_rect.width - self.toolbar_rect.width).abs() > 1.0
            || (new_rect.height - self.toolbar_rect.height).abs() > 1.0;
        if (new_rect.x - self.toolbar_rect.x).abs() > 1.0
            || (new_rect.y - self.toolbar_rect.y).abs() > 1.0
            || size_changed
        {
            self.toolbar_rect = new_rect;
            if size_changed {
                // Drop stale local interactive rects from the previous window height so hit-testing
                // falls back to `toolbar_rect` cleanly until egui renders the resized frame.
                self.toolbar_ui.interactive_rects.clear();
            }
            self.toolbar_dirty = true;
            if let Some(ref tb) = self.toolbar_window {
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = tb
                        .window
                        .request_inner_size(LogicalSize::new(new_rect.width, new_rect.height));
                    tb.window
                        .set_outer_position(LogicalPosition::new(new_rect.x, new_rect.y));
                }
                platform::position_toolbar_window(&tb.window, new_rect);
                if self.toolbar_visible {
                    self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
                    self.next_toolbar_place_check = None;
                }
            }
        }
    }

    fn open_tutorial(&mut self, event_loop: &ActiveEventLoop) {
        self.stop_intro(true);
        self.settings_ui.open_section(SettingsSection::Tutorial);
        self.open_settings(event_loop);
    }

    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        self.stop_intro(true);
        self.deactivate(true);
        #[cfg(target_os = "linux")]
        if platform::hyprland::is_hyprland() {
            platform::hyprland::ensure_runtime_window_rules();
        }
        if !platform::is_wayland() {
            self.ensure_overlay_window(event_loop);
        }
        if let Some(ref sw) = self.settings_window {
            sw.window.set_minimized(false);
            sw.window.set_visible(true);
            sw.window.focus_window();
            sw.window.request_redraw();
            self.settings_visible = true;
            return;
        }
        let attrs = WindowAttributes::default()
            .with_title("Tappy Settings")
            .with_inner_size(LogicalSize::new(820.0, 580.0))
            .with_min_inner_size(LogicalSize::new(680.0, 480.0))
            .with_theme(Some(Theme::Dark))
            .with_window_icon(load_app_window_icon())
            .with_visible(true);
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attrs = WindowAttributesExtWayland::with_name(
                attrs,
                "tappy-settings",
                "tappy-settings",
            );
            WindowAttributesExtX11::with_name(
                attrs,
                "tappy-settings",
                "tappy-settings",
            )
        };
        if let Ok(win) = event_loop.create_window(attrs) {
            let win = Arc::new(win);
            if self.gpu.is_none() {
                match GpuContext::new_for_window(win.clone()) {
                    Ok((gpu, surface)) => {
                        // Drop the temporary bootstrap surface before `EguiWindow::new` creates
                        // its own surface for `win` (required by Vulkan/Wayland).
                        drop(surface);
                        self.gpu = Some(gpu);
                    }
                    Err(e) => {
                        log::error!("Failed to init GPU context for settings window: {e}");
                        return;
                    }
                }
            }
            if let Some(ref gpu) = self.gpu {
                if let Ok(egui_win) = EguiWindow::new(gpu, win, false) {
                    egui_win.window.focus_window();
                    egui_win.window.request_redraw();
                    self.settings_window = Some(egui_win);
                    self.settings_visible = true;
                }
            }
        }
    }

    fn activate(&mut self, event_loop: &ActiveEventLoop) {
        if self.intro.is_some() {
            self.stop_intro(true);
        }
        if self.active {
            return;
        }
        if self.settings_visible {
            self.close_settings_window();
        }
        #[cfg(target_os = "linux")]
        if platform::hyprland::is_hyprland() {
            platform::hyprland::ensure_runtime_window_rules();
        }
        self.ensure_overlay_window(event_loop);
        if !platform::is_wayland() {
            self.ensure_toolbar_window(event_loop);
        }

        self.active = true;
        self.click_through = false;
        self.normal_cursor = false;
        self.was_over_toolbar = false;
        self.down_point = None;
        self.erasing_drag = false;
        self.last_erase_point = None;
        self.hovered_stroke_index = None;
        self.overlay_dirty = true;
        self.overlay_occluded = false;
        self.toolbar_dirty = true;
        self.toolbar_repaint_at = None;
        self.was_busy = true;
        let now = Instant::now();
        self.last_frame = now;
        self.last_active_tick = now;
        self.last_pass_through = None;
        self.physics.reset();
        if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
            self.audio.warm();
        }

        // Drain any stale events left over from a previous session before enabling the hook.
        while self.input_hook.try_recv().is_some() {}
        self.sync_hook_global_hotkeys();
        let installed = self.input_hook.install();
        self.input_hook.set_interact_key(self.prefs.interact_key);
        self.input_hook
            .set_double_shift_enabled(self.prefs.double_shift_click_through);
        self.input_hook.set_click_through(false);
        self.input_hook.set_typing_mode(false);
        self.input_hook.set_keys_pass_through(false);
        self.input_hook.set_active(installed);

        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);
        self.still_since = Instant::now();
        self.reposition_for_screen(platform::active_screen_for_cursor(cx, cy));
        self.update_toolbar_layout();

        platform::hide_cursor();
        if let Some(ref win) = self.overlay_window {
            win.set_visible(true);
            platform::configure_overlay_window(win);
            platform::position_overlay_window(win, self.current_screen.frame);
            if platform::is_wayland() {
                win.set_cursor_visible(false);
            }
            win.request_redraw();
        }
        self.overlay_click_through_applied = None;
        self.apply_overlay_click_through(false);
        self.arm_hyprland_overlay_sync(true);
        self.raise_toolbar_above_overlay_if_visible();

        self.toolbar_reveal_until = Instant::now() + Duration::from_secs(3);
        if installed && !self.prefs.first_run_hint_shown {
            self.prefs.first_run_hint_shown = true;
            self.prefs.save();
            self.toolbar_ui.hint_text = Some(
                "Click to tap  •  Drag to draw  •  Right-click to type  •  Double-tap Shift to click through  •  Esc to exit"
                    .into(),
            );
            self.hint_until = Some(Instant::now() + Duration::from_secs(8));
            self.toolbar_reveal_until = Instant::now() + Duration::from_secs(8);
        }

        self.write_state();
    }

    fn deactivate(&mut self, clear_ink: bool) {
        if self.intro.is_some() {
            self.stop_intro(true);
        }
        let should_preserve = self.should_preserve_annotations();
        if !self.active {
            if should_preserve {
                if self.autosave_dirty_since.is_some() {
                    self.flush_autosave_now();
                }
            } else if clear_ink {
                self.ink.clear();
                self.typewriter.clear();
            }
            platform::show_cursor();
            return;
        }
        // Finalize any in-progress stroke before hiding or autosaving so `ink.active` never leaks.
        self.release_drag();
        self.active = false;
        self.click_through = false;
        self.normal_cursor = false;
        self.was_over_toolbar = false;
        self.eraser_active = false;
        self.down_point = None;
        self.erasing_drag = false;
        self.last_erase_point = None;
        self.hovered_stroke_index = None;
        self.last_pass_through = None;
        self.toolbar_repaint_at = None;
        self.toolbar_place_retries = 0;
        self.next_toolbar_place_check = None;
        self.overlay_occluded = false;
        self.was_busy = false;
        #[cfg(target_os = "linux")]
        {
            self.wayland_input.reset_on_focus_loss();
            platform::update_wayland_modifiers(false, false, false, false);
        }
        self.physics.reset();
        platform::set_high_res_timer(false);
        self.audio.hint_idle();
        self.input_hook.set_active(false);
        self.input_hook.set_click_through(false);
        self.input_hook.set_typing_mode(false);
        self.input_hook.set_pass_through_rects(Vec::new());
        self.input_hook.set_keys_pass_through(false);
        while self.input_hook.try_recv().is_some() {}

        if should_preserve {
            self.flush_autosave_now();
        } else if clear_ink {
            self.ink.clear();
            self.typewriter.clear();
            self.autosave_dirty_since = None;
        }
        if platform::is_wayland() {
            // Wayland `set_visible(false)` is a no-op; destroy both overlay and toolbar surfaces
            // (keeping `self.gpu` alive) so inactive state leaves zero mapped surfaces, zero
            // frozen frames, and 100% native click-through to all other apps.
            self.destroy_toolbar_window(false);
            self.destroy_overlay_window();
        } else {
            if let Some(ref win) = self.overlay_window {
                platform::set_overlay_click_through(win, false);
                win.set_visible(false);
                platform::release_hidden_window_input(win);
            }
            if let Some(ref tb) = self.toolbar_window {
                if self.toolbar_focusable {
                    platform::set_toolbar_focusable(&tb.window, false);
                    self.toolbar_focusable = false;
                }
                platform::set_toolbar_click_through(&tb.window, true);
                tb.window.set_visible(false);
                platform::release_hidden_window_input(&tb.window);
            }
        }
        self.toolbar_visible = false;
        self.toolbar_ui.close_trays();
        platform::show_cursor();
        self.write_state();
    }

    fn start_intro(&mut self, event_loop: &ActiveEventLoop) {
        if self.active {
            self.deactivate(false);
        }
        if self.settings_visible {
            self.close_settings_window();
        }
        #[cfg(target_os = "linux")]
        if platform::hyprland::is_hyprland() {
            platform::hyprland::ensure_runtime_window_rules();
        }
        self.ensure_overlay_window(event_loop);

        let (cx, cy) = platform::cursor_position();
        let screen = platform::active_screen_for_cursor(cx, cy);
        self.current_screen = screen;
        self.refresh_target_frame_period();

        // Prewarm the showcase hand textures on the GPU so style swaps run at silky 120 Hz.
        if let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.overlay_renderer) {
            for &style_id in INTRO_PREWARM_STYLES {
                if let Some(asset) = self.assets.get_hand(style_id) {
                    renderer.ensure_hand_texture(gpu, style_id, asset);
                }
            }
        }

        let muted = !self.prefs.hand_sound;
        if !muted {
            self.audio.warm();
        }

        let now = Instant::now();
        let (sw, sh) = self.logical_screen_size();
        self.intro = Some(IntroShowcase::new(sw, sh, muted, now));
        self.intro_last_frame = now;
        self.intro_last_hud_redraw = now;
        self.intro_hud_last_finished = false;
        self.overlay_occluded = false;
        self.overlay_dirty = true;
        self.toolbar_dirty = true;

        // Create the toolbar window after `self.intro` is initialized so it spawns at the
        // exact Intro HUD dimensions right from frame 0.
        self.ensure_toolbar_window(event_loop);

        // Show fullscreen overlay as click-through so the user's real OS cursor stays free.
        if let Some(ref win) = self.overlay_window {
            #[cfg(not(target_os = "windows"))]
            {
                let _ = win.request_inner_size(LogicalSize::new(
                    screen.frame.width,
                    screen.frame.height,
                ));
                win.set_outer_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
            }
            win.set_visible(true);
            platform::configure_overlay_window(win);
            platform::position_overlay_window(win, screen.frame);
            if platform::is_wayland() {
                win.set_cursor_visible(true);
            }
            win.request_redraw();
        }
        self.overlay_click_through_applied = None;
        self.apply_overlay_click_through(true);

        // Size & show the bottom-center floating Cinema HUD (interactive + focusable for Esc/Space).
        self.update_intro_hud_layout();
        self.toolbar_visible = true;
        self.toolbar_focusable = true;
        if let Some(ref tb) = self.toolbar_window {
            platform::set_toolbar_focusable(&tb.window, true);
            tb.window.set_visible(true);
            platform::configure_toolbar_window(&tb.window);
            #[cfg(target_os = "macos")]
            tb.window.set_outer_position(LogicalPosition::new(
                self.toolbar_rect.x,
                self.toolbar_rect.y,
            ));
            platform::position_toolbar_window(&tb.window, self.toolbar_rect);
            platform::set_window_capture_excluded(&tb.window, false);
            self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
            self.next_toolbar_place_check = None;
            platform::focus_intro_window(&tb.window);
            tb.window.request_redraw();
        }
        self.toolbar_click_through_applied = None;
        self.apply_toolbar_click_through(false);
        while self.input_hook.try_recv().is_some() {}
        if self.input_hook.install() {
            self.input_hook.set_intro_escape_only(true);
        }
        self.arm_hyprland_overlay_sync(false);
        self.raise_toolbar_above_overlay_if_visible();
    }

    fn update_intro_hud_layout(&mut self) {
        let Some(ref intro) = self.intro else { return };
        let snap = intro.hud_snapshot();
        let has_perm = platform::has_input_permission();
        let work = platform::active_work_area(self.current_screen);
        let coord_scale = self.coord_scale();
        let max_w = ((work.width / coord_scale) as f32 - 24.0).max(360.0);
        let [tw, th] = self
            .intro_hud_ui
            .desired_size_for_viewport(&snap, has_perm, max_w);
        let new_rect = compute_toolbar_rect_scaled(work, tw as f64, th as f64, coord_scale);
        let changed = (new_rect.x - self.toolbar_rect.x).abs() > 1.0
            || (new_rect.y - self.toolbar_rect.y).abs() > 1.0
            || (new_rect.width - self.toolbar_rect.width).abs() > 1.0
            || (new_rect.height - self.toolbar_rect.height).abs() > 1.0;
        if changed {
            self.toolbar_rect = new_rect;
            self.toolbar_dirty = true;
            if let Some(ref tb) = self.toolbar_window {
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = tb
                        .window
                        .request_inner_size(LogicalSize::new(new_rect.width, new_rect.height));
                    tb.window
                        .set_outer_position(LogicalPosition::new(new_rect.x, new_rect.y));
                }
                platform::position_toolbar_window(&tb.window, new_rect);
                self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
                self.next_toolbar_place_check = None;
            }
        }
    }

    fn stop_intro(&mut self, mark_seen: bool) {
        if self.intro.take().is_none() {
            return;
        }
        if mark_seen && !self.prefs.intro_seen {
            self.prefs.intro_seen = true;
            self.prefs.save();
        }
        self.intro_hud_ui.interactive_rects.clear();
        self.input_hook.set_intro_escape_only(false);
        while self.input_hook.try_recv().is_some() {}
        self.toolbar_visible = false;
        self.toolbar_focusable = false;
        self.toolbar_repaint_at = None;
        self.toolbar_place_retries = 0;
        self.next_toolbar_place_check = None;
        platform::set_high_res_timer(false);
        self.audio.hint_idle();

        if platform::is_wayland() {
            self.destroy_toolbar_window(false);
            self.destroy_overlay_window();
        } else {
            if let Some(ref win) = self.overlay_window {
                platform::set_overlay_click_through(win, false);
                win.set_visible(false);
                platform::release_hidden_window_input(win);
            }
            if let Some(ref tb) = self.toolbar_window {
                platform::set_toolbar_focusable(&tb.window, false);
                platform::set_toolbar_click_through(&tb.window, true);
                tb.window.set_visible(false);
                platform::release_hidden_window_input(&tb.window);
            }
        }
        self.toolbar_dirty = true;
    }

    fn finish_intro_with_outcome(&mut self, outcome: IntroOutcome, event_loop: &ActiveEventLoop) {
        match outcome {
            IntroOutcome::Dismiss => {
                self.stop_intro(true);
            }
            IntroOutcome::StartPointing => {
                if !self.prefs.tutorial_seen {
                    self.prefs.tutorial_seen = true;
                }
                self.stop_intro(true);
                self.prefs.save();
                self.activate(event_loop);
            }
            IntroOutcome::OpenGuide => {
                self.stop_intro(true);
                self.open_tutorial(event_loop);
            }
        }
    }

    fn play_intro_audio_cue(&self, cue: IntroAudioCue) {
        match cue {
            IntroAudioCue::Tap(choice) => self.audio.play(choice),
            IntroAudioCue::TapPitched {
                choice,
                pitch,
                volume,
            } => self.audio.play_pitched(choice, pitch, volume),
            IntroAudioCue::TuneNote {
                freq_hz,
                duration,
                volume,
            } => self.audio.play_tune_note(freq_hz, duration, volume),
            IntroAudioCue::Typewriter(TypewriterAudioEvent::Key { pitch, volume }) => {
                self.audio.play_typewriter_key(pitch, volume);
            }
            IntroAudioCue::Typewriter(TypewriterAudioEvent::Bell) => {
                self.audio.play_typewriter_bell();
            }
            IntroAudioCue::Typewriter(TypewriterAudioEvent::Zip) => {
                self.audio.play_typewriter_zip();
            }
            IntroAudioCue::SnapChime => {
                self.audio.play_typewriter_key(1.26, 0.62);
            }
        }
    }

    fn tick_intro(&mut self, event_loop: &ActiveEventLoop) -> FramePacing {
        let mut escape_pressed = false;
        while let Some(ev) = self.input_hook.try_recv() {
            if matches!(ev, InputEvent::EscapePressed) {
                escape_pressed = true;
            }
        }
        if escape_pressed
            || self
                .intro
                .as_ref()
                .is_some_and(IntroShowcase::should_auto_close)
        {
            self.finish_intro_with_outcome(IntroOutcome::Dismiss, event_loop);
            return FramePacing {
                request_overlay_redraw: false,
                wait_interval: INACTIVE_INTERVAL,
            };
        }
        let Some(ref intro) = self.intro else {
            return FramePacing {
                request_overlay_redraw: false,
                wait_interval: INACTIVE_INTERVAL,
            };
        };
        let now = Instant::now();
        let finished = intro.is_finished();
        let paused = intro.is_paused();
        if finished != self.intro_hud_last_finished {
            self.intro_hud_last_finished = finished;
            self.update_intro_hud_layout();
            self.toolbar_dirty = true;
        }

        let target_period = self.target_frame_period();
        let is_fifo = self.overlay_renderer.as_ref().is_some_and(|r| r.is_fifo());
        let animating = !paused;
        platform::set_high_res_timer(animating && !self.overlay_occluded);

        let pacing = apply_occlusion_gating(
            compute_frame_pacing_for_period(
                true,
                animating,
                is_fifo,
                self.overlay_dirty,
                platform::is_wayland(),
                self.intro_last_frame.elapsed(),
                target_period,
            ),
            self.overlay_occluded,
        );
        if pacing.request_overlay_redraw {
            if let Some(ref win) = self.overlay_window {
                win.request_redraw();
            }
        }

        // Smoothly repaint the Cinema HUD (~30 Hz while playing for the progress bar, and
        // periodically on finale when waiting for macOS Accessibility permission to be granted).
        let hud_periodic = (!finished
            && !paused
            && self.intro_last_hud_redraw.elapsed() >= Duration::from_millis(33))
            || (finished
                && !platform::has_input_permission()
                && self.intro_last_hud_redraw.elapsed() >= Duration::from_millis(500));
        if self.toolbar_visible && (self.toolbar_dirty || hud_periodic) {
            self.toolbar_dirty = false;
            self.intro_last_hud_redraw = now;
            if let Some(ref tb) = self.toolbar_window {
                tb.window.request_redraw();
            }
        }
        pacing
    }

    fn render_overlay_intro(&mut self) {
        if self.overlay_occluded {
            self.overlay_dirty = false;
            return;
        }
        let phys = self
            .overlay_window
            .as_ref()
            .map(|w| w.inner_size())
            .unwrap_or_default();
        if phys.width == 0 || phys.height == 0 {
            self.overlay_dirty = false;
            return;
        }
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.intro_last_frame)
            .as_secs_f32()
            .clamp(0.0005, 0.05);
        self.intro_last_frame = now;
        self.overlay_dirty = false;

        let scale_factor = self
            .overlay_window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(self.current_screen.scale_factor as f32)
            .clamp(1.0, 4.0);
        let (sw, sh) = (
            (phys.width as f32 / scale_factor).max(1.0),
            (phys.height as f32 / scale_factor).max(1.0),
        );

        let cues = {
            let Some(ref mut intro) = self.intro else {
                return;
            };
            intro.step(dt, sw, sh, now)
        };
        for cue in cues {
            self.play_intro_audio_cue(cue);
        }

        let (Some(ref mut intro), Some(ref gpu), Some(ref mut renderer)) =
            (&mut self.intro, &self.gpu, &mut self.overlay_renderer)
        else {
            return;
        };

        let spot = intro.spotlight_render;
        renderer.set_presentation_visuals(PresentationVisuals {
            spotlight_enabled: spot.visible,
            spotlight_shape: spot.shape,
            spotlight_radius: spot.radius,
            spotlight_half_size: spot.half_size,
            spotlight_feather: spot.feather,
            spotlight_dim_opacity: spot.dim_opacity,
            spotlight_rim_opacity: spot.rim_opacity,
            spotlight_pinned: spot.pinned,
            spotlight_center: spot.center,
            eraser_active: false,
            eraser_radius: 22.0,
            eraser_pos: [intro.cursor.0, intro.cursor.1],
            hovered_stroke_index: None,
            hold_indicator_active: false,
        });

        let style_id = intro.style_id.as_str();
        let effective_style = if style_id == "laser" {
            "laser"
        } else if self.assets.get_hand(style_id).is_some() {
            style_id
        } else {
            "lavender"
        };
        let hand_asset = if effective_style == "laser" {
            None
        } else {
            self.assets.get_hand(effective_style)
        };
        let (lx, ly) = intro.cursor;
        let stops = intro.spotlight.stops();
        let active_stop = intro.spotlight.active_stop_index();
        let presented = if let Some(asset) = hand_asset {
            renderer.ensure_hand_texture(gpu, effective_style, asset);
            let pose = intro.physics.compute_hand_pose(
                lx,
                ly,
                sw,
                sh,
                self.prefs.pointer_size,
                self.prefs.show_shadow,
                false,
                &asset.metrics,
                dt,
            );
            renderer.render(
                gpu,
                (phys.width, phys.height),
                sw,
                sh,
                scale_factor,
                &intro.ink,
                &intro.typewriter,
                &intro.tap_ripples,
                stops,
                active_stop,
                Some((&pose, asset)),
                None,
                false,
            )
        } else {
            let laser = intro
                .physics
                .compute_laser_pose(lx, ly, sw, sh, self.prefs.pointer_size, dt);
            renderer.render(
                gpu,
                (phys.width, phys.height),
                sw,
                sh,
                scale_factor,
                &intro.ink,
                &intro.typewriter,
                &intro.tap_ripples,
                stops,
                active_stop,
                None,
                Some(&laser),
                false,
            )
        };
        if !presented {
            self.overlay_dirty = true;
        }
    }

    fn render_intro_hud(&mut self, event_loop: &ActiveEventLoop) {
        let Some(snap) = self.intro.as_ref().map(IntroShowcase::hud_snapshot) else {
            return;
        };
        let has_perm = platform::has_input_permission();
        let mut actions = Vec::new();
        {
            let (Some(ref gpu), Some(ref mut tb)) = (&self.gpu, &mut self.toolbar_window) else {
                return;
            };
            let prefs = &self.prefs;
            let assets = &mut self.assets;
            let hud = &mut self.intro_hud_ui;
            let _ = tb.render_with_delay(gpu, |ctx| {
                actions = hud.draw(ctx, &snap, prefs, assets, has_perm);
            });
        }
        if self.toolbar_place_retries > 0 {
            let now = Instant::now();
            if self.next_toolbar_place_check.is_none_or(|at| now >= at) {
                if platform::toolbar_window_placed(self.toolbar_rect) {
                    self.toolbar_place_retries = 0;
                    self.next_toolbar_place_check = None;
                    self.raise_toolbar_above_overlay_if_visible();
                } else {
                    self.toolbar_place_retries -= 1;
                    if let Some(ref tb) = self.toolbar_window {
                        platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                    }
                    let next = now.checked_add(PLACE_RETRY_INTERVAL);
                    self.next_toolbar_place_check = next;
                    if let Some(next_at) = next {
                        self.toolbar_repaint_at = Some(match self.toolbar_repaint_at {
                            Some(cur) if cur < next_at => cur,
                            _ => next_at,
                        });
                    }
                }
            } else if let Some(next_at) = self.next_toolbar_place_check {
                self.toolbar_repaint_at = Some(match self.toolbar_repaint_at {
                    Some(cur) if cur < next_at => cur,
                    _ => next_at,
                });
            }
        }

        let (sw, sh) = self.logical_screen_size();
        let now = Instant::now();
        for action in actions {
            match action {
                IntroHudAction::TogglePause => {
                    if let Some(ref mut intro) = self.intro {
                        intro.toggle_pause();
                        self.toolbar_dirty = true;
                        self.overlay_dirty = true;
                    }
                }
                IntroHudAction::ToggleMute => {
                    if let Some(ref mut intro) = self.intro {
                        intro.toggle_mute();
                        self.toolbar_dirty = true;
                    }
                }
                IntroHudAction::SeekChapter(idx) => {
                    if let Some(ref mut intro) = self.intro {
                        intro.seek_to_chapter(idx, sw, sh, now);
                        self.intro_hud_last_finished = false;
                        self.intro_last_frame = now;
                        self.overlay_dirty = true;
                        self.toolbar_dirty = true;
                    }
                    self.update_intro_hud_layout();
                }
                IntroHudAction::Replay => {
                    if let Some(ref mut intro) = self.intro {
                        intro.replay(sw, sh, now);
                        self.intro_hud_last_finished = false;
                        self.intro_last_frame = now;
                        self.overlay_dirty = true;
                        self.toolbar_dirty = true;
                    }
                    self.update_intro_hud_layout();
                }
                IntroHudAction::Skip => {
                    self.finish_intro_with_outcome(IntroOutcome::Dismiss, event_loop);
                    return;
                }
                IntroHudAction::StartPointing => {
                    self.finish_intro_with_outcome(IntroOutcome::StartPointing, event_loop);
                    return;
                }
                IntroHudAction::OpenGuide => {
                    self.finish_intro_with_outcome(IntroOutcome::OpenGuide, event_loop);
                    return;
                }
                IntroHudAction::RequestPermission => {
                    platform::request_input_permission();
                    self.toolbar_dirty = true;
                }
            }
        }
    }

    fn handle_intro_key_event(
        &mut self,
        key_ev: &winit::event::KeyEvent,
        event_loop: &ActiveEventLoop,
    ) {
        use winit::keyboard::{Key, NamedKey};
        let (sw, sh) = self.logical_screen_size();
        let now = Instant::now();
        match &key_ev.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.finish_intro_with_outcome(IntroOutcome::Dismiss, event_loop);
            }
            Key::Named(NamedKey::Space) => {
                let was_finished = self.intro.as_ref().is_some_and(IntroShowcase::is_finished);
                if was_finished {
                    if let Some(ref mut intro) = self.intro {
                        intro.replay(sw, sh, now);
                        self.intro_hud_last_finished = false;
                        self.intro_last_frame = now;
                        self.overlay_dirty = true;
                        self.toolbar_dirty = true;
                    }
                    self.update_intro_hud_layout();
                } else if let Some(ref mut intro) = self.intro {
                    intro.toggle_pause();
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                }
            }
            Key::Named(NamedKey::Enter) => {
                self.finish_intro_with_outcome(IntroOutcome::StartPointing, event_loop);
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(ref mut intro) = self.intro {
                    let next = (intro.chapter_index() + 1).min(INTRO_CHAPTERS.len() - 1);
                    intro.seek_to_chapter(next, sw, sh, now);
                    self.intro_hud_last_finished = false;
                    self.intro_last_frame = now;
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                }
                self.update_intro_hud_layout();
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some(ref mut intro) = self.intro {
                    let prev = intro.chapter_index().saturating_sub(1);
                    intro.seek_to_chapter(prev, sw, sh, now);
                    self.intro_hud_last_finished = false;
                    self.intro_last_frame = now;
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                }
                self.update_intro_hud_layout();
            }
            Key::Character(s) if s.eq_ignore_ascii_case("r") => {
                if let Some(ref mut intro) = self.intro {
                    intro.replay(sw, sh, now);
                    self.intro_hud_last_finished = false;
                    self.intro_last_frame = now;
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                }
                self.update_intro_hud_layout();
            }
            Key::Character(s) if s.eq_ignore_ascii_case("m") => {
                if let Some(ref mut intro) = self.intro {
                    intro.toggle_mute();
                    self.toolbar_dirty = true;
                }
            }
            _ => {}
        }
    }

    fn toggle(&mut self, event_loop: &ActiveEventLoop) {
        if self.intro.is_some() {
            self.finish_intro_with_outcome(IntroOutcome::StartPointing, event_loop);
            return;
        }
        if self.active {
            self.deactivate(false);
        } else {
            self.activate(event_loop);
        }
    }

    fn pick_style(&mut self, id: &str) {
        if let Some(desc) = self.assets.resolve_style(id) {
            self.prefs.selected_style = desc.id;
            self.prefs.save();
            self.sync_ink_color();
            self.overlay_dirty = true;
            self.toolbar_dirty = true;
            self.write_state();
        }
    }

    fn toggle_sound(&mut self) {
        let cur = self.prefs.sound_enabled_for(&self.prefs.selected_style);
        self.set_sound(!cur);
    }

    fn set_click_through(&mut self, on: bool) {
        if !self.active {
            return;
        }
        self.click_through = on;
        self.input_hook.set_click_through(on);
        let interacting = platform::interact_modifier_held(self.prefs.interact_key);
        let desired_ct = resolve_overlay_click_through(on, self.normal_cursor, interacting);
        self.apply_overlay_click_through(desired_ct);
        if let Some(ref win) = self.overlay_window {
            if platform::is_wayland() {
                win.set_cursor_visible(self.normal_cursor || on);
            }
        }
        if on {
            self.release_drag();
            if let Some(ev) = self.typewriter.left_click_commit(Instant::now()) {
                self.play_typewriter_audio(ev);
            }
            self.drain_committed_strips();
            self.input_hook.set_typing_mode(false);
        }
        self.overlay_dirty = true;
        self.toolbar_ui.hint_text = Some(if on {
            "Clicks go through — double-tap Shift to tap again".into()
        } else {
            "Tap mode — clicks don't reach apps underneath".into()
        });
        self.hint_until = Some(Instant::now() + Duration::from_secs(2));
        self.toolbar_reveal_until = Instant::now() + Duration::from_secs(2);
        self.toolbar_dirty = true;
        self.write_state();
    }

    fn release_drag(&mut self) {
        self.physics.release();
        let dragged_strip = self.typewriter.end_drag_strip();
        let start_pt = self.down_point.take();
        self.stroke_last_point = None;
        self.smart_shape_snapped = false;
        let was_erasing = self.erasing_drag;
        self.erasing_drag = false;
        self.last_erase_point = None;
        if dragged_strip {
            self.mark_annotations_dirty();
            return;
        }
        let fade = if self.hold_mode {
            0.0
        } else {
            self.prefs.fade_seconds
        };
        if let Some(stroke) = self.ink.end_and_clone(fade) {
            self.undo_history.push(HistoryAction::AddStroke(stroke));
            self.mark_annotations_dirty();
        } else if !was_erasing && self.prefs.tap_ripples {
            if let Some(pt) = start_pt.filter(|p| p.is_finite()) {
                self.tap_ripples
                    .push(TapRipple::new(pt.x, pt.y, self.ink.color, Instant::now()));
                if self.tap_ripples.len() > 16 {
                    self.tap_ripples.remove(0);
                }
                self.overlay_dirty = true;
            }
        }
    }

    fn reposition_for_screen(&mut self, screen: ScreenInfo) {
        if screen == self.current_screen {
            return;
        }
        let prev_key = screen_key(self.current_screen.frame);
        let next_key = screen_key(screen.frame);
        self.release_drag();
        self.drain_committed_strips();

        let preserve = self.should_preserve_annotations();
        let mut canvas = CanvasStores {
            ink: &mut self.ink,
            typewriter: &mut self.typewriter,
            spotlight: &mut self.spotlight,
            undo_history: &mut self.undo_history,
        };
        swap_monitor_state(
            prev_key,
            next_key,
            preserve,
            &mut self.screen_boards,
            &mut self.screen_histories,
            &mut canvas,
            Instant::now(),
        );

        self.current_screen = screen;
        self.physics.notify_screen_changed();
        self.spotlight.notify_screen_changed();
        self.tap_ripples.clear();
        self.hovered_stroke_index = None;
        self.last_pass_through = None;

        if let Some(ref win) = self.overlay_window {
            #[cfg(not(target_os = "windows"))]
            {
                let _ = win.request_inner_size(LogicalSize::new(
                    screen.frame.width,
                    screen.frame.height,
                ));
                win.set_outer_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
            }
            platform::position_overlay_window(win, screen.frame);
        }
        self.arm_hyprland_overlay_sync(false);
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.refresh_target_frame_period();
        self.update_toolbar_layout();
        self.raise_toolbar_above_overlay_if_visible();
    }

    fn handle_command(&mut self, cmd: Command, event_loop: &ActiveEventLoop) {
        match cmd {
            Command::On => self.activate(event_loop),
            Command::Off => self.deactivate(false),
            Command::Toggle => self.toggle(event_loop),
            Command::Clear => {
                self.clear_all_annotations();
            }
            Command::Style(id) => {
                self.pick_style(&id);
                self.activate(event_loop);
            }
            Command::SoundOn => self.set_sound(true),
            Command::SoundOff => self.set_sound(false),
            Command::SoundToggle => self.toggle_sound(),
            Command::Hold(opt) => {
                let next = opt.unwrap_or(!self.hold_mode);
                self.set_hold_mode(next);
            }
            Command::Spotlight(opt) => {
                let next = opt.unwrap_or(!self.spotlight.enabled);
                self.set_spotlight(next);
            }
            Command::SpotlightShape(opt) => {
                let next = opt.unwrap_or_else(|| self.spotlight.shape.next());
                self.set_spotlight_shape(next);
            }
            Command::SpotlightPin(opt) => {
                let next = opt.unwrap_or(!self.spotlight.pinned);
                self.set_spotlight_pinned(next);
            }
            Command::AddStop(caption) => {
                self.activate(event_loop);
                self.add_focus_stop(caption);
            }
            Command::NextStop => {
                self.activate(event_loop);
                self.next_focus_stop();
            }
            Command::PrevStop => {
                self.activate(event_loop);
                self.prev_focus_stop();
            }
            Command::ClearStops => self.clear_focus_stops(),
            Command::ExportPng(path) => self.export_png(path, event_loop),
            Command::Eraser(opt) => {
                let next = opt.unwrap_or(!self.eraser_active);
                self.set_eraser(next);
            }
            Command::ClickThrough(opt) => {
                let next = opt.unwrap_or(!self.click_through);
                self.set_click_through(next);
            }
            Command::Undo => self.perform_undo(),
            Command::Redo => self.perform_redo(),
            Command::SaveBoard(name) => self.save_board(name),
            Command::LoadBoard(name) => {
                self.activate(event_loop);
                self.load_board(&name);
            }
            Command::DeleteBoard(name) => self.delete_board(&name),
            Command::Settings => self.open_settings(event_loop),
            Command::Intro => self.start_intro(event_loop),
            Command::Type(text) => {
                self.activate(event_loop);
                self.typewriter.enqueue_text(&text, Instant::now());
                self.overlay_dirty = true;
            }
        }
    }

    fn play_typewriter_audio(&self, ev: TypewriterAudioEvent) {
        if !self.prefs.sound_enabled_for(&self.prefs.selected_style) {
            return;
        }
        match ev {
            TypewriterAudioEvent::Key { pitch, volume } => {
                self.audio.play_typewriter_key(pitch, volume);
            }
            TypewriterAudioEvent::Bell => self.audio.play_typewriter_bell(),
            TypewriterAudioEvent::Zip => self.audio.play_typewriter_zip(),
        }
    }

    fn process_input_events(&mut self) {
        while let Some(ev) = self.input_hook.try_recv() {
            self.still_since = Instant::now();
            match ev {
                InputEvent::MouseDown { x, y } => {
                    let action = resolve_mouse_down(self.click_through, self.eraser_active);
                    if action == MouseDownAction::Ignore {
                        continue;
                    }
                    if self.ink.is_drawing()
                        || self.down_point.is_some()
                        || self.erasing_drag
                        || self.typewriter.is_dragging_strip()
                    {
                        self.release_drag();
                    }
                    if let Some(ev) = self.typewriter.left_click_commit(Instant::now()) {
                        self.play_typewriter_audio(ev);
                    }
                    self.physics.press();
                    if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
                        self.audio.play(self.prefs.tap_sound);
                    }
                    self.toolbar_ui.hint_text = None;
                    self.overlay_dirty = true;
                    let (lx, ly) = self.screen_local_logical(x, y);
                    match action {
                        MouseDownAction::StartEraser => {
                            self.erasing_drag = true;
                            self.last_erase_point = None;
                            if self.erase_at(lx, ly) {
                                self.show_toast("Erased");
                            }
                        }
                        MouseDownAction::StartDraw => {
                            let (sw, sh) = self.logical_screen_size();
                            if platform::arrow_modifier_held()
                                && self.typewriter.begin_drag_strip_at(lx, ly, sw, sh)
                            {
                                self.down_point = None;
                                self.overlay_dirty = true;
                            } else {
                                self.down_point = Some(Point::new(lx, ly));
                                self.stroke_last_moved = Instant::now();
                                self.stroke_last_point = Some(Point::new(lx, ly));
                                self.smart_shape_snapped = false;
                            }
                        }
                        MouseDownAction::Ignore => {}
                    }
                }
                InputEvent::Scroll { delta_y, shift } => {
                    if self.click_through {
                        continue;
                    }
                    if self.eraser_active {
                        let next = (self.prefs.eraser_radius + delta_y * 0.45)
                            .clamp(ERASER_RADIUS_MIN, ERASER_RADIUS_MAX);
                        self.prefs.eraser_radius = next;
                        self.prefs.save();
                        self.overlay_dirty = true;
                        self.show_toast(format!("Eraser size: {:.0} px", next));
                    } else if self.spotlight.enabled {
                        if shift {
                            let next_dim = self.spotlight.adjust_dim_by(delta_y * 0.005);
                            self.prefs.spotlight_dim_opacity = next_dim;
                            self.prefs.save();
                            self.overlay_dirty = true;
                            self.show_toast(format!("Spotlight dim: {:.0}%", next_dim * 100.0));
                        } else {
                            let next_r = self.spotlight.adjust_radius_by(delta_y * 2.5);
                            self.prefs.spotlight_radius = next_r;
                            self.prefs.save();
                            self.overlay_dirty = true;
                            self.show_toast(format!("Spotlight size: {:.0} px", next_r));
                        }
                    }
                }
                InputEvent::RightClick { x, y } => {
                    if self.click_through {
                        continue;
                    }
                    if self.ink.is_drawing()
                        || self.down_point.is_some()
                        || self.erasing_drag
                        || self.typewriter.is_dragging_strip()
                    {
                        self.release_drag();
                    }
                    let now = Instant::now();
                    let (lx, ly) = self.screen_local_logical(x, y);
                    let (sw, sh) = self.logical_screen_size();
                    self.physics.micro_tap();
                    if let Some(snap) = self.typewriter.dismiss_strip_at(lx, ly, sw, sh, now) {
                        self.undo_history
                            .push(HistoryAction::RemoveStrip(SavedStrip::from(&snap)));
                        self.play_typewriter_audio(TypewriterAudioEvent::Zip);
                        self.mark_annotations_dirty();
                        self.show_toast("Removed label");
                    } else if let Some(idx) = self.ink.hit_test(Point::new(lx, ly), 14.0) {
                        if let Some(stroke) = self.ink.remove_stroke(idx) {
                            self.undo_history
                                .push(HistoryAction::RemoveStroke { index: idx, stroke });
                            self.hovered_stroke_index = None;
                            self.play_typewriter_audio(TypewriterAudioEvent::Zip);
                            self.mark_annotations_dirty();
                            self.show_toast("Erased stroke");
                        }
                    } else {
                        let ev = self
                            .typewriter
                            .right_click_at(lx, ly, sw, sh, self.ink.color, now);
                        self.play_typewriter_audio(ev);
                        self.toolbar_ui.hint_text = None;
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::MouseDragged { x, y } => {
                    if self.click_through {
                        continue;
                    }
                    let (lx, ly) = self.screen_local_logical(x, y);
                    if self.typewriter.is_dragging_strip() {
                        let (sw, sh) = self.logical_screen_size();
                        self.typewriter.drag_strip_to(lx, ly, sw, sh);
                        self.overlay_dirty = true;
                    } else if self.eraser_active && self.erasing_drag {
                        let _ = self.erase_at(lx, ly);
                    } else if let Some(start) = self.down_point {
                        self.update_stroke_drag(start, Point::new(lx, ly));
                    }
                }
                InputEvent::MouseUp => {
                    self.release_drag();
                }
                InputEvent::InteractDown => {
                    self.physics.press();
                    self.overlay_dirty = true;
                }
                InputEvent::InteractUp => {
                    self.physics.release();
                    self.overlay_dirty = true;
                }
                InputEvent::ArrowModifier(held) => {
                    if self.ink.is_drawing() {
                        self.ink.set_arrow(held);
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::InteractModifier(down) => {
                    if let Some(ref win) = self.overlay_window {
                        platform::set_overlay_click_through(
                            win,
                            self.click_through || self.normal_cursor || down,
                        );
                    }
                }
                InputEvent::ToggleClickThrough => {
                    if self.prefs.double_shift_click_through {
                        self.set_click_through(!self.click_through);
                    }
                }
                InputEvent::EscapePressed => {
                    let now = Instant::now();
                    let has_dismissable = self
                        .typewriter
                        .strips()
                        .iter()
                        .any(|s| matches!(s.phase, StripPhase::Holding | StripPhase::Pinned));
                    match resolve_escape_action(
                        self.any_toolbar_tray_open(),
                        self.typewriter.has_typing_strip(),
                        has_dismissable,
                    ) {
                        EscapeAction::CloseTrays => {
                            self.toolbar_ui.close_trays();
                            self.toolbar_dirty = true;
                            #[cfg(target_os = "linux")]
                            if platform::is_wayland() && platform::hyprland::is_hyprland() {
                                platform::hyprland::focus_window("tappy-overlay");
                                self.raise_toolbar_above_overlay_if_visible();
                            }
                        }
                        EscapeAction::CancelTyping => {
                            if self.typewriter.cancel_typing() {
                                self.play_typewriter_audio(TypewriterAudioEvent::Zip);
                                self.overlay_dirty = true;
                            }
                        }
                        EscapeAction::DismissActiveStrips => {
                            if self.typewriter.dismiss_all_active(now) {
                                self.play_typewriter_audio(TypewriterAudioEvent::Zip);
                                self.overlay_dirty = true;
                            }
                        }
                        EscapeAction::DeactivateOverlay => {
                            self.deactivate(true);
                        }
                    }
                }
                InputEvent::KeyChar(ch) => {
                    let now = Instant::now();
                    let (lx, ly) = self.screen_local_logical(self.last_cursor.0, self.last_cursor.1);
                    let (sw, _) = self.logical_screen_size();
                    let evs = self
                        .typewriter
                        .type_char(ch, lx, ly, sw, self.ink.color, now);
                    for ev in evs {
                        self.play_typewriter_audio(ev);
                    }
                    self.physics.micro_tap();
                    self.toolbar_ui.hint_text = None;
                    self.overlay_dirty = true;
                }
                InputEvent::KeyBackspace => {
                    if let Some(ev) = self.typewriter.backspace(Instant::now()) {
                        self.play_typewriter_audio(ev);
                        self.physics.micro_tap();
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::KeyEnter => {
                    if let Some(ev) = self.typewriter.commit_line(Instant::now()) {
                        self.play_typewriter_audio(ev);
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::KeyPin => {
                    if let Some(ev) = self.typewriter.pin_current(Instant::now()) {
                        self.play_typewriter_audio(ev);
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::KeySelectAll => {
                    if self.typewriter.select_all(Instant::now()) {
                        self.overlay_dirty = true;
                    }
                }
                InputEvent::Undo => self.perform_undo(),
                InputEvent::Redo => self.perform_redo(),
                InputEvent::SaveBoard => self.save_board(None),
                InputEvent::ClearAll => self.clear_all_annotations(),
                InputEvent::ToggleSpotlight => self.set_spotlight(!self.spotlight.enabled),
                InputEvent::ToggleHighlighter => self.set_highlighter(!self.highlighter_mode),
                InputEvent::ToggleHold => self.set_hold_mode(!self.hold_mode),
                InputEvent::ToggleEraser => self.set_eraser(!self.eraser_active),
                InputEvent::PinSpotlight => self.set_spotlight_pinned(!self.spotlight.pinned),
                InputEvent::CycleSpotlightShape => {
                    let next = self.spotlight.shape.next();
                    self.set_spotlight_shape(next);
                }
                InputEvent::AddFocusStop => self.add_focus_stop(None),
                InputEvent::NextFocusStop => self.next_focus_stop(),
                InputEvent::PrevFocusStop => self.prev_focus_stop(),
                InputEvent::PickPinnedStyle(idx) => {
                    if let Some(id) = self.prefs.pinned_styles.get(idx).cloned() {
                        self.pick_style(&id);
                    }
                }
                InputEvent::PenWidthStep(dir) => {
                    let delta = if dir >= 0 { 0.2 } else { -0.2 };
                    let next = self.prefs.pen_width_scale + delta;
                    self.set_pen_width_scale(next);
                }
            }
        }
        self.drain_committed_strips();
    }

    fn handle_sleep_wake(&mut self, now: Instant) {
        self.release_drag();
        self.last_frame = now;
        self.last_active_tick = now;
        self.still_since = now;
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        #[cfg(target_os = "linux")]
        {
            self.wayland_input.reset_on_focus_loss();
            platform::update_wayland_modifiers(false, false, false, false);
        }
        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);
        let screen = platform::active_screen_for_cursor(cx, cy);
        if screen != self.current_screen {
            self.reposition_for_screen(screen);
        } else {
            self.refresh_target_frame_period();
            self.update_toolbar_layout();
        }
    }

    fn tick_active(&mut self, event_loop: &ActiveEventLoop) -> FramePacing {
        let now = Instant::now();
        if detect_sleep_wake_gap(self.last_active_tick, now) {
            self.handle_sleep_wake(now);
        } else {
            self.last_active_tick = now;
        }
        #[cfg(target_os = "linux")]
        self.tick_hyprland_overlay_sync(now);
        self.input_hook
            .set_typing_mode(self.typewriter.has_typing_strip());
        self.process_input_events();
        self.input_hook
            .set_typing_mode(self.typewriter.has_typing_strip());

        let prev_ripples = self.tap_ripples.len();
        self.tap_ripples.retain(|r| !r.is_expired(now));
        if self.tap_ripples.len() != prev_ripples {
            self.overlay_dirty = true;
        }

        self.input_hook
            .set_scroll_capture(self.spotlight.enabled || self.eraser_active);
        self.input_hook
            .set_tab_capture(!self.spotlight.stops().is_empty());

        let prev_stroke_count = self.ink.strokes.len();
        self.ink.prune(now);
        if self.ink.strokes.len() != prev_stroke_count {
            self.overlay_dirty = true;
            self.toolbar_dirty = true;
        }

        if let Some(until) = self.hint_until {
            if now >= until {
                self.hint_until = None;
                self.toolbar_ui.hint_text = None;
                self.toolbar_dirty = true;
            }
        }

        let (cx, cy) = platform::cursor_position();
        if (cx - self.last_cursor.0).abs() > 0.25 || (cy - self.last_cursor.1).abs() > 0.25 {
            self.last_cursor = (cx, cy);
            self.still_since = now;
            self.overlay_dirty = true;
        }

        // Extend active ink stroke from the live cursor position each tick (matching TinyHand),
        // so drawing stays smooth even if OS drag events arrive unevenly.
        let (lx, ly) = self.screen_local_logical(cx, cy);
        if self.typewriter.is_dragging_strip() {
            let (sw, sh) = self.logical_screen_size();
            self.typewriter.drag_strip_to(lx, ly, sw, sh);
            self.overlay_dirty = true;
        } else if self.eraser_active {
            if self.erasing_drag {
                let _ = self.erase_at(lx, ly);
            }
            let next_hover = self
                .ink
                .hit_test(Point::new(lx, ly), self.eraser_radius());
            if next_hover != self.hovered_stroke_index {
                self.hovered_stroke_index = next_hover;
                self.overlay_dirty = true;
            }
        } else {
            if self.hovered_stroke_index.take().is_some() {
                self.overlay_dirty = true;
            }
            if let Some(start) = self.down_point {
                self.update_stroke_drag(start, Point::new(lx, ly));
            }
        }

        // Re-query OS screen metrics whenever the cursor leaves the current screen, or
        // periodically on Windows so live DPI/resolution/taskbar changes take effect immediately.
        let periodic_screen_check = cfg!(target_os = "windows")
            && self.last_screen_check.elapsed() >= Duration::from_millis(500);
        if !self.current_screen.frame.contains(cx, cy) || periodic_screen_check {
            self.last_screen_check = now;
            let screen = platform::active_screen_for_cursor(cx, cy);
            if screen != self.current_screen {
                self.reposition_for_screen(screen);
            } else if periodic_screen_check {
                self.refresh_target_frame_period();
                self.update_toolbar_layout();
            }
        }

        // Debounced autosave so annotations survive crashes without hammering disk while drawing.
        if should_flush_autosave(
            self.should_preserve_annotations(),
            self.autosave_dirty_since,
            self.ink.is_drawing(),
            now,
        ) {
            self.flush_autosave_now();
        }

        // Update floating toolbar reveal & pass-through rects (only recompute layout when dirty).
        if self.toolbar_dirty {
            self.update_toolbar_layout();
        }
        let over_system_bar = platform::is_in_system_bar(cx, cy);
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let cs = self.coord_scale();
        let interactive_rects = self.toolbar_interactive_screen_rects();
        // Tight auto-reveal trigger zone: small bottom-center strip when hidden (`16px` sides,
        // `22px` above, `24px` below), with modest hysteresis (`20px`/`28px`/`24px`) while visible.
        let (pad_x, pad_top, pad_bottom) = if self.toolbar_visible {
            (20.0 * cs, 28.0 * cs, 24.0 * cs)
        } else {
            (16.0 * cs, 22.0 * cs, 24.0 * cs)
        };
        let near_toolbar = !over_system_bar
            && interactive_rects.iter().any(|r| {
                Rect::new(
                    r.x - pad_x,
                    r.y - pad_top,
                    r.width + pad_x * 2.0,
                    r.height + pad_top + pad_bottom,
                )
                .contains(cx, cy)
            });
        let any_tray_open = self.any_toolbar_tray_open();
        if near_toolbar && self.prefs.show_toolbar && !self.ink.is_drawing() {
            let linger = now + Duration::from_millis(650);
            if linger > self.toolbar_reveal_until {
                self.toolbar_reveal_until = linger;
            }
        }
        let should_show_toolbar = needs_perm
            || (self.prefs.show_toolbar
                && !self.ink.is_drawing()
                && (near_toolbar || now < self.toolbar_reveal_until || any_tray_open));

        if should_show_toolbar != self.toolbar_visible {
            self.toolbar_visible = should_show_toolbar;
            self.toolbar_dirty = true;
            if platform::is_wayland() {
                if should_show_toolbar {
                    self.ensure_toolbar_window(event_loop);
                    if let Some(ref tb) = self.toolbar_window {
                        tb.window.set_visible(true);
                        platform::configure_toolbar_window(&tb.window);
                        platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                        self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
                        self.next_toolbar_place_check = None;
                        platform::set_window_capture_excluded(
                            &tb.window,
                            self.prefs.hide_toolbar_from_capture,
                        );
                        tb.window.request_redraw();
                    }
                    self.toolbar_click_through_applied = None;
                } else {
                    self.destroy_toolbar_window(true);
                }
            } else if let Some(ref tb) = self.toolbar_window {
                if !should_show_toolbar {
                    platform::set_toolbar_click_through(&tb.window, true);
                    self.toolbar_click_through_applied = Some(true);
                }
                tb.window.set_visible(should_show_toolbar);
                if !should_show_toolbar {
                    platform::release_hidden_window_input(&tb.window);
                }
                if should_show_toolbar {
                    platform::configure_toolbar_window(&tb.window);
                    self.toolbar_click_through_applied = None;
                    platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                    self.toolbar_place_retries = TOOLBAR_PLACE_RETRIES;
                    self.next_toolbar_place_check = None;
                    platform::set_window_capture_excluded(
                        &tb.window,
                        self.prefs.hide_toolbar_from_capture,
                    );
                }
            }
        }

        let pass_rects = if self.toolbar_visible {
            interactive_rects.clone()
        } else {
            Vec::new()
        };
        let next_pt = (self.toolbar_visible, pass_rects.clone());
        if self.last_pass_through.as_ref() != Some(&next_pt) {
            self.last_pass_through = Some(next_pt);
            self.input_hook.set_pass_through_rects(pass_rects);
        }
        let want_toolbar_focus = self.toolbar_visible && self.toolbar_ui.boards_tray_open;
        self.input_hook.set_keys_pass_through(want_toolbar_focus);
        if want_toolbar_focus != self.toolbar_focusable {
            self.toolbar_focusable = want_toolbar_focus;
            if let Some(ref tb) = self.toolbar_window {
                platform::set_toolbar_focusable(&tb.window, want_toolbar_focus);
            }
        }

        let interacting = platform::interact_modifier_held(self.prefs.interact_key);
        let over_toolbar = self.toolbar_visible
            && interactive_rects.iter().any(|r| r.contains(cx, cy));
        if over_toolbar && !self.was_over_toolbar {
            self.raise_toolbar_above_overlay_if_visible();
        }
        self.was_over_toolbar = over_toolbar;
        // Keep transparent corners/margins/toast area of the toolbar click-through on Windows and
        // Wayland so clicks only hit the dark pill / open tray.
        self.apply_toolbar_click_through(!over_toolbar && !want_toolbar_focus);
        let want_normal = !self.ink.is_drawing()
            && (over_toolbar
                || over_system_bar
                || (!self.prefs.interact_keeps_hand && (interacting || self.click_through)));
        if want_normal != self.normal_cursor {
            self.normal_cursor = want_normal;
            self.overlay_dirty = true;
            if want_normal {
                platform::show_cursor();
            } else {
                platform::hide_cursor();
            }
            if let Some(ref win) = self.overlay_window {
                if platform::is_wayland() {
                    win.set_cursor_visible(want_normal || self.click_through);
                    // Request a redraw so the updated Wayland cursor visibility commits immediately.
                    win.request_redraw();
                }
            }
        } else if !self.normal_cursor
            && self.last_cursor_reassert.elapsed() >= Duration::from_millis(250)
        {
            self.last_cursor_reassert = now;
            platform::reassert_cursor_hidden();
        }
        // Always sync overlay click-through independently of `want_normal` so `interact_keeps_hand`
        // properly toggles and restores Wayland input pass-through when holding/releasing Alt/etc.
        let desired_overlay_ct =
            resolve_overlay_click_through(self.click_through, self.normal_cursor, interacting);
        self.apply_overlay_click_through(desired_overlay_ct);

        let busy = self.is_busy(now);
        // Only hold Windows 1ms high-res timer while actively animating and visible (never when
        // settled idle or fully occluded).
        platform::set_high_res_timer(self.active && busy && !self.overlay_occluded);
        // When transitioning from busy -> idle, ensure one final settled frame is painted.
        if self.was_busy && !busy {
            self.overlay_dirty = true;
        }
        self.was_busy = busy;

        let is_fifo = self
            .overlay_renderer
            .as_ref()
            .is_some_and(|r| r.is_fifo());
        let target_period = self.target_frame_period();
        let mut pacing = apply_occlusion_gating(
            compute_frame_pacing_for_period(
                self.active,
                busy,
                is_fifo,
                self.overlay_dirty,
                platform::is_wayland(),
                self.last_frame.elapsed(),
                target_period,
            ),
            self.overlay_occluded,
        );
        if !busy {
            pacing.wait_interval =
                clamp_wait_for_deadline(pacing.wait_interval, self.ink.next_fade_deadline(now), now);
        }
        if let Some(at) = self.toolbar_repaint_at {
            if now >= at {
                self.toolbar_repaint_at = None;
                if self.toolbar_visible {
                    self.toolbar_dirty = true;
                }
            } else if self.toolbar_visible {
                pacing.wait_interval =
                    clamp_wait_for_deadline(pacing.wait_interval, Some(at), now);
            }
        }
        #[cfg(target_os = "linux")]
        if self.overlay_place_retries > 0 || self.overlay_needs_focus {
            pacing.wait_interval =
                clamp_wait_for_deadline(pacing.wait_interval, self.next_overlay_place_check, now);
        }
        if pacing.request_overlay_redraw {
            if let Some(ref win) = self.overlay_window {
                win.request_redraw();
            }
        }
        // Only redraw the toolbar when its state changed (or mouse events arrive in it),
        // so it never contends with the overlay's VSync cadence.
        if self.toolbar_visible && self.toolbar_dirty {
            self.toolbar_dirty = false;
            if let Some(ref tb) = self.toolbar_window {
                tb.window.request_redraw();
            }
        }
        pacing
    }

    fn is_busy(&self, now: Instant) -> bool {
        self.still_since.elapsed() < Duration::from_millis(500)
            || self.physics.is_settling()
            || self.spotlight.is_animating()
            || !self.tap_ripples.is_empty()
            || self.ink.is_drawing()
            || self.ink.is_actively_fading(now)
            || self.typewriter.is_animating()
    }

    fn render_overlay(&mut self) {
        if self.overlay_occluded {
            self.overlay_dirty = false;
            return;
        }
        let phys = self
            .overlay_window
            .as_ref()
            .map(|w| w.inner_size())
            .unwrap_or_default();
        if phys.width == 0 || phys.height == 0 {
            // Minimized / zero-sized surface: avoid advancing animations or spinning dirty retries;
            // `WindowEvent::Resized` will mark `overlay_dirty` on restore.
            self.overlay_dirty = false;
            return;
        }

        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_frame)
            .as_secs_f32()
            .clamp(0.0005, 0.05);
        self.last_frame = now;
        self.overlay_dirty = false;

        // Sample the freshest cursor position right before rendering to minimize lag & jitter,
        // and keep `still_since` fresh if movement occurred between `tick_active` and paint.
        let (cx, cy) = platform::cursor_position();
        if (cx - self.last_cursor.0).abs() > 0.25 || (cy - self.last_cursor.1).abs() > 0.25 {
            self.last_cursor = (cx, cy);
            self.still_since = now;
        }

        let (lx, ly) = self.screen_local_logical(cx, cy);
        let scale_factor = self
            .overlay_window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(self.current_screen.scale_factor as f32)
            .clamp(1.0, 4.0);
        let (sw, sh) = (
            (phys.width as f32 / scale_factor).max(1.0),
            (phys.height as f32 / scale_factor).max(1.0),
        );

        let (tw_audio, auto_typed) = self.typewriter.update_frame(TypewriterFrame {
            now,
            dt,
            cursor_x: lx,
            cursor_y: ly,
            screen_w: sw,
            screen_h: sh,
            accent_color: self.ink.color,
        });
        if auto_typed {
            self.physics.micro_tap();
        }
        for ev in tw_audio {
            self.play_typewriter_audio(ev);
        }
        self.drain_committed_strips();

        let spot = self.spotlight.step(lx, ly, dt);
        let eraser_r = self.eraser_radius();

        let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.overlay_renderer) else {
            return;
        };

        renderer.set_presentation_visuals(PresentationVisuals {
            spotlight_enabled: spot.visible,
            spotlight_shape: spot.shape,
            spotlight_radius: spot.radius,
            spotlight_half_size: spot.half_size,
            spotlight_feather: spot.feather,
            spotlight_dim_opacity: spot.dim_opacity,
            spotlight_rim_opacity: spot.rim_opacity,
            spotlight_pinned: spot.pinned,
            spotlight_center: spot.center,
            eraser_active: self.eraser_active,
            eraser_radius: eraser_r,
            eraser_pos: [lx, ly],
            hovered_stroke_index: self.hovered_stroke_index,
            hold_indicator_active: self.hold_mode,
        });

        // If a custom hand PNG was deleted externally, fall back gracefully to "lavender"
        // so the user never gets an invisible pointer.
        let effective_style: &str = if self.prefs.selected_style == "laser" {
            "laser"
        } else if self.assets.get_hand(&self.prefs.selected_style).is_some() {
            self.prefs.selected_style.as_str()
        } else {
            "lavender"
        };
        let hand_asset = if effective_style == "laser" {
            None
        } else {
            self.assets.get_hand(effective_style)
        };
        let stops = self.spotlight.stops();
        let active_stop = self.spotlight.active_stop_index();
        let presented = if let Some(asset) = hand_asset {
            renderer.ensure_hand_texture(gpu, effective_style, asset);
            let pose = self.physics.compute_hand_pose(
                lx,
                ly,
                sw,
                sh,
                self.prefs.pointer_size,
                self.prefs.show_shadow,
                self.prefs.opposite_side_stick,
                &asset.metrics,
                dt,
            );
            renderer.render(
                gpu,
                (phys.width, phys.height),
                sw,
                sh,
                scale_factor,
                &self.ink,
                &self.typewriter,
                &self.tap_ripples,
                stops,
                active_stop,
                Some((&pose, asset)),
                None,
                self.normal_cursor,
            )
        } else {
            let laser = self
                .physics
                .compute_laser_pose(lx, ly, sw, sh, self.prefs.pointer_size, dt);
            renderer.render(
                gpu,
                (phys.width, phys.height),
                sw,
                sh,
                scale_factor,
                &self.ink,
                &self.typewriter,
                &self.tap_ripples,
                stops,
                active_stop,
                None,
                Some(&laser),
                self.normal_cursor,
            )
        };
        if !presented {
            // Re-mark dirty so skipped frames (e.g. UAC / Win+L / RDP surface recovery) retry
            // immediately even when the pointer is stationary.
            self.overlay_dirty = true;
        } else {
            #[cfg(target_os = "linux")]
            if self.overlay_place_retries > 0 || self.overlay_needs_focus {
                self.tick_hyprland_overlay_sync(Instant::now());
            }
        }
    }

    fn render_toolbar(&mut self, event_loop: &ActiveEventLoop) {
        let tb_state = self.toolbar_state();
        let prev_trays = (
            self.toolbar_ui.ink_tray_open,
            self.toolbar_ui.stage_tray_open,
            self.toolbar_ui.boards_tray_open,
            self.toolbar_ui.phrases_tray_open,
        );
        let (Some(ref gpu), Some(ref mut tb)) = (&self.gpu, &mut self.toolbar_window) else {
            return;
        };
        let mut actions = Vec::new();
        let prefs = &self.prefs;
        let assets = &mut self.assets;
        let ui = &mut self.toolbar_ui;
        let repaint_delay = tb.render_with_delay(gpu, |ctx| {
            actions = ui.draw(ctx, prefs, assets, &tb_state);
        });
        let min_delay = self.target_frame_period();
        match repaint_delay {
            Some(d) => {
                self.toolbar_repaint_at = Instant::now().checked_add(d.max(min_delay));
            }
            None => {
                self.toolbar_repaint_at = None;
            }
        }
        if self.toolbar_place_retries > 0 {
            let now = Instant::now();
            if self.next_toolbar_place_check.is_none_or(|at| now >= at) {
                if platform::toolbar_window_placed(self.toolbar_rect) {
                    self.toolbar_place_retries = 0;
                    self.next_toolbar_place_check = None;
                    self.raise_toolbar_above_overlay_if_visible();
                } else {
                    self.toolbar_place_retries -= 1;
                    if let Some(ref tb) = self.toolbar_window {
                        platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                    }
                    let next = now.checked_add(PLACE_RETRY_INTERVAL);
                    self.next_toolbar_place_check = next;
                    if let Some(next_at) = next {
                        self.toolbar_repaint_at = Some(match self.toolbar_repaint_at {
                            Some(cur) if cur < next_at => cur,
                            _ => next_at,
                        });
                    }
                }
            } else if let Some(next_at) = self.next_toolbar_place_check {
                self.toolbar_repaint_at = Some(match self.toolbar_repaint_at {
                    Some(cur) if cur < next_at => cur,
                    _ => next_at,
                });
            }
        }
        let next_trays = (
            self.toolbar_ui.ink_tray_open,
            self.toolbar_ui.stage_tray_open,
            self.toolbar_ui.boards_tray_open,
            self.toolbar_ui.phrases_tray_open,
        );
        if next_trays != prev_trays {
            self.update_toolbar_layout();
            self.toolbar_dirty = true;
        }

        let had_actions = !actions.is_empty();
        for action in actions {
            match action {
                ToolbarAction::PickStyle(id) => self.pick_style(&id),
                ToolbarAction::SetInkChoice(choice) => {
                    self.prefs.ink_choice = choice;
                    self.prefs.save();
                    self.sync_ink_color();
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                }
                ToolbarAction::ToggleSound => self.toggle_sound(),
                ToolbarAction::ToggleHold => self.set_hold_mode(!self.hold_mode),
                ToolbarAction::ToggleEraser => self.set_eraser(!self.eraser_active),
                ToolbarAction::ToggleSpotlight => self.set_spotlight(!self.spotlight.enabled),
                ToolbarAction::SetSpotlightShape(shape) => self.set_spotlight_shape(shape),
                ToolbarAction::ToggleSpotlightPin => {
                    self.set_spotlight_pinned(!self.spotlight.pinned)
                }
                ToolbarAction::AdjustSpotlightRadius(delta) => {
                    self.adjust_spotlight_radius(delta)
                }
                ToolbarAction::AddFocusStop => self.add_focus_stop(None),
                ToolbarAction::NextFocusStop => self.next_focus_stop(),
                ToolbarAction::PrevFocusStop => self.prev_focus_stop(),
                ToolbarAction::JumpToFocusStop(idx) => self.jump_to_focus_stop(idx),
                ToolbarAction::ClearFocusStops => self.clear_focus_stops(),
                ToolbarAction::SetPenWidthScale(s) => self.set_pen_width_scale(s),
                ToolbarAction::SetTypewriterScale(s) => self.set_typewriter_scale(s),
                ToolbarAction::ExportPng => {
                    // Defer modal Save File dialog out of `RedrawRequested` / `WM_PAINT` so Win32
                    // never pumps a re-entrant modal message loop while rendering.
                    self.pending_export_png = true;
                }
                ToolbarAction::ToggleHighlighter => self.set_highlighter(!self.highlighter_mode),
                ToolbarAction::Undo => self.perform_undo(),
                ToolbarAction::Redo => self.perform_redo(),
                ToolbarAction::ClearAll => self.clear_all_annotations(),
                ToolbarAction::SaveBoard(name) => self.save_board(Some(name)),
                ToolbarAction::LoadBoard(name) => self.load_board(&name),
                ToolbarAction::DeleteBoard(name) => self.delete_board(&name),
                ToolbarAction::StampPhrase(phrase) => self.stamp_phrase(&phrase),
                ToolbarAction::OpenSettings => self.open_settings(event_loop),
                ToolbarAction::RequestPermission => {
                    self.deactivate(false);
                    platform::request_input_permission();
                }
                ToolbarAction::Exit => self.deactivate(true),
            }
        }
        // After clicking a toolbar button on Hyprland (unless editing a board name or exporting),
        // return keyboard focus to the overlay so typing, shortcuts, and Esc work seamlessly,
        // while immediately re-raising the toolbar above it so subsequent toolbar clicks still work.
        #[cfg(target_os = "linux")]
        if had_actions
            && self.active
            && !self.toolbar_ui.boards_tray_open
            && !self.pending_export_png
            && platform::is_wayland()
            && platform::hyprland::is_hyprland()
        {
            platform::hyprland::focus_window("tappy-overlay");
            self.raise_toolbar_above_overlay_if_visible();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = had_actions;
    }

    #[cfg(target_os = "linux")]
    fn handle_wayland_overlay_event(&mut self, event: &WindowEvent) {
        use winit::event::{ElementState, MouseButton};

        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .overlay_window
                    .as_ref()
                    .map(|w| w.scale_factor())
                    .unwrap_or(self.current_screen.scale_factor);
                let lp = position.to_logical::<f64>(scale);
                let gx = self.current_screen.frame.x + lp.x;
                let gy = self.current_screen.frame.y + lp.y;
                platform::update_wayland_cursor(gx, gy);
                self.last_cursor = (gx, gy);
                self.still_since = Instant::now();
                if self.wayland_input.left_down && !self.click_through {
                    self.input_hook
                        .push_event(InputEvent::MouseDragged { x: gx, y: gy });
                }
            }
            WindowEvent::Focused(true) => {
                self.raise_toolbar_above_overlay_if_visible();
            }
            WindowEvent::Focused(false) => {
                self.wayland_input.reset_on_focus_loss();
                platform::update_wayland_modifiers(false, false, false, false);
                self.release_drag();
                let desired_ct =
                    resolve_overlay_click_through(self.click_through, self.normal_cursor, false);
                self.apply_overlay_click_through(desired_ct);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (gx, gy) = self.last_cursor;
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        self.raise_toolbar_above_overlay_if_visible();
                        self.wayland_input.double_shift.interrupt();
                        self.wayland_input.left_down = true;
                        if !self.click_through {
                            self.input_hook
                                .push_event(InputEvent::MouseDown { x: gx, y: gy });
                        } else {
                            self.input_hook.push_event(InputEvent::InteractDown);
                        }
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        self.wayland_input.left_down = false;
                        if !self.click_through {
                            self.input_hook.push_event(InputEvent::MouseUp);
                        } else {
                            self.input_hook.push_event(InputEvent::InteractUp);
                        }
                    }
                    (MouseButton::Right, ElementState::Pressed) => {
                        self.raise_toolbar_above_overlay_if_visible();
                        self.wayland_input.double_shift.interrupt();
                        if !self.click_through {
                            self.input_hook
                                .push_event(InputEvent::RightClick { x: gx, y: gy });
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                let st = mods.state();
                self.wayland_input.modifiers = st;
                let ctrl = st.control_key();
                let alt = st.alt_key();
                let meta = st.super_key();
                let shift = st.shift_key();
                platform::update_wayland_modifiers(ctrl, alt, meta, shift);
                self.input_hook.push_event(InputEvent::ArrowModifier(ctrl));

                // Double-tap Shift toggles click-through mode using the shared detector
                // (rejects held Shift > 300ms, chorded modifiers, and interrupted sequences).
                if self.prefs.double_shift_click_through && !self.typewriter.has_typing_strip() {
                    if self.wayland_input.double_shift.on_shift_change(
                        shift,
                        ctrl || alt || meta,
                        Instant::now(),
                    ) {
                        self.input_hook.push_event(InputEvent::ToggleClickThrough);
                    }
                } else {
                    self.wayland_input.double_shift.reset();
                }

                // Hold Interact key temporarily passes clicks through on Wayland.
                if !self.click_through {
                    let interact = platform::interact_modifier_held(self.prefs.interact_key);
                    let desired_ct =
                        resolve_overlay_click_through(false, self.normal_cursor, interact);
                    self.apply_overlay_click_through(desired_ct);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                use winit::event::MouseScrollDelta;
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 10.0,
                    MouseScrollDelta::PixelDelta(pos) => (pos.y as f32).clamp(-60.0, 60.0),
                };
                if dy.abs() > 0.01 && !self.click_through {
                    let shift = self.wayland_input.modifiers.shift_key();
                    self.input_hook
                        .push_event(InputEvent::Scroll { delta_y: dy, shift });
                }
            }
            WindowEvent::KeyboardInput {
                event: key_ev,
                is_synthetic: false,
                ..
            } if key_ev.state == ElementState::Pressed => {
                self.wayland_input.double_shift.interrupt();
                let ctrl = self.wayland_input.modifiers.control_key();
                let alt = self.wayland_input.modifiers.alt_key();
                let meta = self.wayland_input.modifiers.super_key();
                let shift = self.wayland_input.modifiers.shift_key();

                let has_typing = self.typewriter.has_typing_strip();
                let has_stops = !self.spotlight.stops().is_empty();
                if let Some(ev) = wayland_key_to_input_event(
                    &key_ev.logical_key,
                    ctrl,
                    alt,
                    meta,
                    shift,
                    has_typing,
                    has_stops,
                ) {
                    self.input_hook.push_event(ev);
                } else if !ctrl && !alt && !meta {
                    if let Some(ref txt) = key_ev.text {
                        for ch in txt.chars() {
                            if !ch.is_control() {
                                self.input_hook.push_event(InputEvent::KeyChar(ch));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn render_settings(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(ref gpu), Some(ref mut sw)) = (&self.gpu, &mut self.settings_window) else {
            return;
        };
        let has_perm = platform::has_input_permission();
        let mut actions = Vec::new();
        let prefs = &mut self.prefs;
        let assets = &mut self.assets;
        let ui = &mut self.settings_ui;
        let repaint_delay = sw.render_with_delay(gpu, |ctx| {
            actions = ui.draw(ctx, prefs, assets, has_perm);
        });
        match repaint_delay {
            Some(d) if d.is_zero() => {
                sw.window.request_redraw();
                self.settings_repaint_at = None;
            }
            Some(d) => {
                self.settings_repaint_at = Instant::now().checked_add(d);
            }
            None => {
                self.settings_repaint_at = None;
            }
        }

        for action in actions {
            match action {
                SettingsAction::PreferencesChanged => {
                    self.sync_from_preferences();
                }
                SettingsAction::PreviewSound(choice) => {
                    self.audio.play(choice);
                }
                SettingsAction::SelectStyle(id) => {
                    self.pick_style(&id);
                }
                SettingsAction::BrowseCustomHand { name } => {
                    // Defer modal file picker out of `RedrawRequested` / `egui::Context::run`.
                    self.pending_import_hand_name = Some(name);
                }
                SettingsAction::ImportCustomHand { path, name } => {
                    self.import_custom_hand_from_path(&path, name);
                }
                SettingsAction::RemoveCustomHand(id) => {
                    self.assets.remove_custom_hand(&id);
                    self.assets.invalidate_cache(&id);
                    if let Some(ref mut r) = self.overlay_renderer {
                        r.evict_hand_texture(&id);
                    }
                    self.toolbar_ui.thumbs.invalidate(&id);
                    self.settings_ui.thumbs.invalidate(&id);
                    let valid_ids: Vec<String> = self
                        .assets
                        .all_styles()
                        .into_iter()
                        .map(|s| s.id)
                        .collect();
                    self.toolbar_ui.thumbs.retain_styles(&valid_ids);
                    self.settings_ui.thumbs.retain_styles(&valid_ids);
                    self.prefs.pinned_styles.retain(|p| p != &id);
                    if self.prefs.selected_style == id {
                        self.prefs.selected_style = "lavender".into();
                    }
                    self.prefs.sanitize();
                    self.prefs.save();
                    self.sync_ink_color();
                    self.overlay_dirty = true;
                    self.toolbar_dirty = true;
                    self.write_state();
                }
                SettingsAction::RequestPermission => {
                    platform::request_input_permission();
                }
                SettingsAction::MarkTutorialSeen => {
                    if !self.prefs.tutorial_seen {
                        self.prefs.tutorial_seen = true;
                        self.prefs.save();
                    }
                }
                SettingsAction::StartPointing => {
                    if !self.prefs.tutorial_seen {
                        self.prefs.tutorial_seen = true;
                        self.prefs.save();
                    }
                    self.close_settings_window();
                    self.activate(event_loop);
                }
                SettingsAction::PlayIntro => {
                    self.start_intro(event_loop);
                }
                SettingsAction::ResetAll => {
                    self.prefs.reset();
                    self.sync_from_preferences();
                }
            }
        }
    }
}

impl ApplicationHandler for TappyApp {
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // Release any active drag/press, stop high-res timers, and flush pending autosave
        // before OS suspension so sleep/wake never leaves stuck buttons or lost boards.
        self.release_drag();
        self.physics.reset();
        platform::set_high_res_timer(false);
        #[cfg(target_os = "linux")]
        {
            self.wayland_input.reset_on_focus_loss();
            platform::update_wayland_modifiers(false, false, false, false);
        }
        if self.autosave_dirty_since.is_some() {
            self.flush_autosave_now();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let first_resume = !self.has_resumed;
        self.has_resumed = true;
        if first_resume {
            platform::prepare_for_windows();
            platform::set_dock_icon_visible(self.prefs.show_dock_icon);
            self.applied_dock_icon_visible = Some(self.prefs.show_dock_icon);
        }
        if self.tray.is_none() {
            match TrayController::new(&self.prefs) {
                Ok(t) => self.tray = Some(t),
                Err(e) => log::warn!("Tray icon unavailable: {e}"),
            }
        }
        if self.hotkeys.is_none() {
            match HotKeyController::new(&self.prefs) {
                Ok(hk) => {
                    let warnings = hk.registration_warnings();
                    if !warnings.is_empty() {
                        let joined = warnings.join(" • ");
                        log::warn!("Hotkey registration warning: {joined}");
                        self.settings_ui.hotkey_warning = Some(joined);
                    } else {
                        self.settings_ui.hotkey_warning = None;
                    }
                    self.hotkeys = Some(hk);
                    self.sync_hook_global_hotkeys();
                }
                Err(e) => log::warn!("Global hotkeys unavailable: {e}"),
            }
        }
        // On Wayland, never create an invisible fullscreen overlay at startup: `set_visible(false)`
        // is a no-op and would leave a mapped client in Hyprland before the user activates Tappy.
        if !platform::is_wayland() {
            self.ensure_overlay_window(event_loop);
        }
        self.write_state();

        if !first_resume && self.active {
            self.handle_sleep_wake(Instant::now());
        } else if let Some(cmd) = self.startup_command.take() {
            self.handle_command(cmd, event_loop);
        } else if first_resume && !self.prefs.intro_seen {
            self.start_intro(event_loop);
        } else if first_resume && !self.prefs.tutorial_seen {
            self.open_tutorial(event_loop);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self
            .overlay_window
            .as_ref()
            .is_some_and(|w| w.id() == id)
        {
            match event {
                WindowEvent::Resized(size) => {
                    if let (Some(ref gpu), Some(ref mut r)) = (&self.gpu, &mut self.overlay_renderer) {
                        r.resize(gpu, size.width, size.height);
                        self.overlay_dirty = true;
                    }
                }
                WindowEvent::ScaleFactorChanged {
                    scale_factor,
                    mut inner_size_writer,
                } => {
                    #[cfg(target_os = "windows")]
                    {
                        let (cx, cy) = platform::cursor_position();
                        let mut screen = platform::active_screen_for_cursor(cx, cy);
                        screen.scale_factor = scale_factor.clamp(1.0, 4.0);
                        self.current_screen = screen;
                        let target_w = (screen.frame.width.round() as u32).max(1);
                        let target_h = (screen.frame.height.round() as u32).max(1);
                        let _ = inner_size_writer
                            .request_inner_size(PhysicalSize::new(target_w, target_h));
                        if let (Some(ref win), Some(ref gpu), Some(ref mut r)) = (
                            &self.overlay_window,
                            &self.gpu,
                            &mut self.overlay_renderer,
                        ) {
                            platform::position_overlay_window(win, screen.frame);
                            r.resize(gpu, target_w, target_h);
                            self.overlay_dirty = true;
                            win.request_redraw();
                        }
                        self.toolbar_dirty = true;
                        self.windows_resnap_needed = true;
                        self.refresh_target_frame_period();
                        self.update_toolbar_layout();
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = &mut inner_size_writer;
                        if scale_factor.is_finite() && scale_factor > 0.0 {
                            self.current_screen.scale_factor = scale_factor.clamp(1.0, 4.0);
                        }
                        if let (Some(ref win), Some(ref gpu), Some(ref mut r)) = (
                            &self.overlay_window,
                            &self.gpu,
                            &mut self.overlay_renderer,
                        ) {
                            let phys = win.inner_size();
                            r.resize(gpu, phys.width, phys.height);
                            self.overlay_dirty = true;
                            if self.active {
                                win.request_redraw();
                            }
                        }
                        self.toolbar_dirty = true;
                        self.refresh_target_frame_period();
                        self.update_toolbar_layout();
                    }
                }
                // Compositor close (e.g. Hyprland Super+W) hides the overlay like the
                // toolbar's Exit button instead of being ignored.
                WindowEvent::CloseRequested => {
                    if self.intro.is_some() {
                        self.finish_intro_with_outcome(IntroOutcome::Dismiss, event_loop);
                    } else if self.active {
                        self.deactivate(true);
                    }
                }
                WindowEvent::Occluded(occluded) => {
                    self.overlay_occluded = occluded;
                    if !occluded && (self.active || self.intro.is_some()) {
                        self.overlay_dirty = true;
                        if let Some(ref win) = self.overlay_window {
                            win.request_redraw();
                        }
                    }
                }
                WindowEvent::RedrawRequested if self.intro.is_some() => {
                    self.render_overlay_intro();
                }
                WindowEvent::RedrawRequested if self.active => {
                    self.render_overlay();
                }
                #[cfg(target_os = "linux")]
                other if self.active && platform::is_wayland() => {
                    self.handle_wayland_overlay_event(&other);
                }
                _ => {}
            }
            return;
        }

        if self
            .toolbar_window
            .as_ref()
            .is_some_and(|w| w.window.id() == id)
        {
            if let Some(ref mut tb) = self.toolbar_window {
                tb.on_window_event(&event);
            }
            match event {
                WindowEvent::Resized(size) => {
                    if let (Some(ref gpu), Some(ref mut tb)) = (&self.gpu, &mut self.toolbar_window) {
                        tb.resize(gpu, size.width, size.height);
                    }
                }
                WindowEvent::ScaleFactorChanged {
                    scale_factor,
                    mut inner_size_writer,
                } => {
                    #[cfg(target_os = "windows")]
                    {
                        let sf = scale_factor.clamp(1.0, 4.0);
                        let tb_state = self.toolbar_state();
                        let work = platform::active_work_area(self.current_screen);
                        let max_tb_w = ((work.width / sf) as f32 - 16.0).max(320.0);
                        let [tw, th] = self
                            .toolbar_ui
                            .desired_size_for_viewport(&self.prefs, &tb_state, max_tb_w);
                        let target = compute_toolbar_rect_scaled(work, tw as f64, th as f64, sf);
                        let _ = inner_size_writer.request_inner_size(PhysicalSize::new(
                            (target.width.round() as u32).max(1),
                            (target.height.round() as u32).max(1),
                        ));
                        self.toolbar_rect = target;
                        self.windows_resnap_needed = true;
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        let _ = (scale_factor, &mut inner_size_writer);
                    }
                    self.toolbar_dirty = true;
                    if self.intro.is_some() {
                        self.update_intro_hud_layout();
                    } else {
                        self.update_toolbar_layout();
                    }
                    if let Some(ref tb) = self.toolbar_window {
                        tb.window.request_redraw();
                    }
                }
                WindowEvent::CloseRequested => {
                    if self.intro.is_some() {
                        self.finish_intro_with_outcome(IntroOutcome::Dismiss, event_loop);
                    } else if self.active {
                        self.deactivate(true);
                    }
                }
                WindowEvent::KeyboardInput {
                    event: key_ev,
                    is_synthetic: false,
                    ..
                } if self.intro.is_some()
                    && key_ev.state == winit::event::ElementState::Pressed =>
                {
                    self.handle_intro_key_event(&key_ev, event_loop);
                }
                WindowEvent::KeyboardInput {
                    event: key_ev,
                    is_synthetic: false,
                    ..
                } if self.active
                    && key_ev.state == winit::event::ElementState::Pressed
                    && key_ev.logical_key
                        == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape) =>
                {
                    // Ensure pressing Esc after clicking a toolbar button or while a tray is open
                    // always runs the escape cascade (close tray -> cancel typing -> deactivate).
                    self.input_hook.push_event(InputEvent::EscapePressed);
                }
                #[cfg(target_os = "linux")]
                WindowEvent::CursorMoved { position, .. }
                    if self.active && platform::is_wayland() =>
                {
                    let scale = self
                        .toolbar_window
                        .as_ref()
                        .map(|tb| tb.window.scale_factor())
                        .unwrap_or(self.current_screen.scale_factor);
                    let lp = position.to_logical::<f64>(scale);
                    let gx = self.toolbar_rect.x + lp.x;
                    let gy = self.toolbar_rect.y + lp.y;
                    platform::update_wayland_cursor(gx, gy);
                    self.last_cursor = (gx, gy);
                    self.still_since = Instant::now();
                }
                WindowEvent::RedrawRequested if self.intro.is_some() && self.toolbar_visible => {
                    self.render_intro_hud(event_loop);
                }
                WindowEvent::RedrawRequested if self.active && self.toolbar_visible => {
                    self.render_toolbar(event_loop);
                }
                _ => {}
            }
            return;
        }

        if self
            .settings_window
            .as_ref()
            .is_some_and(|w| w.window.id() == id)
        {
            if let Some(ref mut sw) = self.settings_window {
                sw.on_window_event(&event);
            }
            match event {
                WindowEvent::CloseRequested => {
                    if !self.prefs.tutorial_seen {
                        self.prefs.tutorial_seen = true;
                        self.prefs.save();
                    }
                    self.close_settings_window();
                }
                WindowEvent::Resized(size) => {
                    if let (Some(ref gpu), Some(ref mut sw)) = (&self.gpu, &mut self.settings_window)
                    {
                        sw.resize(gpu, size.width, size.height);
                    }
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if self.settings_visible {
                        if let Some(ref sw) = self.settings_window {
                            sw.window.request_redraw();
                        }
                    }
                }
                WindowEvent::RedrawRequested if self.settings_visible => {
                    self.render_settings(event_loop);
                }
                _ => {}
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Poll tray actions.
        if let Some(ref tray) = self.tray {
            let actions = tray.poll_actions();
            for a in actions {
                match a {
                    TrayAction::Toggle => self.toggle(event_loop),
                    TrayAction::ClearInk => self.clear_all_annotations(),
                    TrayAction::ToggleSound => self.toggle_sound(),
                    TrayAction::ToggleHold => self.set_hold_mode(!self.hold_mode),
                    TrayAction::ToggleEraser => self.set_eraser(!self.eraser_active),
                    TrayAction::ToggleClickThrough => self.set_click_through(!self.click_through),
                    TrayAction::ToggleSpotlight => self.set_spotlight(!self.spotlight.enabled),
                    TrayAction::ToggleSpotlightPin => {
                        self.set_spotlight_pinned(!self.spotlight.pinned)
                    }
                    TrayAction::SetSpotlightShape(shape) => self.set_spotlight_shape(shape),
                    TrayAction::AddFocusStop => {
                        self.activate(event_loop);
                        self.add_focus_stop(None);
                    }
                    TrayAction::NextFocusStop => {
                        self.activate(event_loop);
                        self.next_focus_stop();
                    }
                    TrayAction::PrevFocusStop => {
                        self.activate(event_loop);
                        self.prev_focus_stop();
                    }
                    TrayAction::ClearFocusStops => self.clear_focus_stops(),
                    TrayAction::Undo => self.perform_undo(),
                    TrayAction::Redo => self.perform_redo(),
                    TrayAction::SaveBoard => self.save_board(None),
                    TrayAction::ExportPng => {
                        self.pending_export_png = true;
                    }
                    TrayAction::PlayIntro => self.start_intro(event_loop),
                    TrayAction::OpenTutorial => self.open_tutorial(event_loop),
                    TrayAction::OpenSettings => self.open_settings(event_loop),
                    TrayAction::Quit => {
                        self.stop_intro(false);
                        self.deactivate(true);
                        self.last_automation_state = None;
                        Automation::remove_state();
                        event_loop.exit();
                        return;
                    }
                }
            }
        }

        // Poll global hotkeys.
        if let Some(ref hk) = self.hotkeys {
            let actions = hk.poll_actions();
            for a in actions {
                match a {
                    HotKeyAction::Toggle => self.toggle(event_loop),
                    HotKeyAction::ClearInk => self.clear_all_annotations(),
                }
            }
        }

        // Run deferred OS file dialogs safely outside `WindowEvent::RedrawRequested` / `WM_PAINT`.
        if self.pending_export_png {
            self.pending_export_png = false;
            self.export_png(None, event_loop);
        }
        if let Some(name) = self.pending_import_hand_name.take() {
            let mut dialog = rfd::FileDialog::new().add_filter("Images", &["png", "webp"]);
            if let Some(dir) = default_export_dir() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(ref sw) = self.settings_window {
                dialog = dialog.set_parent(&sw.window);
            }
            if let Some(path) = dialog.pick_file() {
                self.import_custom_hand_from_path(&path, name);
                if let Some(ref sw) = self.settings_window {
                    sw.window.request_redraw();
                }
            }
        }

        // Re-snap Windows overlay & toolbar strictly AFTER `WM_DPICHANGED` finishes so winit's
        // post-callback `SetWindowPos` can never leave a mis-positioned origin or inverted Z-order.
        if self.windows_resnap_needed {
            self.windows_resnap_needed = false;
            if let Some(ref win) = self.overlay_window {
                platform::position_overlay_window(win, self.current_screen.frame);
                win.request_redraw();
            }
            if self.toolbar_visible {
                self.update_toolbar_layout();
                if let Some(ref tb) = self.toolbar_window {
                    platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                    tb.window.request_redraw();
                }
            }
        }

        // Recover gracefully if Windows GPU TDR / driver update / dock unplug triggered device loss.
        // Retries every 500ms if `GpuContext::new_for_window` fails transiently while the driver resets.
        if self.gpu.as_ref().is_some_and(GpuContext::is_device_lost) {
            self.gpu_recovery_needed = true;
            self.next_gpu_retry_at = None;
            self.overlay_renderer = None;
            self.toolbar_window = None;
            self.settings_window = None;
            self.toolbar_ui.thumbs.clear();
            self.intro_hud_ui.thumbs.clear();
            self.settings_ui.thumbs.clear();
            self.intro = None;
            self.toolbar_repaint_at = None;
            self.settings_repaint_at = None;
            self.gpu = None;
            self.toolbar_visible = false;
            self.settings_visible = false;
        }
        if self.gpu_recovery_needed
            && self
                .next_gpu_retry_at
                .is_none_or(|retry_at| Instant::now() >= retry_at)
        {
            log::warn!("Attempting GPU context recovery after device loss");
            if let Some(win) = self.overlay_window.clone() {
                let phys = win.inner_size();
                match GpuContext::new_for_window(win.clone()) {
                    Ok((gpu, surface)) => {
                        let sf = win.scale_factor() as f32;
                        let renderer =
                            OverlayRenderer::new(&gpu, surface, phys.width, phys.height, sf);
                        self.gpu = Some(gpu);
                        self.overlay_renderer = Some(renderer);
                        self.gpu_recovery_needed = false;
                        self.next_gpu_retry_at = None;
                        self.overlay_dirty = true;
                        if self.active && (!platform::is_wayland() || self.toolbar_visible) {
                            self.ensure_toolbar_window(event_loop);
                        }
                        log::info!("GPU context recovered successfully");
                    }
                    Err(e) => {
                        log::warn!("GPU context recovery failed ({e}); will retry in 500ms");
                        self.next_gpu_retry_at = Some(Instant::now() + Duration::from_millis(500));
                    }
                }
            } else {
                self.gpu_recovery_needed = false;
                self.next_gpu_retry_at = None;
            }
        }

        // Poll cross-platform CLI/IPC command queue (draining up to 16 commands per tick so
        // multi-command scripts/Stream Deck macros run immediately without 80ms per-command lag).
        if self.last_ipc_poll.elapsed() >= Duration::from_millis(25) {
            self.last_ipc_poll = Instant::now();
            for _ in 0..16 {
                let Some(cmd) = Automation::poll_command() else {
                    break;
                };
                self.handle_command(cmd, event_loop);
            }
        }

        let mut pacing = if self.intro.is_some() {
            let mut p = self.tick_intro(event_loop);
            // Keep global Esc polling crisp even while intro is paused or on its finale card.
            if self.intro.is_some() {
                p.wait_interval = p.wait_interval.min(Duration::from_millis(25));
            }
            p
        } else if self.active {
            self.tick_active(event_loop)
        } else {
            if self.autosave_dirty_since.is_some() {
                self.flush_autosave_now();
            }
            compute_frame_pacing(
                false,
                false,
                false,
                false,
                platform::is_wayland(),
                self.last_frame.elapsed(),
            )
        };
        if self.settings_visible {
            if let Some(at) = self.settings_repaint_at {
                let now = Instant::now();
                if now >= at {
                    self.settings_repaint_at = None;
                    if let Some(ref sw) = self.settings_window {
                        sw.window.request_redraw();
                    }
                } else {
                    pacing.wait_interval =
                        clamp_wait_for_deadline(pacing.wait_interval, Some(at), now);
                }
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + pacing.wait_interval));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.stop_intro(false);
        self.deactivate(true);
        self.close_settings_window();
        self.destroy_toolbar_window(false);
        self.destroy_overlay_window();
        // Drop wgpu Device/Instance (including EGL/Wayland display handles) before `event_loop`
        // closes `wl_display` when `run_app` returns, avoiding a Wayland shutdown SIGSEGV.
        self.gpu = None;
        self.last_automation_state = None;
        Automation::remove_state();
    }
}

impl Drop for TappyApp {
    fn drop(&mut self) {
        self.input_hook.set_active(false);
        self.input_hook.set_intro_escape_only(false);
        self.input_hook.set_click_through(false);
        self.input_hook.set_typing_mode(false);
        self.input_hook.set_pass_through_rects(Vec::new());
        self.input_hook.set_keys_pass_through(false);
        if self.autosave_dirty_since.is_some() {
            self.flush_autosave_now();
        }
        platform::show_cursor();
        Automation::remove_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pen_stroke_width_scales_and_handles_invalid_heights() {
        assert!((pen_stroke_width(1080.0) - (1080.0_f32 * 0.0055)).abs() < 1e-4);
        assert_eq!(pen_stroke_width(200.0), 3.0);
        assert!((pen_stroke_width(0.0) - (900.0_f32 * 0.0055)).abs() < 1e-4);
        assert!((pen_stroke_width(-500.0) - (900.0_f32 * 0.0055)).abs() < 1e-4);
        assert!((pen_stroke_width(f64::NAN) - (900.0_f32 * 0.0055)).abs() < 1e-4);
    }

    #[test]
    fn next_board_name_respects_requested_and_avoids_collisions() {
        let existing = vec!["Board 1".to_string(), "board 2".to_string(), "Demo".to_string()];
        assert_eq!(next_board_name(Some("  Architecture  ".into()), &existing), "Architecture");
        assert_eq!(next_board_name(Some("   ".into()), &existing), "Board 4");
        assert_eq!(next_board_name(None, &existing), "Board 4");

        // When "Board 2" already exists and len == 1, should skip to "Board 3".
        let single = vec!["Board 2".to_string()];
        assert_eq!(next_board_name(None, &single), "Board 3");
    }

    #[test]
    fn autosave_debounce_waits_until_idle_and_elapsed() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(500);
        let t2 = t0 + AUTOSAVE_DEBOUNCE;

        assert!(!should_flush_autosave(false, Some(t0), false, t2));
        assert!(!should_flush_autosave(true, None, false, t2));
        assert!(!should_flush_autosave(true, Some(t0), true, t2));
        assert!(!should_flush_autosave(true, Some(t0), false, t1));
        assert!(should_flush_autosave(true, Some(t0), false, t2));
    }

    #[test]
    fn frame_pacing_avoids_idle_gpu_work_and_cpu_spin() {
        // Inactive: never requests overlay redraw, calm wait interval.
        let hidden = compute_frame_pacing(false, false, true, true, false, Duration::from_secs(1));
        assert!(!hidden.request_overlay_redraw);
        assert_eq!(hidden.wait_interval, INACTIVE_INTERVAL);

        let hidden_wl =
            compute_frame_pacing(false, false, true, true, true, Duration::from_secs(1));
        assert!(!hidden_wl.request_overlay_redraw);
        assert_eq!(hidden_wl.wait_interval, INACTIVE_WAYLAND_INTERVAL);

        // Active + idle + clean: 0 GPU redraws!
        let idle_clean =
            compute_frame_pacing(true, false, true, false, false, Duration::from_secs(1));
        assert!(!idle_clean.request_overlay_redraw);
        assert_eq!(idle_clean.wait_interval, ACTIVE_IDLE_INTERVAL);

        // Active + idle + dirty: requests one redraw to paint the state change.
        let idle_dirty =
            compute_frame_pacing(true, false, true, true, false, Duration::from_millis(1));
        assert!(idle_dirty.request_overlay_redraw);
        assert_eq!(idle_dirty.wait_interval, ACTIVE_IDLE_INTERVAL);

        // Active + busy + FIFO: macOS/Linux pace natively via swapchain; Windows paces via
        // `target_period` and waits only for the remaining slice so input events never slip a frame.
        let busy_fifo =
            compute_frame_pacing(true, true, true, false, false, Duration::from_millis(1));
        #[cfg(target_os = "windows")]
        {
            assert!(!busy_fifo.request_overlay_redraw);
            assert_eq!(
                busy_fifo.wait_interval,
                BUSY_MAILBOX_INTERVAL - Duration::from_millis(1)
            );
            let busy_fifo_due =
                compute_frame_pacing(true, true, true, false, false, Duration::from_millis(9));
            assert!(busy_fifo_due.request_overlay_redraw);
            assert_eq!(busy_fifo_due.wait_interval, BUSY_MAILBOX_INTERVAL);
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert!(busy_fifo.request_overlay_redraw);
            assert_eq!(busy_fifo.wait_interval, BUSY_MAILBOX_INTERVAL);
        }

        // Active + busy + Mailbox: gates redraw to target rate and aligns remaining wait slice.
        let busy_mb_early =
            compute_frame_pacing(true, true, false, false, false, Duration::from_millis(2));
        assert!(!busy_mb_early.request_overlay_redraw);
        assert_eq!(
            busy_mb_early.wait_interval,
            BUSY_MAILBOX_INTERVAL - Duration::from_millis(2)
        );
        let busy_mb_due =
            compute_frame_pacing(true, true, false, false, false, Duration::from_millis(9));
        assert!(busy_mb_due.request_overlay_redraw);
        assert_eq!(busy_mb_due.wait_interval, BUSY_MAILBOX_INTERVAL);
    }

    #[test]
    fn escape_cascade_priority_orders_trays_typing_strips_then_deactivate() {
        assert_eq!(
            resolve_escape_action(true, true, true),
            EscapeAction::CloseTrays
        );
        assert_eq!(
            resolve_escape_action(false, true, true),
            EscapeAction::CancelTyping
        );
        assert_eq!(
            resolve_escape_action(false, false, true),
            EscapeAction::DismissActiveStrips
        );
        assert_eq!(
            resolve_escape_action(false, false, false),
            EscapeAction::DeactivateOverlay
        );
    }

    #[test]
    fn mouse_down_and_drag_start_state_transitions() {
        assert_eq!(resolve_mouse_down(true, false), MouseDownAction::Ignore);
        assert_eq!(resolve_mouse_down(true, true), MouseDownAction::Ignore);
        assert_eq!(resolve_mouse_down(false, true), MouseDownAction::StartEraser);
        assert_eq!(resolve_mouse_down(false, false), MouseDownAction::StartDraw);

        let origin = Point::new(100.0, 100.0);
        assert!(!should_drag_start(origin, Point::new(102.0, 102.0), false));
        assert!(should_drag_start(origin, Point::new(105.0, 100.0), false));
        assert!(!should_drag_start(origin, Point::new(150.0, 100.0), true));
    }

    #[test]
    fn toolbar_rect_clamps_inside_narrow_and_portrait_screens() {
        // Standard landscape display: centered horizontally with 24px bottom gap.
        let wide = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let r_wide = compute_toolbar_rect(wide, 640.0, 56.0);
        assert!((r_wide.x - 640.0).abs() < 1e-6);
        assert!((r_wide.y - (1080.0 - 56.0 - 24.0)).abs() < 1e-6);
        assert_eq!(r_wide.width, 640.0);
        assert_eq!(r_wide.height, 56.0);

        // Narrow portrait display on secondary monitor with non-zero offset:
        // toolbar width clamps inside screen with 8px side margins.
        let portrait = Rect::new(1920.0, 100.0, 480.0, 800.0);
        let r_narrow = compute_toolbar_rect(portrait, 700.0, 56.0);
        assert_eq!(r_narrow.width, 464.0);
        assert_eq!(r_narrow.x, 1928.0);
        assert!(r_narrow.x + r_narrow.width <= portrait.x + portrait.width - 8.0 + 1e-6);
        assert!(r_narrow.y >= portrait.y + 8.0);
        assert!(r_narrow.y + r_narrow.height <= portrait.y + portrait.height);

        // Windows 200% HiDPI 4K display (physical work area 3840x2080, scale 2.0):
        // logical 640x56 toolbar scales to 1280x112 physical px centered with 48px bottom gap.
        let hidpi = Rect::new(0.0, 0.0, 3840.0, 2080.0);
        let r_hidpi = compute_toolbar_rect_scaled(hidpi, 640.0, 56.0, 2.0);
        assert_eq!(r_hidpi.width, 1280.0);
        assert_eq!(r_hidpi.height, 112.0);
        assert!((r_hidpi.x - 1280.0).abs() < 1e-6);
        assert!((r_hidpi.y - (2080.0 - 112.0 - 48.0)).abs() < 1e-6);
    }

    #[test]
    fn swept_eraser_segment_removes_thin_stroke_between_samples() {
        let mut ink = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        ink.begin(Point::new(100.0, 0.0), 4.0);
        ink.extend(Point::new(100.0, 200.0));
        ink.end(0.0);

        // Fast sweep jumping across x=100 from x=20 to x=180; point hit at endpoints misses,
        // but swept segment erasure catches the stroke cleanly.
        assert!(ink.erase_near_indexed(Point::new(20.0, 100.0), TappyApp::ERASER_RADIUS).is_empty());
        assert!(ink.erase_near_indexed(Point::new(180.0, 100.0), TappyApp::ERASER_RADIUS).is_empty());
        let swept = ink.erase_along_segment_indexed(
            Point::new(20.0, 100.0),
            Point::new(180.0, 100.0),
            TappyApp::ERASER_RADIUS,
        );
        assert_eq!(swept.len(), 1);
        assert!(ink.strokes.is_empty());
    }

    #[test]
    fn clamp_wait_for_deadline_wakes_promptly_without_spinning() {
        let now = Instant::now();
        let base = Duration::from_millis(80);

        // No deadline leaves base wait untouched.
        assert_eq!(clamp_wait_for_deadline(base, None, now), base);

        // Far-future deadline leaves base wait untouched.
        assert_eq!(
            clamp_wait_for_deadline(base, Some(now + Duration::from_secs(2)), now),
            base
        );

        // Near-future deadline shortens wait to match exact remaining duration.
        assert_eq!(
            clamp_wait_for_deadline(base, Some(now + Duration::from_millis(12)), now),
            Duration::from_millis(12)
        );

        // Sub-millisecond or past deadline floors at 1ms so event loop never hot-spins.
        assert_eq!(
            clamp_wait_for_deadline(base, Some(now), now),
            Duration::from_millis(1)
        );
    }

    #[test]
    fn per_monitor_swap_isolates_and_restores_boards_and_undo_history() {
        let now = Instant::now();
        let mon_a = screen_key(Rect::new(0.0, 0.0, 1920.0, 1080.0));
        let mon_b = screen_key(Rect::new(1920.0, 0.0, 1440.0, 900.0));

        let mut boards = HashMap::new();
        let mut histories = HashMap::new();
        let mut ink = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        ink.set_hold_mode(true);
        let mut typewriter = TypewriterOverlay::new();
        typewriter.set_hold_mode(true);
        let mut spotlight = SpotlightController::default();
        let mut undo_history = UndoHistory::new();

        // Draw a stroke and commit a strip on Monitor A.
        ink.begin(Point::new(10.0, 20.0), 4.0);
        ink.extend(Point::new(120.0, 40.0));
        let s_a = ink.end_and_clone(0.0).unwrap();
        undo_history.push(HistoryAction::AddStroke(s_a));
        typewriter.paste_text("Mon A", 100.0, 100.0, 1920.0, [0.4, 0.7, 1.0, 1.0], now);
        typewriter.commit_line(now);
        for snap in typewriter.drain_committed_strips() {
            undo_history.push(HistoryAction::AddStrip(SavedStrip::from(&snap)));
        }
        assert_eq!(ink.strokes.len(), 1);
        assert_eq!(typewriter.strips().len(), 1);
        assert_eq!(undo_history.undo_len(), 2);

        // Switch Monitor A -> Monitor B: Monitor B starts clean with empty undo history.
        let mut canvas = CanvasStores {
            ink: &mut ink,
            typewriter: &mut typewriter,
            spotlight: &mut spotlight,
            undo_history: &mut undo_history,
        };
        swap_monitor_state(mon_a, mon_b, true, &mut boards, &mut histories, &mut canvas, now);
        assert!(canvas.ink.strokes.is_empty());
        assert!(canvas.typewriter.strips().is_empty());
        assert!(!canvas.undo_history.can_undo(), "Monitor B must not inherit Monitor A undo stack");

        // Switch Monitor B -> Monitor A: restores Monitor A's board AND undo history cleanly.
        swap_monitor_state(mon_b, mon_a, true, &mut boards, &mut histories, &mut canvas, now);
        assert_eq!(canvas.ink.strokes.len(), 1);
        assert_eq!(canvas.typewriter.strips().len(), 1);
        assert_eq!(canvas.undo_history.undo_len(), 2);

        // Undoing once on Monitor A removes "Mon A" strip, leaving stroke intact.
        assert!(canvas.undo_history.undo_apply(canvas.ink, canvas.typewriter, now));
        assert!(canvas.typewriter.strips().is_empty());
        assert_eq!(canvas.ink.strokes.len(), 1);
    }

    #[test]
    fn occlusion_and_sleep_wake_gating_behave_safely() {
        let busy_pacing = FramePacing {
            request_overlay_redraw: true,
            wait_interval: BUSY_MAILBOX_INTERVAL,
        };
        // Visible window preserves redraw & busy cadence.
        assert_eq!(apply_occlusion_gating(busy_pacing, false), busy_pacing);

        // Occluded window suppresses redraws and slows polling to calm idle interval.
        let occluded = apply_occlusion_gating(busy_pacing, true);
        assert!(!occluded.request_overlay_redraw);
        assert_eq!(occluded.wait_interval, ACTIVE_IDLE_INTERVAL);

        // Sleep/wake gap detector ignores normal ticks and triggers on multi-second sleep gaps.
        let t0 = Instant::now();
        assert!(!detect_sleep_wake_gap(t0, t0 + Duration::from_millis(16)));
        assert!(!detect_sleep_wake_gap(t0, t0 + Duration::from_secs(2)));
        assert!(detect_sleep_wake_gap(t0, t0 + SLEEP_GAP_THRESHOLD));
    }

    #[test]
    fn wayland_focus_loss_clears_stuck_button_modifiers_and_double_shift() {
        let t0 = Instant::now();
        let mut wl = WaylandInputState {
            left_down: true,
            modifiers: winit::keyboard::ModifiersState::CONTROL
                | winit::keyboard::ModifiersState::SHIFT,
            ..Default::default()
        };
        // Start first Shift tap before focus is lost.
        assert!(!wl.double_shift.on_shift_change(true, false, t0));
        assert!(!wl.double_shift.on_shift_change(false, false, t0 + Duration::from_millis(50)));

        wl.reset_on_focus_loss();
        assert!(!wl.left_down);
        assert!(wl.modifiers.is_empty());
        // A single Shift tap right after regaining focus must NOT combine with the pre-focus-loss tap.
        assert!(!wl.double_shift.on_shift_change(true, false, t0 + Duration::from_millis(100)));
        assert!(!wl.double_shift.on_shift_change(false, false, t0 + Duration::from_millis(140)));
    }

    #[test]
    fn overlay_click_through_tracks_interact_independently_of_normal_cursor() {
        // When `interact_keeps_hand` is enabled, `normal_cursor` stays false while holding Alt,
        // yet overlay click-through must still turn on and turn back off cleanly.
        assert!(!resolve_overlay_click_through(false, false, false));
        assert!(resolve_overlay_click_through(false, false, true));
        assert!(resolve_overlay_click_through(true, false, false));
        assert!(resolve_overlay_click_through(false, true, false));
    }

    #[test]
    fn wayland_key_mapping_matches_cross_platform_shortcuts() {
        use winit::keyboard::{Key, NamedKey};

        // Ctrl+Backspace and Ctrl+Shift+Backspace both clear all; plain Backspace deletes char.
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Backspace),
                true,
                false,
                false,
                false,
                false,
                false
            ),
            Some(InputEvent::ClearAll)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Backspace),
                true,
                false,
                false,
                true,
                false,
                false
            ),
            Some(InputEvent::ClearAll)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Backspace),
                false,
                false,
                false,
                false,
                true,
                false
            ),
            Some(InputEvent::KeyBackspace)
        );

        // Both Shift+Enter and Ctrl+Enter pin a typewriter strip; plain Enter inserts newline.
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Enter),
                false,
                false,
                false,
                true,
                true,
                false
            ),
            Some(InputEvent::KeyPin)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Enter),
                true,
                false,
                false,
                false,
                true,
                false
            ),
            Some(InputEvent::KeyPin)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Enter),
                false,
                false,
                false,
                false,
                true,
                false
            ),
            Some(InputEvent::KeyEnter)
        );

        // Pinned style shortcuts cover all 8 slots (`Ctrl+1` .. `Ctrl+8`).
        for (digit, idx) in [("1", 0), ("6", 5), ("7", 6), ("8", 7)] {
            assert_eq!(
                wayland_key_to_input_event(
                    &Key::Character(digit.into()),
                    true,
                    false,
                    false,
                    false,
                    false,
                    false
                ),
                Some(InputEvent::PickPinnedStyle(idx))
            );
        }

        // Tab glides between Focus Stops only when not actively typing and stops exist.
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Tab),
                false,
                false,
                false,
                false,
                false,
                true
            ),
            Some(InputEvent::NextFocusStop)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Tab),
                false,
                false,
                false,
                true,
                false,
                true
            ),
            Some(InputEvent::PrevFocusStop)
        );
        assert_eq!(
            wayland_key_to_input_event(
                &Key::Named(NamedKey::Tab),
                false,
                false,
                false,
                false,
                true,
                true
            ),
            None
        );
    }
}
