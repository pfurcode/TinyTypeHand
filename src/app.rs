use crate::arm_physics::ArmPhysics;
use crate::audio::TapSound;
use crate::automation::{Automation, Command};
use crate::hotkeys::{HotKeyAction, HotKeyController};
use crate::ink::{InkCanvas, Point};
use crate::platform::{self, InputEvent, InputHook, Rect, ScreenInfo};
use crate::pointer_style::AssetStore;
use crate::preferences::Preferences;
use crate::renderer::{EguiWindow, GpuContext, OverlayRenderer, PresentationVisuals};
use crate::scene::{BoardSnapshot, BoardStore, HistoryAction, SavedStrip, UndoHistory};
use crate::tray::{TrayAction, TrayController};
use crate::typewriter::{TypewriterAudioEvent, TypewriterOverlay};
use crate::ui::settings::{SettingsAction, SettingsSection, SettingsUi};
use crate::ui::toolbar::{ToolbarAction, ToolbarState, ToolbarUi};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

const DRAG_START_THRESHOLD_PX: f32 = 4.0;
const AUTOSAVE_DEBOUNCE: Duration = Duration::from_secs(2);
const BUSY_MAILBOX_INTERVAL: Duration = Duration::from_micros(8000);
const ACTIVE_IDLE_INTERVAL: Duration = Duration::from_millis(20);
const INACTIVE_INTERVAL: Duration = Duration::from_millis(80);
const INACTIVE_WAYLAND_INTERVAL: Duration = Duration::from_millis(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FramePacing {
    request_overlay_redraw: bool,
    wait_interval: Duration,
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

fn compute_frame_pacing(
    active: bool,
    busy: bool,
    is_fifo: bool,
    overlay_dirty: bool,
    is_wayland: bool,
    last_frame_elapsed: Duration,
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
        // On Fifo (e.g. macOS ProMotion / Display VSync), request a redraw every cycle so the
        // swapchain paces natively at 60/120/144/240Hz; use WaitUntil instead of ControlFlow::Poll
        // so occluded/asleep windows never spin at 100% CPU.
        let request = is_fifo || last_frame_elapsed >= BUSY_MAILBOX_INTERVAL;
        FramePacing {
            request_overlay_redraw: request,
            wait_interval: BUSY_MAILBOX_INTERVAL,
        }
    } else {
        // When active but completely settled, only redraw when visual state actually changed.
        FramePacing {
            request_overlay_redraw: overlay_dirty,
            wait_interval: ACTIVE_IDLE_INTERVAL,
        }
    }
}

pub struct TinyTypeHandApp {
    prefs: Preferences,
    assets: AssetStore,
    audio: TapSound,
    physics: ArmPhysics,
    ink: InkCanvas,
    typewriter: TypewriterOverlay,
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
    toolbar_reveal_until: Instant,
    hint_until: Option<Instant>,

    settings_window: Option<EguiWindow>,
    settings_ui: SettingsUi,
    settings_visible: bool,

    active: bool,
    click_through: bool,
    normal_cursor: bool,
    down_point: Option<Point>,
    erasing_drag: bool,
    hold_mode: bool,
    spotlight_enabled: bool,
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
    last_ipc_poll: Instant,
    last_cursor_reassert: Instant,
    toolbar_dirty: bool,
    overlay_dirty: bool,
    was_busy: bool,
    autosave_dirty_since: Option<Instant>,
    last_pass_through: Option<(bool, Rect)>,
    #[cfg(target_os = "linux")]
    wayland_modifiers: winit::keyboard::ModifiersState,
    #[cfg(target_os = "linux")]
    wayland_left_down: bool,
    #[cfg(target_os = "linux")]
    wayland_shift_was_down: bool,
    #[cfg(target_os = "linux")]
    wayland_last_shift_tap: Option<Instant>,
    startup_command: Option<Command>,
}

impl TinyTypeHandApp {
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
        let spotlight_enabled = prefs.spotlight_enabled;
        let highlighter_mode = prefs.highlighter_mode;

        let mut ink = InkCanvas::new(ink_color);
        ink.set_hold_mode(hold_mode);
        let mut typewriter = TypewriterOverlay::new();
        typewriter.set_hold_mode(hold_mode);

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
                }
            }
        }

        Self {
            prefs,
            assets,
            audio: TapSound::new(),
            physics: ArmPhysics::new(),
            ink,
            typewriter,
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
            toolbar_reveal_until: now,
            hint_until: None,
            settings_window: None,
            settings_ui: SettingsUi::new(),
            settings_visible: false,
            active: false,
            click_through: false,
            normal_cursor: false,
            down_point: None,
            erasing_drag: false,
            hold_mode,
            spotlight_enabled,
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
            last_ipc_poll: now,
            last_cursor_reassert: now,
            toolbar_dirty: true,
            overlay_dirty: true,
            was_busy: false,
            autosave_dirty_since: None,
            last_pass_through: None,
            #[cfg(target_os = "linux")]
            wayland_modifiers: winit::keyboard::ModifiersState::empty(),
            #[cfg(target_os = "linux")]
            wayland_left_down: false,
            #[cfg(target_os = "linux")]
            wayland_shift_was_down: false,
            #[cfg(target_os = "linux")]
            wayland_last_shift_tap: None,
            startup_command,
        }
    }

    const ERASER_RADIUS: f32 = 22.0;

    fn should_preserve_annotations(&self) -> bool {
        self.prefs.keep_annotations_on_hide || self.hold_mode
    }

    fn any_toolbar_tray_open(&self) -> bool {
        self.toolbar_ui.ink_tray_open
            || self.toolbar_ui.boards_tray_open
            || self.toolbar_ui.phrases_tray_open
    }

    fn mark_annotations_dirty(&mut self) {
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        if self.should_preserve_annotations() {
            self.autosave_dirty_since.get_or_insert_with(Instant::now);
        }
    }

    fn flush_autosave_now(&mut self) {
        self.autosave_dirty_since = None;
        if !self.should_preserve_annotations() {
            return;
        }
        if self.ink.strokes.is_empty() && self.typewriter.export_strips().is_empty() {
            let _ = self.board_store.clear_autosave();
        } else if let Err(e) = self.board_store.save_autosave(&self.ink, &self.typewriter) {
            log::warn!("Failed to save autosave board: {e}");
        }
    }

    fn sync_from_preferences(&mut self) {
        self.prefs.sanitize();
        self.prefs.save();
        self.sync_ink_color();
        self.hold_mode = self.prefs.hold_annotations;
        self.spotlight_enabled = self.prefs.spotlight_enabled;
        self.highlighter_mode = self.prefs.highlighter_mode;
        self.ink.set_hold_mode(self.hold_mode);
        self.typewriter.set_hold_mode(self.hold_mode);
        self.input_hook.set_interact_key(self.prefs.interact_key);
        self.input_hook
            .set_double_shift_enabled(self.prefs.double_shift_click_through);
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
        if !self.ink.is_drawing() && p.dist(start) >= DRAG_START_THRESHOLD_PX {
            let width = pen_stroke_width(self.current_screen.frame.height);
            if self.highlighter_mode {
                // `InkCanvas::begin_highlighter` scales `width` by 3x internally.
                self.ink.begin_highlighter(start, width);
            } else {
                self.ink.begin(start, width);
            }
        }
        if self.ink.is_drawing() {
            self.ink.set_arrow(platform::arrow_modifier_held());
            self.ink.extend(p);
            self.overlay_dirty = true;
        }
    }

    fn toolbar_state(&self) -> ToolbarState {
        ToolbarState {
            needs_permission: !self.input_hook.is_installed() && !platform::has_input_permission(),
            click_through: self.click_through,
            hold_mode: self.hold_mode,
            eraser_mode: self.eraser_active,
            spotlight_mode: self.spotlight_enabled,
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
        self.spotlight_enabled = on;
        self.prefs.spotlight_enabled = on;
        self.prefs.save();
        self.overlay_dirty = true;
        self.show_toast(if on { "Spotlight ON" } else { "Spotlight OFF" });
        self.write_state();
    }

    fn set_eraser(&mut self, on: bool) {
        self.eraser_active = on;
        if on {
            self.release_drag();
        } else {
            self.hovered_stroke_index = None;
            self.erasing_drag = false;
        }
        self.overlay_dirty = true;
        self.show_toast(if on {
            "Eraser ON — click or drag to erase"
        } else {
            "Eraser OFF"
        });
        self.toolbar_dirty = true;
    }

    fn set_highlighter(&mut self, on: bool) {
        self.highlighter_mode = on;
        self.prefs.highlighter_mode = on;
        self.prefs.save();
        if on && self.eraser_active {
            self.eraser_active = false;
            self.hovered_stroke_index = None;
            self.erasing_drag = false;
            self.overlay_dirty = true;
        }
        self.show_toast(if on { "Highlighter ON" } else { "Pen mode" });
        self.toolbar_dirty = true;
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
        let _ = self.board_store.clear_autosave();
        self.overlay_dirty = true;
        self.show_toast("Cleared all annotations");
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
        let snap = BoardSnapshot::capture(&board_name, &self.ink, &self.typewriter);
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
                self.flush_autosave_now();
                self.hovered_stroke_index = None;
                self.overlay_dirty = true;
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
        let sw = self.current_screen.frame.width as f32;
        let sh = self.current_screen.frame.height as f32;
        let mut erased = false;
        let removed_strokes = self
            .ink
            .erase_near_indexed(Point::new(lx, ly), Self::ERASER_RADIUS);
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
        let f = self.current_screen.frame;
        let sw = f.width as f32;
        let sh = f.height as f32;
        let over_toolbar = self.toolbar_visible
            && self
                .toolbar_rect
                .contains(self.last_cursor.0, self.last_cursor.1);
        let (ax, ay) = if over_toolbar {
            (sw * 0.35, sh * 0.42)
        } else {
            ((self.last_cursor.0 - f.x) as f32, (self.last_cursor.1 - f.y) as f32)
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

    fn write_state(&self) {
        let styles = self.assets.all_styles();
        let sound_on = self.prefs.sound_enabled_for(&self.prefs.selected_style);
        Automation::write_state(
            self.active,
            &self.prefs.selected_style,
            sound_on,
            self.hold_mode,
            self.spotlight_enabled,
            &styles,
        );
        if let Some(ref tray) = self.tray {
            tray.update_state(
                self.active,
                self.click_through,
                self.hold_mode,
                self.spotlight_enabled,
                &self.prefs,
            );
        }
    }

    fn ensure_overlay_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.overlay_window.is_some() {
            return;
        }
        let (cx, cy) = platform::cursor_position();
        let screen = platform::active_screen_for_cursor(cx, cy);
        self.current_screen = screen;

        let attrs = WindowAttributes::default()
            .with_title("TinyTypeHand Overlay")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(screen.frame.width, screen.frame.height))
            .with_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::WindowAttributesExtX11;
            let attrs = WindowAttributesExtWayland::with_name(
                attrs,
                "tinytypehand-overlay",
                "tinytypehand-overlay",
            );
            WindowAttributesExtX11::with_name(
                attrs,
                "tinytypehand-overlay",
                "tinytypehand-overlay",
            )
        };

        let Ok(win) = event_loop.create_window(attrs) else {
            log::error!("Failed to create overlay window");
            return;
        };
        platform::configure_overlay_window(&win);
        let win = Arc::new(win);
        let phys = win.inner_size();

        if self.gpu.is_none() {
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
    }

    fn ensure_toolbar_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.toolbar_window.is_some() {
            return;
        }
        let Some(ref gpu) = self.gpu else { return };
        let tb_state = self.toolbar_state();
        let (tw, th) = self.toolbar_ui.desired_size(&self.prefs, &tb_state);
        let (tx, ty) = self.compute_toolbar_pos(tw as f64, th as f64);

        let attrs = WindowAttributes::default()
            .with_title("TinyTypeHand Toolbar")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_visible(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(tw as f64, th as f64))
            .with_position(LogicalPosition::new(tx, ty));
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs.with_name("tinytypehand-toolbar", "tinytypehand-toolbar")
        };

        let Ok(win) = event_loop.create_window(attrs) else {
            return;
        };
        platform::configure_toolbar_window(&win);
        let win = Arc::new(win);
        if let Ok(egui_win) = EguiWindow::new(gpu, win, true) {
            self.toolbar_rect = Rect::new(tx, ty, tw as f64, th as f64);
            self.toolbar_window = Some(egui_win);
        }
    }

    fn compute_toolbar_pos(&self, tw: f64, th: f64) -> (f64, f64) {
        let f = self.current_screen.frame;
        let x = f.x + (f.width - tw) * 0.5;
        let y = f.y + f.height - th - 24.0;
        (x, y)
    }

    fn update_toolbar_layout(&mut self) {
        let tb_state = self.toolbar_state();
        let (tw, th) = self.toolbar_ui.desired_size(&self.prefs, &tb_state);
        let (tx, ty) = self.compute_toolbar_pos(tw as f64, th as f64);
        let new_rect = Rect::new(tx, ty, tw as f64, th as f64);
        if (new_rect.x - self.toolbar_rect.x).abs() > 1.0
            || (new_rect.y - self.toolbar_rect.y).abs() > 1.0
            || (new_rect.width - self.toolbar_rect.width).abs() > 1.0
            || (new_rect.height - self.toolbar_rect.height).abs() > 1.0
        {
            self.toolbar_rect = new_rect;
            if let Some(ref tb) = self.toolbar_window {
                let _ = tb
                    .window
                    .request_inner_size(LogicalSize::new(tw as f64, th as f64));
                tb.window.set_outer_position(LogicalPosition::new(tx, ty));
                platform::position_toolbar_window(&tb.window, new_rect);
            }
        }
    }

    fn open_tutorial(&mut self, event_loop: &ActiveEventLoop) {
        self.settings_ui.open_section(SettingsSection::Tutorial);
        self.open_settings(event_loop);
    }

    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        self.deactivate(true);
        self.ensure_overlay_window(event_loop);
        if let Some(ref sw) = self.settings_window {
            sw.window.set_visible(true);
            sw.window.focus_window();
            sw.window.request_redraw();
            self.settings_visible = true;
            return;
        }
        let Some(ref gpu) = self.gpu else { return };
        let attrs = WindowAttributes::default()
            .with_title("TinyTypeHand Settings")
            .with_inner_size(LogicalSize::new(820.0, 580.0))
            .with_min_inner_size(LogicalSize::new(680.0, 480.0))
            .with_visible(true);
        #[cfg(target_os = "linux")]
        let attrs = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs.with_name("tinytypehand-settings", "tinytypehand-settings")
        };
        if let Ok(win) = event_loop.create_window(attrs) {
            if let Ok(egui_win) = EguiWindow::new(gpu, Arc::new(win), false) {
                egui_win.window.focus_window();
                egui_win.window.request_redraw();
                self.settings_window = Some(egui_win);
                self.settings_visible = true;
            }
        }
    }

    fn activate(&mut self, event_loop: &ActiveEventLoop) {
        if self.active {
            return;
        }
        self.ensure_overlay_window(event_loop);
        self.ensure_toolbar_window(event_loop);

        self.active = true;
        self.click_through = false;
        self.normal_cursor = false;
        self.down_point = None;
        self.erasing_drag = false;
        self.hovered_stroke_index = None;
        self.overlay_dirty = true;
        self.toolbar_dirty = true;
        self.was_busy = true;
        self.last_pass_through = None;
        self.physics.reset();
        self.audio.warm();

        // Drain any stale events left over from a previous session before enabling the hook.
        while self.input_hook.try_recv().is_some() {}
        let installed = self.input_hook.install();
        self.input_hook.set_interact_key(self.prefs.interact_key);
        self.input_hook
            .set_double_shift_enabled(self.prefs.double_shift_click_through);
        self.input_hook.set_click_through(false);
        self.input_hook.set_typing_mode(false);
        #[cfg(target_os = "macos")]
        self.input_hook.set_keys_pass_through(false);
        self.input_hook.set_active(installed);

        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);
        self.still_since = Instant::now();
        self.reposition_for_screen(platform::active_screen_for_cursor(cx, cy));

        platform::hide_cursor();
        if let Some(ref win) = self.overlay_window {
            win.set_visible(true);
            platform::configure_overlay_window(win);
            platform::position_overlay_window(win, self.current_screen.frame);
            platform::set_overlay_click_through(win, false);
            win.request_redraw();
        }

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
        self.eraser_active = false;
        self.down_point = None;
        self.erasing_drag = false;
        self.hovered_stroke_index = None;
        self.last_pass_through = None;
        self.was_busy = false;
        #[cfg(target_os = "linux")]
        {
            self.wayland_left_down = false;
            self.wayland_shift_was_down = false;
            self.wayland_last_shift_tap = None;
        }
        self.physics.reset();
        self.input_hook.set_active(false);
        self.input_hook.set_click_through(false);
        self.input_hook.set_typing_mode(false);
        self.input_hook.set_pass_through_rects(Vec::new());
        #[cfg(target_os = "macos")]
        self.input_hook.set_keys_pass_through(false);
        while self.input_hook.try_recv().is_some() {}

        if should_preserve {
            self.flush_autosave_now();
        } else if clear_ink {
            self.ink.clear();
            self.typewriter.clear();
            self.autosave_dirty_since = None;
        }
        if let Some(ref win) = self.overlay_window {
            win.set_visible(false);
        }
        if let Some(ref tb) = self.toolbar_window {
            tb.window.set_visible(false);
        }
        self.toolbar_visible = false;
        self.toolbar_ui.close_trays();
        platform::show_cursor();
        self.write_state();
    }

    fn toggle(&mut self, event_loop: &ActiveEventLoop) {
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
        if let Some(ref win) = self.overlay_window {
            platform::set_overlay_click_through(win, on);
        }
        if on {
            self.release_drag();
            if let Some(ev) = self.typewriter.left_click_commit(Instant::now()) {
                self.play_typewriter_audio(ev);
            }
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
        self.down_point = None;
        self.erasing_drag = false;
        let fade = if self.hold_mode {
            0.0
        } else {
            self.prefs.fade_seconds
        };
        if let Some(stroke) = self.ink.end_and_clone(fade) {
            self.undo_history.push(HistoryAction::AddStroke(stroke));
            self.mark_annotations_dirty();
        }
    }

    fn reposition_for_screen(&mut self, screen: ScreenInfo) {
        if screen == self.current_screen {
            return;
        }
        self.current_screen = screen;
        self.release_drag();
        if !self.should_preserve_annotations() {
            self.ink.clear();
            self.typewriter.clear();
        }
        if let Some(ref win) = self.overlay_window {
            let _ = win.request_inner_size(LogicalSize::new(screen.frame.width, screen.frame.height));
            win.set_outer_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
            platform::position_overlay_window(win, screen.frame);
        }
        self.overlay_dirty = true;
        self.update_toolbar_layout();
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
                let next = opt.unwrap_or(!self.spotlight_enabled);
                self.set_spotlight(next);
            }
            Command::Eraser(opt) => {
                let next = opt.unwrap_or(!self.eraser_active);
                self.set_eraser(next);
            }
            Command::ClickThrough(opt) => {
                if !self.active {
                    self.activate(event_loop);
                }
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
                    if self.click_through {
                        continue;
                    }
                    if self.ink.is_drawing() || self.down_point.is_some() || self.erasing_drag {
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
                    let lx = (x - self.current_screen.frame.x) as f32;
                    let ly = (y - self.current_screen.frame.y) as f32;
                    if self.eraser_active {
                        self.erasing_drag = true;
                        if self.erase_at(lx, ly) {
                            self.show_toast("Erased");
                        }
                    } else {
                        self.down_point = Some(Point::new(lx, ly));
                    }
                }
                InputEvent::RightClick { x, y } => {
                    if self.click_through {
                        continue;
                    }
                    if self.ink.is_drawing() || self.down_point.is_some() || self.erasing_drag {
                        self.release_drag();
                    }
                    let now = Instant::now();
                    let lx = (x - self.current_screen.frame.x) as f32;
                    let ly = (y - self.current_screen.frame.y) as f32;
                    let sw = self.current_screen.frame.width as f32;
                    let sh = self.current_screen.frame.height as f32;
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
                    let lx = (x - self.current_screen.frame.x) as f32;
                    let ly = (y - self.current_screen.frame.y) as f32;
                    if self.eraser_active && self.erasing_drag {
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
                InputEvent::InteractModifier(_) => {}
                InputEvent::ToggleClickThrough => {
                    if self.prefs.double_shift_click_through {
                        self.set_click_through(!self.click_through);
                    }
                }
                InputEvent::EscapePressed => {
                    let now = Instant::now();
                    if self.any_toolbar_tray_open() {
                        self.toolbar_ui.close_trays();
                        self.toolbar_dirty = true;
                    } else if self.typewriter.cancel_typing()
                        || self.typewriter.dismiss_all_active(now)
                    {
                        self.play_typewriter_audio(TypewriterAudioEvent::Zip);
                        self.overlay_dirty = true;
                    } else {
                        self.deactivate(true);
                    }
                }
                InputEvent::KeyChar(ch) => {
                    let now = Instant::now();
                    let lx = (self.last_cursor.0 - self.current_screen.frame.x) as f32;
                    let ly = (self.last_cursor.1 - self.current_screen.frame.y) as f32;
                    let sw = self.current_screen.frame.width as f32;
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
                InputEvent::Undo => self.perform_undo(),
                InputEvent::Redo => self.perform_redo(),
                InputEvent::SaveBoard => self.save_board(None),
                InputEvent::ClearAll => self.clear_all_annotations(),
            }
        }
        self.drain_committed_strips();
    }

    fn tick_active(&mut self) -> FramePacing {
        let now = Instant::now();
        self.input_hook
            .set_typing_mode(self.typewriter.has_typing_strip());
        self.process_input_events();
        self.input_hook
            .set_typing_mode(self.typewriter.has_typing_strip());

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
        let lx = (cx - self.current_screen.frame.x) as f32;
        let ly = (cy - self.current_screen.frame.y) as f32;
        if self.eraser_active {
            if self.erasing_drag {
                let _ = self.erase_at(lx, ly);
            }
            let next_hover = self
                .ink
                .hit_test(Point::new(lx, ly), Self::ERASER_RADIUS);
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

        // Only query OS screen list when the cursor leaves the current screen.
        if !self.current_screen.frame.contains(cx, cy) {
            let screen = platform::active_screen_for_cursor(cx, cy);
            self.reposition_for_screen(screen);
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
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let near_toolbar = Rect::new(
            self.toolbar_rect.x - 80.0,
            self.toolbar_rect.y - 90.0,
            self.toolbar_rect.width + 160.0,
            self.toolbar_rect.height + 120.0,
        )
        .contains(cx, cy);
        let any_tray_open = self.any_toolbar_tray_open();
        let should_show_toolbar = needs_perm
            || (self.prefs.show_toolbar
                && !self.ink.is_drawing()
                && (near_toolbar || now < self.toolbar_reveal_until || any_tray_open));

        if should_show_toolbar != self.toolbar_visible {
            self.toolbar_visible = should_show_toolbar;
            self.toolbar_dirty = true;
            if let Some(ref tb) = self.toolbar_window {
                tb.window.set_visible(should_show_toolbar);
                if should_show_toolbar {
                    platform::configure_toolbar_window(&tb.window);
                    platform::position_toolbar_window(&tb.window, self.toolbar_rect);
                }
            }
        }

        let next_pt = (self.toolbar_visible, self.toolbar_rect);
        if self.last_pass_through != Some(next_pt) {
            self.last_pass_through = Some(next_pt);
            let mut pass_rects = Vec::new();
            if self.toolbar_visible {
                pass_rects.push(self.toolbar_rect);
            }
            self.input_hook.set_pass_through_rects(pass_rects);
        }
        #[cfg(target_os = "macos")]
        self.input_hook
            .set_keys_pass_through(self.toolbar_visible && self.toolbar_ui.boards_tray_open);

        let interacting = platform::interact_modifier_held(self.prefs.interact_key);
        let over_toolbar = self.toolbar_visible && self.toolbar_rect.contains(cx, cy);
        let want_normal = !self.ink.is_drawing()
            && !self.prefs.interact_keeps_hand
            && ((interacting && !self.click_through) || over_toolbar);
        if want_normal != self.normal_cursor {
            self.normal_cursor = want_normal;
            self.overlay_dirty = true;
            if want_normal {
                platform::show_cursor();
            } else {
                platform::hide_cursor();
            }
            if platform::is_wayland() {
                if let Some(ref win) = self.overlay_window {
                    win.set_cursor_visible(want_normal || self.click_through);
                }
            }
        } else if !self.normal_cursor
            && self.last_cursor_reassert.elapsed() >= Duration::from_millis(250)
        {
            self.last_cursor_reassert = now;
            platform::reassert_cursor_hidden();
        }

        let busy = self.is_busy();
        // When transitioning from busy -> idle, ensure one final settled frame is painted.
        if self.was_busy && !busy {
            self.overlay_dirty = true;
        }
        self.was_busy = busy;

        let is_fifo = self
            .overlay_renderer
            .as_ref()
            .is_some_and(|r| r.is_fifo());
        let pacing = compute_frame_pacing(
            self.active,
            busy,
            is_fifo,
            self.overlay_dirty,
            platform::is_wayland(),
            self.last_frame.elapsed(),
        );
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

    fn is_busy(&self) -> bool {
        self.still_since.elapsed() < Duration::from_millis(500)
            || self.physics.is_settling()
            || self.ink.is_drawing()
            || self.ink.has_fading_strokes()
            || self.typewriter.is_animating()
    }

    fn render_overlay(&mut self) {
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .clamp(0.0005, 0.05);
        self.last_frame = now;

        // Sample the freshest cursor position right before rendering to minimize lag & jitter.
        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);

        let f = self.current_screen.frame;
        let lx = (cx - f.x) as f32;
        let ly = (cy - f.y) as f32;
        let scale_factor = self
            .overlay_window
            .as_ref()
            .map(|w| w.scale_factor() as f32)
            .unwrap_or(self.current_screen.scale_factor as f32)
            .clamp(1.0, 4.0);
        let (sw, sh) = if let Some(ref r) = self.overlay_renderer {
            let (pw, ph) = r.surface_size();
            (
                (pw as f32 / scale_factor).max(1.0),
                (ph as f32 / scale_factor).max(1.0),
            )
        } else {
            (f.width as f32, f.height as f32)
        };

        let (tw_audio, auto_typed) =
            self.typewriter
                .update(now, dt, lx, ly, sw, sh, self.ink.color);
        if auto_typed {
            self.physics.micro_tap();
        }
        for ev in tw_audio {
            self.play_typewriter_audio(ev);
        }
        self.drain_committed_strips();

        let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.overlay_renderer) else {
            return;
        };

        renderer.set_presentation_visuals(PresentationVisuals {
            spotlight_enabled: self.spotlight_enabled,
            spotlight_radius: self.prefs.spotlight_radius,
            spotlight_dim_opacity: self.prefs.spotlight_dim_opacity,
            spotlight_center: [lx, ly],
            eraser_active: self.eraser_active,
            eraser_radius: Self::ERASER_RADIUS,
            eraser_pos: [lx, ly],
            hovered_stroke_index: self.hovered_stroke_index,
            hold_indicator_active: self.hold_mode,
        });

        if self.prefs.selected_style == "laser" {
            let laser = self
                .physics
                .compute_laser_pose(lx, ly, sw, sh, self.prefs.pointer_size, dt);
            renderer.render(
                gpu,
                sw,
                sh,
                scale_factor,
                &self.ink,
                &self.typewriter,
                None,
                Some(&laser),
                self.normal_cursor,
            );
        } else if let Some(asset) = self.assets.get_hand(&self.prefs.selected_style) {
            renderer.ensure_hand_texture(gpu, &self.prefs.selected_style, asset);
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
                sw,
                sh,
                scale_factor,
                &self.ink,
                &self.typewriter,
                Some((&pose, asset)),
                None,
                self.normal_cursor,
            );
        } else {
            let laser = self
                .physics
                .compute_laser_pose(lx, ly, sw, sh, self.prefs.pointer_size, dt);
            renderer.render(
                gpu,
                sw,
                sh,
                scale_factor,
                &self.ink,
                &self.typewriter,
                None,
                Some(&laser),
                self.normal_cursor,
            );
        }
    }

    fn render_toolbar(&mut self, event_loop: &ActiveEventLoop) {
        let tb_state = self.toolbar_state();
        let (Some(ref gpu), Some(ref mut tb)) = (&self.gpu, &mut self.toolbar_window) else {
            return;
        };
        let mut actions = Vec::new();
        let prefs = &self.prefs;
        let assets = &mut self.assets;
        let ui = &mut self.toolbar_ui;
        tb.render(gpu, |ctx| {
            actions = ui.draw(ctx, prefs, assets, &tb_state);
        });

        for action in actions {
            match action {
                ToolbarAction::PickStyle(id) => self.pick_style(&id),
                ToolbarAction::SetInkChoice(choice) => {
                    self.prefs.ink_choice = choice;
                    self.prefs.save();
                    self.sync_ink_color();
                }
                ToolbarAction::ToggleSound => self.toggle_sound(),
                ToolbarAction::ToggleHold => self.set_hold_mode(!self.hold_mode),
                ToolbarAction::ToggleEraser => self.set_eraser(!self.eraser_active),
                ToolbarAction::ToggleSpotlight => self.set_spotlight(!self.spotlight_enabled),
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
    }

    #[cfg(target_os = "linux")]
    fn handle_wayland_overlay_event(&mut self, event: &WindowEvent) {
        use winit::event::{ElementState, MouseButton};
        use winit::keyboard::{Key, NamedKey};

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
                if self.wayland_left_down && !self.click_through {
                    self.input_hook
                        .push_event(InputEvent::MouseDragged { x: gx, y: gy });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (gx, gy) = self.last_cursor;
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        self.wayland_left_down = true;
                        if !self.click_through {
                            self.input_hook
                                .push_event(InputEvent::MouseDown { x: gx, y: gy });
                        } else {
                            self.input_hook.push_event(InputEvent::InteractDown);
                        }
                    }
                    (MouseButton::Left, ElementState::Released) => {
                        self.wayland_left_down = false;
                        if !self.click_through {
                            self.input_hook.push_event(InputEvent::MouseUp);
                        } else {
                            self.input_hook.push_event(InputEvent::InteractUp);
                        }
                    }
                    (MouseButton::Right, ElementState::Pressed) => {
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
                self.wayland_modifiers = st;
                let ctrl = st.control_key();
                let alt = st.alt_key();
                let meta = st.super_key();
                let shift = st.shift_key();
                platform::update_wayland_modifiers(ctrl, alt, meta);
                self.input_hook.push_event(InputEvent::ArrowModifier(ctrl));

                // Double-tap Shift toggles click-through mode.
                if shift && !self.wayland_shift_was_down && !ctrl && !alt && !meta {
                    self.wayland_shift_was_down = true;
                } else if !shift && self.wayland_shift_was_down {
                    self.wayland_shift_was_down = false;
                    let now = Instant::now();
                    if let Some(prev) = self.wayland_last_shift_tap.take() {
                        if now.duration_since(prev) <= Duration::from_millis(350) {
                            self.input_hook.push_event(InputEvent::ToggleClickThrough);
                        } else {
                            self.wayland_last_shift_tap = Some(now);
                        }
                    } else {
                        self.wayland_last_shift_tap = Some(now);
                    }
                }

                // Hold Interact key temporarily passes clicks through on Wayland.
                if !self.click_through {
                    let interact = platform::interact_modifier_held(self.prefs.interact_key);
                    if let Some(ref win) = self.overlay_window {
                        platform::set_overlay_click_through(win, interact);
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event: key_ev,
                is_synthetic: false,
                ..
            } if key_ev.state == ElementState::Pressed => {
                self.wayland_shift_was_down = false;
                let ctrl = self.wayland_modifiers.control_key();
                let alt = self.wayland_modifiers.alt_key();
                let meta = self.wayland_modifiers.super_key();
                let shift = self.wayland_modifiers.shift_key();

                match &key_ev.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.input_hook.push_event(InputEvent::EscapePressed);
                    }
                    Key::Named(NamedKey::Backspace) => {
                        if ctrl && shift {
                            self.input_hook.push_event(InputEvent::ClearAll);
                        } else {
                            self.input_hook.push_event(InputEvent::KeyBackspace);
                        }
                    }
                    Key::Named(NamedKey::Enter) => {
                        if shift {
                            self.input_hook.push_event(InputEvent::KeyPin);
                        } else {
                            self.input_hook.push_event(InputEvent::KeyEnter);
                        }
                    }
                    Key::Character(s) if ctrl && !alt && !meta => {
                        if s.eq_ignore_ascii_case("z") {
                            self.input_hook.push_event(if shift {
                                InputEvent::Redo
                            } else {
                                InputEvent::Undo
                            });
                        } else if s.eq_ignore_ascii_case("y") {
                            self.input_hook.push_event(InputEvent::Redo);
                        } else if s.eq_ignore_ascii_case("s") {
                            self.input_hook.push_event(InputEvent::SaveBoard);
                        }
                    }
                    _ => {
                        if !ctrl && !alt && !meta {
                            if let Some(ref txt) = key_ev.text {
                                for ch in txt.chars() {
                                    if !ch.is_control() {
                                        self.input_hook.push_event(InputEvent::KeyChar(ch));
                                    }
                                }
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
        sw.render(gpu, |ctx| {
            actions = ui.draw(ctx, prefs, assets, has_perm);
        });

        for action in actions {
            match action {
                SettingsAction::PreferencesChanged => {
                    self.prefs.save();
                    self.sync_ink_color();
                    self.hold_mode = self.prefs.hold_annotations;
                    self.spotlight_enabled = self.prefs.spotlight_enabled;
                    self.highlighter_mode = self.prefs.highlighter_mode;
                    self.ink.set_hold_mode(self.hold_mode);
                    self.typewriter.set_hold_mode(self.hold_mode);
                    self.input_hook.set_interact_key(self.prefs.interact_key);
                    self.input_hook
                        .set_double_shift_enabled(self.prefs.double_shift_click_through);
                    self.toolbar_dirty = true;
                    self.write_state();
                }
                SettingsAction::PreviewSound(choice) => {
                    self.audio.play(choice);
                }
                SettingsAction::SelectStyle(id) => {
                    self.pick_style(&id);
                }
                SettingsAction::ImportCustomHand { path, name } => {
                    match self.assets.import_custom_hand(&path, name) {
                        Ok(id) => {
                            self.prefs.selected_style = id.clone();
                            if self.prefs.pinned_styles.len() < crate::preferences::MAX_PINNED {
                                self.prefs.pinned_styles.push(id);
                            }
                            self.prefs.save();
                            self.sync_ink_color();
                            self.settings_ui.status_message = Some("Custom hand imported!".into());
                            self.write_state();
                        }
                        Err(e) => {
                            self.settings_ui.status_message = Some(e);
                        }
                    }
                }
                SettingsAction::RemoveCustomHand(id) => {
                    self.assets.remove_custom_hand(&id);
                    self.prefs.pinned_styles.retain(|p| p != &id);
                    if self.prefs.selected_style == id {
                        self.prefs.selected_style = "lavender".into();
                    }
                    self.prefs.save();
                    self.sync_ink_color();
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
                    if let Some(ref sw) = self.settings_window {
                        sw.window.set_visible(false);
                    }
                    self.activate(event_loop);
                }
                SettingsAction::ResetAll => {
                    self.prefs.reset();
                    self.prefs.save();
                    self.sync_ink_color();
                    self.hold_mode = self.prefs.hold_annotations;
                    self.spotlight_enabled = self.prefs.spotlight_enabled;
                    self.highlighter_mode = self.prefs.highlighter_mode;
                    self.ink.set_hold_mode(self.hold_mode);
                    self.typewriter.set_hold_mode(self.hold_mode);
                    self.toolbar_dirty = true;
                    self.write_state();
                }
            }
        }
    }
}

impl ApplicationHandler for TinyTypeHandApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.tray.is_none() {
            match TrayController::new(&self.prefs) {
                Ok(t) => self.tray = Some(t),
                Err(e) => log::warn!("Tray icon unavailable: {e}"),
            }
        }
        if self.hotkeys.is_none() {
            match HotKeyController::new(&self.prefs) {
                Ok(hk) => self.hotkeys = Some(hk),
                Err(e) => log::warn!("Global hotkeys unavailable: {e}"),
            }
        }
        self.ensure_overlay_window(event_loop);
        self.write_state();

        if let Some(cmd) = self.startup_command.take() {
            self.handle_command(cmd, event_loop);
        } else if !self.prefs.tutorial_seen {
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
                    }
                }
                WindowEvent::ScaleFactorChanged { .. } => {
                    if let (Some(ref win), Some(ref gpu), Some(ref mut r)) = (
                        &self.overlay_window,
                        &self.gpu,
                        &mut self.overlay_renderer,
                    ) {
                        let phys = win.inner_size();
                        r.resize(gpu, phys.width, phys.height);
                        win.request_redraw();
                    }
                }
                WindowEvent::RedrawRequested => {
                    if self.active {
                        self.render_overlay();
                    }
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
                WindowEvent::RedrawRequested => {
                    if self.active && self.toolbar_visible {
                        self.render_toolbar(event_loop);
                    }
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
                    if let Some(ref sw) = self.settings_window {
                        sw.window.set_visible(false);
                    }
                }
                WindowEvent::Resized(size) => {
                    if let (Some(ref gpu), Some(ref mut sw)) = (&self.gpu, &mut self.settings_window)
                    {
                        sw.resize(gpu, size.width, size.height);
                    }
                }
                WindowEvent::RedrawRequested => {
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
                    TrayAction::ToggleSpotlight => self.set_spotlight(!self.spotlight_enabled),
                    TrayAction::SaveBoard => self.save_board(None),
                    TrayAction::OpenTutorial => self.open_tutorial(event_loop),
                    TrayAction::OpenSettings => self.open_settings(event_loop),
                    TrayAction::Quit => {
                        self.deactivate(true);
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

        // Poll cross-platform CLI/IPC command file every 25ms for snappy Hyprland/Wayland binds.
        if self.last_ipc_poll.elapsed() >= Duration::from_millis(25) {
            self.last_ipc_poll = Instant::now();
            if let Some(cmd) = Automation::poll_command() {
                self.handle_command(cmd, event_loop);
            }
        }

        if self.active {
            self.tick_active();
            let busy = self.is_busy();
            let is_fifo = self
                .overlay_renderer
                .as_ref()
                .is_some_and(|r| r.is_fifo());
            if busy && is_fifo {
                // Let Display VSync pace frames cleanly without software timer beat-judder.
                event_loop.set_control_flow(ControlFlow::Poll);
            } else {
                let interval = if busy {
                    Duration::from_micros(8000) // ~125 Hz on Mailbox
                } else {
                    Duration::from_millis(30) // snappy idle wake for IPC & Wayland
                };
                event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + interval));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(30),
            ));
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.deactivate(true);
        Automation::remove_state();
    }
}
