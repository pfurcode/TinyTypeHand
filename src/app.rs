use crate::arm_physics::ArmPhysics;
use crate::audio::TapSound;
use crate::automation::{Automation, Command};
use crate::hotkeys::{HotKeyAction, HotKeyController};
use crate::ink::{InkCanvas, Point};
use crate::platform::{self, InputEvent, InputHook, Rect, ScreenInfo};
use crate::pointer_style::AssetStore;
use crate::preferences::Preferences;
use crate::renderer::{EguiWindow, GpuContext, OverlayRenderer};
use crate::tray::{TrayAction, TrayController};
use crate::typewriter::{TypewriterAudioEvent, TypewriterOverlay};
use crate::ui::settings::{SettingsAction, SettingsUi};
use crate::ui::toolbar::{ToolbarAction, ToolbarUi};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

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

    active: bool,
    click_through: bool,
    normal_cursor: bool,
    down_point: Option<Point>,
    current_screen: ScreenInfo,
    last_cursor: (f64, f64),
    still_since: Instant,
    last_frame: Instant,
    last_ipc_poll: Instant,
    last_cursor_reassert: Instant,
    toolbar_dirty: bool,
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

        Self {
            prefs,
            assets,
            audio: TapSound::new(),
            physics: ArmPhysics::new(),
            ink: InkCanvas::new(ink_color),
            typewriter: TypewriterOverlay::new(),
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
            active: false,
            click_through: false,
            normal_cursor: false,
            down_point: None,
            current_screen: ScreenInfo::default(),
            last_cursor: (0.0, 0.0),
            still_since: now,
            last_frame: now,
            last_ipc_poll: now,
            last_cursor_reassert: now,
            toolbar_dirty: true,
            startup_command,
        }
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
        Automation::write_state(self.active, &self.prefs.selected_style, sound_on, &styles);
        if let Some(ref tray) = self.tray {
            tray.update_state(self.active, self.click_through, &self.prefs);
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
                    let renderer = OverlayRenderer::new(&gpu, surface, phys.width, phys.height);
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
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let (tw, th) = self.toolbar_ui.desired_size(&self.prefs, needs_perm);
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
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let (tw, th) = self.toolbar_ui.desired_size(&self.prefs, needs_perm);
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
            }
        }
    }

    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        self.deactivate(true);
        self.ensure_overlay_window(event_loop);
        if let Some(ref sw) = self.settings_window {
            sw.window.set_visible(true);
            sw.window.focus_window();
            sw.window.request_redraw();
            return;
        }
        let Some(ref gpu) = self.gpu else { return };
        let attrs = WindowAttributes::default()
            .with_title("TinyTypeHand Settings")
            .with_inner_size(LogicalSize::new(720.0, 520.0))
            .with_min_inner_size(LogicalSize::new(620.0, 440.0))
            .with_visible(true);
        if let Ok(win) = event_loop.create_window(attrs) {
            if let Ok(egui_win) = EguiWindow::new(gpu, Arc::new(win), false) {
                egui_win.window.focus_window();
                egui_win.window.request_redraw();
                self.settings_window = Some(egui_win);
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
        self.physics.reset();
        self.audio.warm();

        let installed = self.input_hook.install();
        self.input_hook.set_interact_key(self.prefs.interact_key);
        self.input_hook
            .set_double_shift_enabled(self.prefs.double_shift_click_through);
        self.input_hook.set_click_through(false);
        self.input_hook.set_active(installed);

        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);
        self.still_since = Instant::now();
        self.reposition_for_screen(platform::active_screen_for_cursor(cx, cy));

        platform::hide_cursor();
        if let Some(ref win) = self.overlay_window {
            win.set_visible(true);
            platform::configure_overlay_window(win);
            win.request_redraw();
        }

        self.toolbar_reveal_until = Instant::now() + Duration::from_secs(3);
        if installed && !self.prefs.first_run_hint_shown {
            self.prefs.first_run_hint_shown = true;
            self.prefs.save();
            self.toolbar_ui.hint_text = Some(
                "Click to tap  •  Drag to draw  •  Just type for typewriter  •  Double-tap Shift to click through  •  Esc to exit"
                    .into(),
            );
            self.hint_until = Some(Instant::now() + Duration::from_secs(8));
            self.toolbar_reveal_until = Instant::now() + Duration::from_secs(8);
        }

        self.write_state();
    }

    fn deactivate(&mut self, clear_ink: bool) {
        if !self.active {
            if clear_ink {
                self.ink.clear();
                self.typewriter.clear();
            }
            return;
        }
        self.active = false;
        self.click_through = false;
        self.normal_cursor = false;
        self.down_point = None;
        self.physics.reset();
        self.input_hook.set_active(false);
        self.input_hook.set_click_through(false);
        if clear_ink {
            self.ink.clear();
            self.typewriter.clear();
        }
        if let Some(ref win) = self.overlay_window {
            win.set_visible(false);
        }
        if let Some(ref tb) = self.toolbar_window {
            tb.window.set_visible(false);
        }
        self.toolbar_visible = false;
        self.toolbar_ui.ink_tray_open = false;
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
            self.toolbar_dirty = true;
            self.write_state();
        }
    }

    fn toggle_sound(&mut self) {
        let style = self.prefs.selected_style.clone();
        let cur = self.prefs.sound_enabled_for(&style);
        self.prefs.set_sound_for(&style, !cur);
        self.prefs.save();
        self.toolbar_dirty = true;
        self.write_state();
    }

    fn set_click_through(&mut self, on: bool) {
        if !self.active {
            return;
        }
        self.click_through = on;
        self.input_hook.set_click_through(on);
        if on {
            self.release_drag();
        }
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
        self.ink.end(self.prefs.fade_seconds);
    }

    fn reposition_for_screen(&mut self, screen: ScreenInfo) {
        if screen == self.current_screen {
            return;
        }
        self.current_screen = screen;
        self.release_drag();
        self.ink.clear();
        self.typewriter.clear();
        if let Some(ref win) = self.overlay_window {
            let _ = win.request_inner_size(LogicalSize::new(screen.frame.width, screen.frame.height));
            win.set_outer_position(LogicalPosition::new(screen.frame.x, screen.frame.y));
        }
        self.update_toolbar_layout();
    }

    fn handle_command(&mut self, cmd: Command, event_loop: &ActiveEventLoop) {
        match cmd {
            Command::On => self.activate(event_loop),
            Command::Off => self.deactivate(false),
            Command::Toggle => self.toggle(event_loop),
            Command::Clear => {
                self.ink.clear();
                self.typewriter.clear();
            }
            Command::Style(id) => {
                self.pick_style(&id);
                self.activate(event_loop);
            }
            Command::SoundOn => {
                let style = self.prefs.selected_style.clone();
                self.prefs.set_sound_for(&style, true);
                self.prefs.save();
                self.write_state();
            }
            Command::SoundOff => {
                let style = self.prefs.selected_style.clone();
                self.prefs.set_sound_for(&style, false);
                self.prefs.save();
                self.write_state();
            }
            Command::SoundToggle => self.toggle_sound(),
            Command::Settings => self.open_settings(event_loop),
            Command::Type(text) => {
                self.activate(event_loop);
                self.typewriter.enqueue_text(&text, Instant::now());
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
                    self.physics.press();
                    if self.prefs.sound_enabled_for(&self.prefs.selected_style) {
                        self.audio.play(self.prefs.tap_sound);
                    }
                    self.toolbar_ui.hint_text = None;
                    let lx = (x - self.current_screen.frame.x) as f32;
                    let ly = (y - self.current_screen.frame.y) as f32;
                    self.down_point = Some(Point::new(lx, ly));
                }
                InputEvent::MouseDragged { x, y } => {
                    if let Some(start) = self.down_point {
                        let p = Point::new(
                            (x - self.current_screen.frame.x) as f32,
                            (y - self.current_screen.frame.y) as f32,
                        );
                        if !self.ink.is_drawing() {
                            if p.dist(start) >= 4.0 {
                                let width =
                                    (self.current_screen.frame.height as f32 * 0.0055).max(3.0);
                                self.ink.begin(start, width);
                            }
                        }
                        if self.ink.is_drawing() {
                            self.ink.set_arrow(platform::arrow_modifier_held());
                            self.ink.extend(p);
                        }
                    }
                }
                InputEvent::MouseUp => {
                    self.release_drag();
                }
                InputEvent::InteractDown => {
                    self.physics.press();
                }
                InputEvent::InteractUp => {
                    self.physics.release();
                }
                InputEvent::ArrowModifier(held) => {
                    if self.ink.is_drawing() {
                        self.ink.set_arrow(held);
                    }
                }
                InputEvent::InteractModifier(_) => {}
                InputEvent::ToggleClickThrough => {
                    if self.prefs.double_shift_click_through {
                        self.set_click_through(!self.click_through);
                    }
                }
                InputEvent::EscapePressed => {
                    if self.typewriter.cancel_typing() {
                        self.play_typewriter_audio(TypewriterAudioEvent::Zip);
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
                }
                InputEvent::KeyBackspace => {
                    if let Some(ev) = self.typewriter.backspace(Instant::now()) {
                        self.play_typewriter_audio(ev);
                        self.physics.micro_tap();
                    }
                }
                InputEvent::KeyEnter => {
                    if let Some(ev) = self.typewriter.commit_line(Instant::now()) {
                        self.play_typewriter_audio(ev);
                    }
                }
                InputEvent::KeyPin => {
                    if let Some(ev) = self.typewriter.pin_current(Instant::now()) {
                        self.play_typewriter_audio(ev);
                    }
                }
            }
        }
    }

    fn tick_active(&mut self) {
        let now = Instant::now();
        self.process_input_events();
        self.ink.prune(now);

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
        }

        // Extend active ink stroke from the live cursor position each tick (matching TinyHand),
        // so drawing stays smooth even if OS drag events arrive unevenly.
        if let Some(start) = self.down_point {
            let p = Point::new(
                (cx - self.current_screen.frame.x) as f32,
                (cy - self.current_screen.frame.y) as f32,
            );
            if !self.ink.is_drawing() {
                if p.dist(start) >= 4.0 {
                    let width = (self.current_screen.frame.height as f32 * 0.0055).max(3.0);
                    self.ink.begin(start, width);
                }
            }
            if self.ink.is_drawing() {
                self.ink.set_arrow(platform::arrow_modifier_held());
                self.ink.extend(p);
            }
        }

        // Only query OS screen list when the cursor leaves the current screen.
        if !self.current_screen.frame.contains(cx, cy) {
            let screen = platform::active_screen_for_cursor(cx, cy);
            self.reposition_for_screen(screen);
        }

        // Update floating toolbar reveal & pass-through rects.
        self.update_toolbar_layout();
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let near_toolbar = Rect::new(
            self.toolbar_rect.x - 80.0,
            self.toolbar_rect.y - 90.0,
            self.toolbar_rect.width + 160.0,
            self.toolbar_rect.height + 120.0,
        )
        .contains(cx, cy);
        let should_show_toolbar = needs_perm
            || (self.prefs.show_toolbar
                && !self.ink.is_drawing()
                && (near_toolbar || now < self.toolbar_reveal_until || self.toolbar_ui.ink_tray_open));

        if should_show_toolbar != self.toolbar_visible {
            self.toolbar_visible = should_show_toolbar;
            self.toolbar_dirty = true;
            if let Some(ref tb) = self.toolbar_window {
                tb.window.set_visible(should_show_toolbar);
                if should_show_toolbar {
                    platform::configure_toolbar_window(&tb.window);
                }
            }
        }

        let mut pass_rects = Vec::new();
        if self.toolbar_visible {
            pass_rects.push(self.toolbar_rect);
        }
        self.input_hook.set_pass_through_rects(pass_rects);

        let interacting = platform::interact_modifier_held(self.prefs.interact_key);
        let over_toolbar = self.toolbar_visible && self.toolbar_rect.contains(cx, cy);
        let want_normal = !self.ink.is_drawing()
            && !self.prefs.interact_keeps_hand
            && ((interacting && !self.click_through) || over_toolbar);
        if want_normal != self.normal_cursor {
            self.normal_cursor = want_normal;
            if want_normal {
                platform::show_cursor();
            } else {
                platform::hide_cursor();
            }
        } else if !self.normal_cursor
            && self.last_cursor_reassert.elapsed() >= Duration::from_millis(250)
        {
            self.last_cursor_reassert = now;
            platform::reassert_cursor_hidden();
        }

        let busy = self.still_since.elapsed() < Duration::from_millis(500)
            || self.physics.is_settling()
            || self.ink.is_drawing()
            || self.ink.has_fading_strokes()
            || self.typewriter.is_animating();
        let min_interval = if busy {
            Duration::from_micros(7500)
        } else {
            Duration::from_millis(45)
        };
        if self.last_frame.elapsed() >= min_interval {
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
    }

    fn render_overlay(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(0.001, 0.05);
        self.last_frame = now;

        // Sample the freshest cursor position right before rendering to minimize lag & jitter.
        let (cx, cy) = platform::cursor_position();
        self.last_cursor = (cx, cy);

        let f = self.current_screen.frame;
        let lx = (cx - f.x) as f32;
        let ly = (cy - f.y) as f32;
        let sw = f.width as f32;
        let sh = f.height as f32;

        let (tw_audio, auto_typed) =
            self.typewriter
                .update(now, dt, lx, ly, sw, sh, self.ink.color);
        if auto_typed {
            self.physics.micro_tap();
        }
        for ev in tw_audio {
            self.play_typewriter_audio(ev);
        }

        let (Some(ref gpu), Some(ref mut renderer)) = (&self.gpu, &mut self.overlay_renderer) else {
            return;
        };

        if self.prefs.selected_style == "laser" {
            let laser = self
                .physics
                .compute_laser_pose(lx, ly, sw, sh, self.prefs.pointer_size, dt);
            renderer.render(
                gpu,
                sw,
                sh,
                &self.ink,
                &self.typewriter,
                None,
                Some(&laser),
                self.normal_cursor,
            );
        } else if let Some(asset) = self.assets.get_hand(&self.prefs.selected_style) {
            let denom = (asset.metrics.wrist - asset.metrics.hand_top).max(0.01);
            let target_h = (self.prefs.pointer_size * sh / denom * self.current_screen.scale_factor as f32)
                .ceil() as u32;
            renderer.ensure_hand_texture(gpu, &self.prefs.selected_style, asset, target_h);
            let pose = self.physics.compute_hand_pose(
                lx,
                ly,
                sw,
                sh,
                self.prefs.pointer_size,
                self.prefs.show_shadow,
                &asset.metrics,
                dt,
            );
            renderer.render(
                gpu,
                sw,
                sh,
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
                &self.ink,
                &self.typewriter,
                None,
                Some(&laser),
                self.normal_cursor,
            );
        }
    }

    fn render_toolbar(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(ref gpu), Some(ref mut tb)) = (&self.gpu, &mut self.toolbar_window) else {
            return;
        };
        let needs_perm = !self.input_hook.is_installed() && !platform::has_input_permission();
        let mut actions = Vec::new();
        let prefs = &self.prefs;
        let assets = &mut self.assets;
        let ui = &mut self.toolbar_ui;
        let click_through = self.click_through;
        tb.render(gpu, |ctx| {
            actions = ui.draw(ctx, prefs, assets, needs_perm, click_through);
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
                ToolbarAction::OpenSettings => self.open_settings(event_loop),
                ToolbarAction::RequestPermission => {
                    self.deactivate(false);
                    platform::request_input_permission();
                }
                ToolbarAction::Exit => self.deactivate(true),
            }
        }
    }

    fn render_settings(&mut self) {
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
                    self.input_hook.set_interact_key(self.prefs.interact_key);
                    self.input_hook
                        .set_double_shift_enabled(self.prefs.double_shift_click_through);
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
                SettingsAction::ResetAll => {
                    self.prefs.reset();
                    self.prefs.save();
                    self.sync_ink_color();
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
                WindowEvent::RedrawRequested => {
                    if self.active {
                        self.render_overlay();
                    }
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
                    self.render_settings();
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
                    TrayAction::ClearInk => {
                        self.ink.clear();
                        self.typewriter.clear();
                    }
                    TrayAction::ToggleSound => self.toggle_sound(),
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
                    HotKeyAction::ClearInk => {
                        self.ink.clear();
                        self.typewriter.clear();
                    }
                }
            }
        }

        // Poll cross-platform CLI/IPC command file every 150ms.
        if self.last_ipc_poll.elapsed() >= Duration::from_millis(150) {
            self.last_ipc_poll = Instant::now();
            if let Some(cmd) = Automation::poll_command() {
                self.handle_command(cmd, event_loop);
            }
        }

        if self.active {
            self.tick_active();
            let busy = self.still_since.elapsed() < Duration::from_millis(500)
                || self.physics.is_settling()
                || self.ink.is_drawing()
                || self.ink.has_fading_strokes();
            let interval = if busy {
                Duration::from_micros(8333) // ~120 Hz
            } else {
                Duration::from_millis(50) // 20 Hz idle
            };
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + interval));
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(80),
            ));
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.deactivate(true);
        Automation::remove_state();
    }
}
