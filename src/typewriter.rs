use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Presentation-grade bold mechanical typewriter sizing (logical px).
pub const FONT_SIZE_PX: f32 = 44.0;
pub const CELL_ADVANCE_PX: f32 = 26.8;
pub const STRIP_PAD_X: f32 = 28.0;
pub const STRIP_PAD_Y: f32 = 18.0;
pub const STRIP_HEIGHT: f32 = FONT_SIZE_PX + STRIP_PAD_Y * 2.0;
pub const STRIP_GAP_Y: f32 = 12.0;
const MAX_ACTIVE_STRIPS: usize = 6;
const MAX_SPARKS_PER_STRIP: usize = 48;
const STRIP_MARGIN_X: f32 = 24.0;
const MIN_STRIP_Y: f32 = STRIP_MARGIN_X + 32.0;

#[inline]
fn sanitize_screen_dim(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v.max(120.0)
    } else {
        fallback
    }
}

#[inline]
fn sanitize_f32(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

/// Exact analytical step for an underdamped harmonic oscillator (`x'' + c*x' + k*x = 0`).
/// Unconditionally stable for any `dt >= 0` (including multi-second pauses / lag spikes).
#[inline]
fn step_damped_spring(x0: f32, v0: f32, k: f32, c: f32, dt: f32) -> (f32, f32) {
    if !x0.is_finite() || !v0.is_finite() || !dt.is_finite() || dt <= 0.0 {
        return (if x0.is_finite() { x0 } else { 0.0 }, if v0.is_finite() { v0 } else { 0.0 });
    }
    let alpha = 0.5 * c;
    let disc = k - alpha * alpha;
    if disc <= 1e-4 {
        // Fallback critically damped decay.
        let exp = (-alpha * dt).exp();
        let x = (x0 + (v0 + alpha * x0) * dt) * exp;
        let v = (v0 - alpha * (v0 + alpha * x0) * dt) * exp;
        return if x.abs() < 1e-4 && v.abs() < 1e-3 { (0.0, 0.0) } else { (x, v) };
    }
    let omega_d = disc.sqrt();
    let exp = (-alpha * dt).exp();
    let (sin_w, cos_w) = (omega_d * dt).sin_cos();
    let c1 = x0;
    let c2 = (v0 + alpha * x0) / omega_d;
    let x = exp * (c1 * cos_w + c2 * sin_w);
    let v = exp * ((c2 * omega_d - c1 * alpha) * cos_w - (c1 * omega_d + c2 * alpha) * sin_w);
    if !x.is_finite() || !v.is_finite() || (x.abs() < 1e-4 && v.abs() < 1e-3) {
        (0.0, 0.0)
    } else {
        (x, v)
    }
}

/// Frame inputs for `TypewriterOverlay::update_frame`.
#[derive(Debug, Clone, Copy)]
pub struct TypewriterFrame {
    pub now: Instant,
    pub dt: f32,
    pub cursor_x: f32,
    pub cursor_y: f32,
    pub screen_w: f32,
    pub screen_h: f32,
    pub accent_color: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripPhase {
    Typing,
    Holding,
    Pinned,
    Exiting,
}

#[derive(Debug, Clone, Copy)]
pub enum TypewriterAudioEvent {
    Key { pitch: f32, volume: f32 },
    Bell,
    Zip,
}

#[derive(Debug, Clone)]
pub struct TypedGlyph {
    pub ch: char,
    pub born_at: Instant,
    /// Subtle mechanical typebar angle jitter (radians).
    pub tilt_rad: f32,
    /// Subtle baseline jitter (px).
    pub y_jitter: f32,
    /// Ribbon ink density variation (0.88..1.0).
    pub ink_alpha: f32,
}

#[derive(Debug, Clone)]
pub struct ImpactSpark {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub size: f32,
    pub born_at: Instant,
    pub lifetime: f32,
    pub color: [f32; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct StripSnapshot {
    pub text: String,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub font_size: f32,
    pub accent_color: [f32; 4],
    pub pinned: bool,
}

#[derive(Debug, Clone)]
pub struct TypeStrip {
    pub glyphs: Vec<TypedGlyph>,
    pub sparks: Vec<ImpactSpark>,
    pub anchor_x: f32,
    pub anchor_y: f32,
    /// Spring-smoothed rendered anchor so wrapping/clamping never snaps harshly.
    pub display_x: f32,
    pub display_y: f32,
    pub accent_color: [f32; 4],
    pub created_at: Instant,
    pub last_key_at: Instant,
    pub phase: StripPhase,
    pub phase_started_at: Instant,
    pub hold_duration: f32,
    /// Accumulated hold time (pauses while pointer hovers the strip).
    pub hold_elapsed: f32,
    /// Whether the pointer is currently hovering over this strip.
    pub hovered: bool,
    /// Spring-smoothed ribbon width (logical px).
    pub display_width: f32,
    /// Horizontal carriage recoil offset & velocity.
    pub recoil_x: f32,
    pub recoil_vx: f32,
    /// Vertical carriage bounce offset & velocity.
    pub recoil_y: f32,
    pub recoil_vy: f32,
    /// Caret smooth X position (relative to strip text start).
    pub caret_x: f32,
    /// Timestamp of last key/backspace for caret flash.
    pub caret_flash_at: Instant,
}

impl TypeStrip {
    fn new(anchor_x: f32, anchor_y: f32, accent_color: [f32; 4], now: Instant) -> Self {
        Self {
            glyphs: Vec::new(),
            sparks: Vec::new(),
            anchor_x,
            anchor_y,
            display_x: anchor_x,
            display_y: anchor_y,
            accent_color,
            created_at: now,
            last_key_at: now,
            phase: StripPhase::Typing,
            phase_started_at: now,
            hold_duration: 4.0,
            hold_elapsed: 0.0,
            hovered: false,
            display_width: STRIP_PAD_X * 2.0 + 28.0,
            recoil_x: 0.0,
            recoil_vx: 0.0,
            recoil_y: 0.0,
            recoil_vy: 0.0,
            caret_x: 0.0,
            caret_flash_at: now,
        }
    }

    pub fn text(&self) -> String {
        self.glyphs.iter().map(|g| g.ch).collect()
    }

    pub fn to_snapshot(&self) -> StripSnapshot {
        StripSnapshot {
            text: self.text(),
            anchor_x: self.anchor_x,
            anchor_y: self.anchor_y,
            font_size: FONT_SIZE_PX,
            accent_color: self.accent_color,
            pinned: self.phase == StripPhase::Pinned,
        }
    }

    pub fn from_snapshot(snap: &StripSnapshot, now: Instant) -> Self {
        let mut strip = Self::new(snap.anchor_x, snap.anchor_y, snap.accent_color, now);
        // Backdate `born_at` slightly so restored strips appear settled immediately without slam-pop.
        let settled = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        strip.created_at = settled;
        strip.last_key_at = settled;
        strip.phase_started_at = now;
        for ch in snap.text.chars() {
            strip.glyphs.push(TypedGlyph {
                ch,
                born_at: settled,
                tilt_rad: 0.0,
                y_jitter: 0.0,
                ink_alpha: 0.96,
            });
        }
        strip.phase = if snap.pinned {
            StripPhase::Pinned
        } else {
            StripPhase::Holding
        };
        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
        strip.display_width = strip.target_width();
        strip.caret_x = strip.glyphs.len() as f32 * CELL_ADVANCE_PX;
        strip
    }

    pub fn target_width(&self) -> f32 {
        let chars = self.glyphs.len().max(1) as f32;
        let caret_extra = if self.phase == StripPhase::Typing {
            16.0
        } else {
            0.0
        };
        STRIP_PAD_X * 2.0 + chars * CELL_ADVANCE_PX + caret_extra
    }

    fn clamped_target_pos(&self, screen_w: f32, screen_h: f32) -> (f32, f32) {
        let w = self.display_width;
        let h = STRIP_HEIGHT;
        let margin = 24.0;
        let max_x = (screen_w - w - margin).max(margin);
        let max_y = (screen_h - h - 104.0).max(margin + 32.0);
        let x = self.anchor_x.clamp(margin, max_x);
        let y = self.anchor_y.clamp(margin + 32.0, max_y);
        (x, y)
    }

    /// Returns `(left_x, top_y, width, height)` smoothly clamped inside the screen.
    pub fn layout_rect(&self, screen_w: f32, screen_h: f32) -> (f32, f32, f32, f32) {
        let w = self.display_width;
        let h = STRIP_HEIGHT;
        let margin = 24.0;
        let max_x = (screen_w - w - margin).max(margin);
        let max_y = (screen_h - h - 104.0).max(margin + 32.0);
        let x = self.display_x.clamp(margin, max_x);
        let y = self.display_y.clamp(margin + 32.0, max_y);
        (x, y, w, h)
    }

    /// Exit progress in `0.0..=1.0` when in `StripPhase::Exiting`.
    pub fn exit_progress(&self, now: Instant) -> f32 {
        if self.phase != StripPhase::Exiting {
            return 0.0;
        }
        (now.duration_since(self.phase_started_at).as_secs_f32() / 0.50).clamp(0.0, 1.0)
    }

    /// Remaining hold fraction in `0.0..=1.0` when in `StripPhase::Holding`.
    pub fn hold_remaining(&self) -> f32 {
        if self.phase != StripPhase::Holding {
            return 1.0;
        }
        (1.0 - self.hold_elapsed / self.hold_duration.max(0.1)).clamp(0.0, 1.0)
    }

    /// Remaining hold time in seconds when in `StripPhase::Holding`.
    pub fn hold_remaining_secs(&self) -> f32 {
        if self.phase != StripPhase::Holding {
            return self.hold_duration;
        }
        (self.hold_duration - self.hold_elapsed).max(0.0)
    }

    /// Computes carriage-zip horizontal offset, vertical offset, tilt (rad), and overall alpha.
    pub fn strip_transform(&self, now: Instant) -> (f32, f32, f32, f32) {
        let born_age = now.duration_since(self.created_at).as_secs_f32();
        let intro_alpha = (born_age / 0.075).clamp(0.0, 1.0);
        let intro_y = if born_age < 0.18 {
            let t = 1.0 - born_age / 0.18;
            t * t * 14.0
        } else {
            0.0
        };

        let mut dx = self.recoil_x;
        let mut dy = self.recoil_y + intro_y;
        let mut rot = 0.0_f32;
        let mut alpha = intro_alpha;

        if self.phase == StripPhase::Exiting {
            let p = self.exit_progress(now);
            if p < 0.24 {
                // Crisp 120ms mechanical anticipation pull-back before carriage zip.
                let u = p / 0.24;
                let pull = (u * std::f32::consts::FRAC_PI_2).sin();
                dx -= 18.0 * pull;
                rot -= 0.022 * pull;
            } else {
                // Carriage zip! Accelerates right with slight upward lift and tilt.
                let u = (p - 0.24) / 0.76;
                let ease = u * u * u;
                dx += -18.0 + 390.0 * ease;
                dy -= 24.0 * (u * u);
                rot += -0.022 + 0.060 * ease;
                alpha *= (1.0 - u * 1.12).clamp(0.0, 1.0);
            }
        }

        (dx, dy, rot, alpha)
    }

    /// Computes per-glyph mechanical strike transform:
    /// `(offset_x, offset_y, scale, rotation, flash, shockwave_u, alpha)`.
    pub fn glyph_transform(&self, idx: usize, now: Instant) -> (f32, f32, f32, f32, f32, f32, f32) {
        let g = &self.glyphs[idx];
        let age = now.duration_since(g.born_at).as_secs_f32();

        // Heavy underdamped spring slam from 1.68x -> 1.0x with crisp platen bounce.
        let (scale, strike_y, flash, shock_u) = if age < 0.28 {
            let decay = (-19.0 * age).exp();
            let scale = 1.0 + 0.68 * decay * (30.0 * age).cos();
            let strike_y = -16.0 * (-22.0 * age).exp() * (25.0 * age).cos();
            let flash = (1.0 - age / 0.11).clamp(0.0, 1.0).powi(2);
            let shock_u = (age / 0.17).clamp(0.0, 1.0);
            (scale, strike_y, flash, shock_u)
        } else {
            (1.0, 0.0, 0.0, 1.0)
        };

        let mut gx = 0.0;
        let mut gy = strike_y + g.y_jitter;
        let mut rot = g.tilt_rad;
        let mut alpha = g.ink_alpha;

        // Staggered peel-off wave during exit.
        if self.phase == StripPhase::Exiting {
            let p = self.exit_progress(now);
            let stagger = (idx as f32 * 0.015).min(0.28);
            let local_u = ((p - 0.14 - stagger) / 0.56).clamp(0.0, 1.0);
            if local_u > 0.0 {
                let lift = local_u * local_u;
                gy -= 24.0 * lift;
                gx += 20.0 * lift;
                rot += 0.14 * lift * if idx % 2 == 0 { 1.0 } else { -1.0 };
                alpha *= (1.0 - local_u).clamp(0.0, 1.0);
            }
        }

        (gx, gy, scale, rot, flash, shock_u, alpha)
    }
}

struct AutoTypeItem {
    ch: char,
    delay: Duration,
}

pub struct TypewriterOverlay {
    strips: Vec<TypeStrip>,
    auto_queue: VecDeque<AutoTypeItem>,
    next_auto_at: Option<Instant>,
    rng_state: u32,
    hold_mode: bool,
    committed_queue: Vec<StripSnapshot>,
}

impl Default for TypewriterOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl TypewriterOverlay {
    pub fn new() -> Self {
        Self {
            strips: Vec::new(),
            auto_queue: VecDeque::new(),
            next_auto_at: None,
            rng_state: 0x9E37_79B9,
            hold_mode: false,
            committed_queue: Vec::new(),
        }
    }

    /// Drains and returns snapshots of all strips that recently finished typing
    /// (transitioned from `Typing` to `Holding` or `Pinned`), for unified undo history.
    pub fn drain_committed_strips(&mut self) -> Vec<StripSnapshot> {
        std::mem::take(&mut self.committed_queue)
    }

    pub fn hold_mode(&self) -> bool {
        self.hold_mode
    }

    /// Enables or disables Hold / Pin mode.
    /// When turning `hold` on, all currently visible `Holding` strips are pinned so nothing disappears,
    /// and all future committed strips automatically enter `StripPhase::Pinned`.
    /// When turning `hold` off, already-pinned strips stay pinned until dismissed/cleared,
    /// while newly committed strips enter `StripPhase::Holding` as normal.
    pub fn set_hold_mode(&mut self, hold: bool) {
        self.hold_mode = hold;
        if hold {
            for strip in &mut self.strips {
                if strip.phase == StripPhase::Holding {
                    strip.phase = StripPhase::Pinned;
                    strip.hold_elapsed = 0.0;
                }
            }
        }
    }

    fn committed_phase(&self) -> StripPhase {
        if self.hold_mode {
            StripPhase::Pinned
        } else {
            StripPhase::Holding
        }
    }

    pub fn strips(&self) -> &[TypeStrip] {
        &self.strips
    }

    pub fn is_animating(&self) -> bool {
        if !self.auto_queue.is_empty() {
            return true;
        }
        let now = Instant::now();
        self.strips.iter().any(|s| match s.phase {
            StripPhase::Typing | StripPhase::Holding | StripPhase::Exiting => true,
            StripPhase::Pinned => {
                !s.sparks.is_empty()
                    || now.saturating_duration_since(s.phase_started_at).as_secs_f32() < 0.35
                    || s.recoil_x.abs() > 0.05
                    || s.recoil_y.abs() > 0.05
                    || s.recoil_vx.abs() > 0.5
                    || s.recoil_vy.abs() > 0.5
                    || (s.display_x - s.anchor_x).abs() > 0.15
                    || (s.display_y - s.anchor_y).abs() > 0.15
            }
        })
    }

    pub fn has_typing_strip(&self) -> bool {
        self.strips
            .last()
            .is_some_and(|s| s.phase == StripPhase::Typing)
    }

    /// Right-click handler:
    /// - If right-clicking an existing `Holding` or `Pinned` strip, dismisses *just that strip* (Zip).
    /// - Otherwise opens/re-anchors an armed typewriter strip at `(cursor_x, cursor_y)`
    ///   (committing any non-empty previous `Typing` strip into `Holding` with Bell).
    pub fn right_click_at(
        &mut self,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        screen_h: f32,
        accent_color: [f32; 4],
        now: Instant,
    ) -> TypewriterAudioEvent {
        // 1. Hit-test existing Holding/Pinned strips (topmost first) for single-strip dismiss.
        for strip in self.strips.iter_mut().rev() {
            if matches!(strip.phase, StripPhase::Holding | StripPhase::Pinned) {
                let (x, y, w, h) = strip.layout_rect(screen_w, screen_h);
                if cursor_x >= x - 6.0
                    && cursor_x <= x + w + 6.0
                    && cursor_y >= y - 6.0
                    && cursor_y <= y + h + 6.0
                {
                    strip.phase = StripPhase::Exiting;
                    strip.phase_started_at = now;
                    return TypewriterAudioEvent::Zip;
                }
            }
        }

        // 2. Otherwise commit any previous non-empty Typing strip and open a fresh armed strip.
        let mut audio = TypewriterAudioEvent::Key {
            pitch: 1.08,
            volume: 0.72,
        };
        let commit_phase = self.committed_phase();
        let mut committed_snap: Option<StripSnapshot> = None;
        if let Some(last) = self.strips.last_mut() {
            if last.phase == StripPhase::Typing {
                if last.glyphs.is_empty() {
                    self.strips.pop();
                } else {
                    last.phase = commit_phase;
                    last.phase_started_at = now;
                    last.hold_elapsed = 0.0;
                    last.hold_duration = compute_hold_secs(last.glyphs.len());
                    last.recoil_vx += 180.0;
                    committed_snap = Some(last.to_snapshot());
                    audio = TypewriterAudioEvent::Bell;
                }
            }
        }
        if let Some(snap) = committed_snap {
            self.committed_queue.push(snap);
        }
        let ax = cursor_x + 34.0;
        let ay = cursor_y - STRIP_HEIGHT - 22.0;
        self.make_room_for_new_strip(ax, ay);
        self.strips.push(TypeStrip::new(ax, ay, accent_color, now));
        audio
    }

    /// Left-click handler: dismisses an empty armed strip, or commits a non-empty Typing strip
    /// into Holding so the keyboard immediately releases for tapping/drawing.
    pub fn left_click_commit(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let commit_phase = self.committed_phase();
        let last = self.strips.last_mut()?;
        if last.phase != StripPhase::Typing {
            return None;
        }
        if last.glyphs.is_empty() {
            self.strips.pop();
            None
        } else {
            last.phase = commit_phase;
            last.phase_started_at = now;
            last.hold_elapsed = 0.0;
            last.hold_duration = compute_hold_secs(last.glyphs.len());
            last.recoil_vx += 160.0;
            let snap = last.to_snapshot();
            self.committed_queue.push(snap);
            Some(TypewriterAudioEvent::Bell)
        }
    }

    /// Hit-tests non-exiting strips at `(x, y)` (topmost/latest first).
    pub fn hit_test_strip(&self, x: f32, y: f32, screen_w: f32, screen_h: f32) -> Option<usize> {
        for (idx, strip) in self.strips.iter().enumerate().rev() {
            if strip.phase == StripPhase::Exiting {
                continue;
            }
            let (rx, ry, rw, rh) = strip.layout_rect(screen_w, screen_h);
            if x >= rx - 6.0 && x <= rx + rw + 6.0 && y >= ry - 6.0 && y <= ry + rh + 6.0 {
                return Some(idx);
            }
        }
        None
    }

    /// Dismisses a single `Holding` or `Pinned` strip at `(x, y)` with a carriage-zip exit,
    /// returning its `StripSnapshot` so callers can push it to undo history.
    pub fn dismiss_strip_at(
        &mut self,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
        now: Instant,
    ) -> Option<StripSnapshot> {
        for strip in self.strips.iter_mut().rev() {
            if matches!(strip.phase, StripPhase::Holding | StripPhase::Pinned) {
                let (rx, ry, rw, rh) = strip.layout_rect(screen_w, screen_h);
                if x >= rx - 6.0 && x <= rx + rw + 6.0 && y >= ry - 6.0 && y <= ry + rh + 6.0 {
                    let snap = strip.to_snapshot();
                    strip.phase = StripPhase::Exiting;
                    strip.phase_started_at = now;
                    return Some(snap);
                }
            }
        }
        None
    }

    /// Immediately erases (removes) the topmost non-exiting strip at `(x, y)` (for eraser tool),
    /// returning its `StripSnapshot` for undo history.
    pub fn erase_strip_at(
        &mut self,
        x: f32,
        y: f32,
        screen_w: f32,
        screen_h: f32,
    ) -> Option<StripSnapshot> {
        let idx = self.hit_test_strip(x, y, screen_w, screen_h)?;
        let strip = self.strips.remove(idx);
        if strip.glyphs.is_empty() {
            None
        } else {
            Some(strip.to_snapshot())
        }
    }

    /// Removes and returns the most recent non-exiting strip as a `StripSnapshot` (for undo).
    pub fn pop_last_strip(&mut self) -> Option<StripSnapshot> {
        let idx = self
            .strips
            .iter()
            .rposition(|s| s.phase != StripPhase::Exiting)?;
        let strip = self.strips.remove(idx);
        Some(strip.to_snapshot())
    }

    /// Restores a previously captured `StripSnapshot` onto the overlay.
    pub fn restore_strip(&mut self, snapshot: &StripSnapshot, now: Instant) {
        if snapshot.text.is_empty() {
            return;
        }
        let mut adjusted = snapshot.clone();
        if self.hold_mode {
            adjusted.pinned = true;
        }
        self.strips.push(TypeStrip::from_snapshot(&adjusted, now));
    }

    /// Exports all non-exiting, non-empty strips as serializable `StripSnapshot`s.
    pub fn export_strips(&self) -> Vec<StripSnapshot> {
        self.strips
            .iter()
            .filter(|s| s.phase != StripPhase::Exiting && !s.glyphs.is_empty())
            .map(TypeStrip::to_snapshot)
            .collect()
    }

    /// Replaces current strips with the given snapshots.
    pub fn import_strips(&mut self, snapshots: &[StripSnapshot], now: Instant) {
        self.clear();
        for snap in snapshots {
            if !snap.text.is_empty() {
                self.strips.push(TypeStrip::from_snapshot(snap, now));
            }
        }
    }

    /// Dismisses all Holding/Pinned strips with a carriage-zip exit (tier-2 Esc).
    /// Returns true if any strip was dismissed.
    pub fn dismiss_all_active(&mut self, now: Instant) -> bool {
        let mut any = false;
        for s in &mut self.strips {
            if matches!(s.phase, StripPhase::Holding | StripPhase::Pinned) {
                s.phase = StripPhase::Exiting;
                s.phase_started_at = now;
                any = true;
            }
        }
        any
    }

    /// Cancels only the currently active typing strip (returns true if one was cancelled).
    pub fn cancel_typing(&mut self) -> bool {
        if self.has_typing_strip() {
            self.strips.pop();
            self.auto_queue.clear();
            self.next_auto_at = None;
            return true;
        }
        false
    }

    pub fn clear(&mut self) {
        self.strips.clear();
        self.auto_queue.clear();
        self.next_auto_at = None;
        self.committed_queue.clear();
    }

    fn next_rand_f32(&mut self) -> f32 {
        self.rng_state ^= self.rng_state << 13;
        self.rng_state ^= self.rng_state >> 17;
        self.rng_state ^= self.rng_state << 5;
        (self.rng_state & 0x00FF_FFFF) as f32 / 16_777_215.0
    }

    /// Enqueues a string to be automatically typed with realistic mechanical cadence
    /// (used by `tinytypehand type "..."`).
    pub fn enqueue_text(&mut self, text: &str, now: Instant) {
        for ch in text.chars() {
            let jitter = (self.next_rand_f32() * 34.0) as u64;
            let base_ms = match ch {
                ' ' => 68,
                '.' | '!' | '?' => 135,
                ',' | ';' | ':' => 95,
                '\n' => 170,
                _ => 42,
            };
            self.auto_queue.push_back(AutoTypeItem {
                ch,
                delay: Duration::from_millis(base_ms + jitter),
            });
        }
        if self.next_auto_at.is_none() {
            self.next_auto_at = Some(now);
        }
    }

    /// Computes max characters per strip based on current screen width (~72% of screen).
    fn max_chars_for_screen(screen_w: f32) -> usize {
        let usable = (screen_w * 0.72 - STRIP_PAD_X * 2.0 - 16.0).max(CELL_ADVANCE_PX * 14.0);
        ((usable / CELL_ADVANCE_PX).floor() as usize).clamp(16, 44)
    }

    /// Pushes existing strips upward if they would collide with a newly spawned strip at `(ax, ay)`.
    fn make_room_for_new_strip(&mut self, ax: f32, ay: f32) {
        // Evict oldest non-pinned strip if we're at capacity.
        while self.strips.len() >= MAX_ACTIVE_STRIPS {
            if let Some(pos) = self
                .strips
                .iter()
                .position(|s| s.phase != StripPhase::Pinned)
            {
                self.strips.remove(pos);
            } else {
                self.strips.remove(0);
            }
        }

        // Cascade any colliding strips upward like a real typewriter platen feeding paper.
        let mut cursor_y = ay;
        for s in self.strips.iter_mut().rev() {
            let overlap_y = (s.anchor_y - cursor_y).abs() < STRIP_HEIGHT + STRIP_GAP_Y - 0.5;
            let overlap_x = (s.anchor_x - ax).abs() < s.display_width.max(320.0);
            if overlap_y && overlap_x {
                s.anchor_y = cursor_y - (STRIP_HEIGHT + STRIP_GAP_Y);
                cursor_y = s.anchor_y;
            }
        }
    }

    /// Types a single character at the current pointer position, returning the audio event(s) to play.
    pub fn type_char(
        &mut self,
        ch: char,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        accent_color: [f32; 4],
        now: Instant,
    ) -> Vec<TypewriterAudioEvent> {
        let mut audio_events = Vec::new();
        let max_chars = Self::max_chars_for_screen(screen_w);

        let need_wrap = self
            .strips
            .last()
            .is_some_and(|s| s.phase == StripPhase::Typing && s.glyphs.len() >= max_chars);

        let need_new = match self.strips.last() {
            Some(s) if s.phase == StripPhase::Typing => need_wrap,
            _ => true,
        };

        let mut carried_word: Vec<TypedGlyph> = Vec::new();

        if need_wrap {
            // Smart word wrap: carry the trailing partial word onto the next strip if there's a space.
            let commit_phase = self.committed_phase();
            let mut wrapped_snap: Option<StripSnapshot> = None;
            if let Some(prev) = self.strips.last_mut() {
                if !ch.is_whitespace() {
                    if let Some(space_idx) = prev.glyphs.iter().rposition(|g| g.ch == ' ') {
                        let tail_len = prev.glyphs.len() - space_idx - 1;
                        if tail_len > 0 && tail_len <= max_chars / 2 {
                            carried_word = prev.glyphs.split_off(space_idx + 1);
                            // Trim the trailing space on the wrapped line.
                            if prev.glyphs.last().is_some_and(|g| g.ch == ' ') {
                                prev.glyphs.pop();
                            }
                        }
                    }
                }
                prev.phase = commit_phase;
                prev.phase_started_at = now;
                prev.hold_elapsed = 0.0;
                prev.hold_duration = compute_hold_secs(prev.glyphs.len());
                prev.recoil_vx += 160.0;
                if !prev.glyphs.is_empty() {
                    wrapped_snap = Some(prev.to_snapshot());
                }
            }
            if let Some(snap) = wrapped_snap {
                self.committed_queue.push(snap);
            }
            audio_events.push(TypewriterAudioEvent::Bell);
        }

        if need_new {
            let (ax, ay) = if need_wrap {
                if let Some(prev) = self.strips.last() {
                    (prev.anchor_x, prev.anchor_y)
                } else {
                    (cursor_x + 34.0, cursor_y - STRIP_HEIGHT - 22.0)
                }
            } else {
                (cursor_x + 34.0, cursor_y - STRIP_HEIGHT - 22.0)
            };

            self.make_room_for_new_strip(ax, ay);
            let mut strip = TypeStrip::new(ax, ay, accent_color, now);
            if !carried_word.is_empty() {
                strip.glyphs = carried_word;
                strip.display_width = strip.target_width();
                strip.caret_x = strip.glyphs.len() as f32 * CELL_ADVANCE_PX;
            }
            self.strips.push(strip);

            // If we just wrapped on a space, skip leading space on the new line.
            if need_wrap && ch == ' ' {
                return audio_events;
            }
        }

        let r1 = self.next_rand_f32();
        let r2 = self.next_rand_f32();
        let r3 = self.next_rand_f32();
        let r4 = self.next_rand_f32();

        // Spawn 8 crisp micro ink-sparks on non-whitespace strikes.
        let mut new_sparks = Vec::new();
        if !ch.is_whitespace() {
            let idx = self.strips.last().map(|s| s.glyphs.len()).unwrap_or(0);
            let sx = STRIP_PAD_X + (idx as f32 + 0.5) * CELL_ADVANCE_PX;
            let sy = STRIP_PAD_Y + FONT_SIZE_PX * 0.52;
            for i in 0..8 {
                let a = self.next_rand_f32() * std::f32::consts::TAU;
                let spd = 72.0 + self.next_rand_f32() * 145.0;
                let color = if i < 3 {
                    [accent_color[0], accent_color[1], accent_color[2], 0.96]
                } else {
                    [0.99, 0.96, 0.88, 0.90]
                };
                new_sparks.push(ImpactSpark {
                    x: sx,
                    y: sy,
                    vx: a.cos() * spd,
                    vy: a.sin() * spd - 52.0,
                    size: 2.2 + self.next_rand_f32() * 2.4,
                    born_at: now,
                    lifetime: 0.19 + self.next_rand_f32() * 0.14,
                    color,
                });
            }
        }

        if let Some(strip) = self.strips.last_mut() {
            strip.glyphs.push(TypedGlyph {
                ch,
                born_at: now,
                tilt_rad: (r1 - 0.5) * 0.056, // ~±1.6°
                y_jitter: (r2 - 0.5) * 2.2,
                ink_alpha: 0.88 + r3 * 0.12,
            });
            strip.sparks.extend(new_sparks);
            if strip.sparks.len() > MAX_SPARKS_PER_STRIP {
                let excess = strip.sparks.len() - MAX_SPARKS_PER_STRIP;
                strip.sparks.drain(0..excess);
            }
            strip.last_key_at = now;
            strip.caret_flash_at = now;
            strip.accent_color = accent_color;
            // Punchy mechanical carriage recoil!
            strip.recoil_vx -= if ch == ' ' { 140.0 } else { 235.0 };
            strip.recoil_vy += if ch == ' ' { 32.0 } else { 64.0 };
        }

        audio_events.push(if ch == ' ' {
            TypewriterAudioEvent::Key {
                pitch: 0.82 + r4 * 0.06,
                volume: 0.78,
            }
        } else {
            TypewriterAudioEvent::Key {
                pitch: 0.93 + r4 * 0.14,
                volume: 0.92 + r3 * 0.14,
            }
        });

        audio_events
    }

    pub fn backspace(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self.strips.last_mut()?;
        if strip.phase != StripPhase::Typing {
            return None;
        }
        if strip.glyphs.pop().is_some() {
            strip.last_key_at = now;
            strip.caret_flash_at = now;
            strip.recoil_vx += 155.0;
            // Stay Armed when empty so the user can retype without right-clicking again.
            return Some(TypewriterAudioEvent::Key {
                pitch: 0.76,
                volume: 0.70,
            });
        }
        None
    }

    /// Commits the current typing strip (enters Hold or Pinned if hold_mode is active, with a crisp bell *ding!*).
    pub fn commit_line(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let commit_phase = self.committed_phase();
        let strip = self.strips.last_mut()?;
        if strip.phase != StripPhase::Typing || strip.glyphs.is_empty() {
            return None;
        }
        strip.phase = commit_phase;
        strip.phase_started_at = now;
        strip.hold_elapsed = 0.0;
        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
        strip.recoil_vx += 240.0;
        let snap = strip.to_snapshot();
        self.committed_queue.push(snap);
        Some(TypewriterAudioEvent::Bell)
    }

    /// Pins (locks) the active/most recent strip so it stays on screen until dismissed.
    pub fn pin_current(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self.strips.last_mut()?;
        if strip.glyphs.is_empty() {
            return None;
        }
        let was_typing = strip.phase == StripPhase::Typing;
        strip.phase = StripPhase::Pinned;
        strip.phase_started_at = now;
        strip.hold_elapsed = 0.0;
        strip.recoil_vy -= 88.0;
        if was_typing {
            let snap = strip.to_snapshot();
            self.committed_queue.push(snap);
        }
        Some(TypewriterAudioEvent::Bell)
    }

    /// Advances physics, timers, and any auto-typed characters.
    /// Returns audio events and whether a keystroke just landed (for hand micro-tap).
    pub fn update(
        &mut self,
        now: Instant,
        dt: f32,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        screen_h: f32,
        accent_color: [f32; 4],
    ) -> (Vec<TypewriterAudioEvent>, bool) {
        let mut events = Vec::new();
        let mut typed_now = false;

        // Drive auto-type queue if populated (CLI `tinytypehand type "..."`).
        if let Some(due) = self.next_auto_at {
            if now >= due {
                if let Some(item) = self.auto_queue.pop_front() {
                    if item.ch == '\n' {
                        if let Some(ev) = self.commit_line(now) {
                            events.push(ev);
                        }
                    } else {
                        events.extend(self.type_char(
                            item.ch,
                            cursor_x,
                            cursor_y,
                            screen_w,
                            accent_color,
                            now,
                        ));
                        typed_now = true;
                    }
                    self.next_auto_at = self.auto_queue.front().map(|next| now + next.delay);
                } else {
                    self.next_auto_at = None;
                }
            }
        }

        let frames = (dt * 120.0).clamp(0.1, 4.0);
        let width_follow = 1.0 - (1.0 - 0.25_f32).powf(frames);
        let pos_follow = 1.0 - (1.0 - 0.20_f32).powf(frames);
        let caret_follow = 1.0 - (1.0 - 0.36_f32).powf(frames);

        let commit_phase = self.committed_phase();
        let mut newly_committed = Vec::new();
        for strip in &mut self.strips {
            // Spring-smooth ribbon width, position (for stacking/clamping), and caret X.
            let target_w = strip.target_width();
            strip.display_width += (target_w - strip.display_width) * width_follow;
            let (tx, ty) = strip.clamped_target_pos(screen_w, screen_h);
            strip.display_x += (tx - strip.display_x) * pos_follow;
            strip.display_y += (ty - strip.display_y) * pos_follow;

            let target_caret = strip.glyphs.len() as f32 * CELL_ADVANCE_PX;
            strip.caret_x += (target_caret - strip.caret_x) * caret_follow;

            // Damped harmonic oscillator for horizontal & vertical carriage recoil.
            let ax = -420.0 * strip.recoil_x - 27.0 * strip.recoil_vx;
            strip.recoil_vx += ax * dt;
            strip.recoil_x += strip.recoil_vx * dt;

            let ay = -500.0 * strip.recoil_y - 31.0 * strip.recoil_vy;
            strip.recoil_vy += ay * dt;
            strip.recoil_y += strip.recoil_vy * dt;

            // Update impact sparks.
            strip.sparks.retain_mut(|sp| {
                let age = now.duration_since(sp.born_at).as_secs_f32();
                if age >= sp.lifetime {
                    return false;
                }
                sp.vy += 320.0 * dt;
                sp.vx *= (1.0 - 3.4 * dt).max(0.0);
                sp.x += sp.vx * dt;
                sp.y += sp.vy * dt;
                true
            });

            // Hover detection (for hover-to-pause on Holding strips).
            let (rx, ry, rw, rh) = strip.layout_rect(screen_w, screen_h);
            let is_hovered = cursor_x >= rx - 8.0
                && cursor_x <= rx + rw + 8.0
                && cursor_y >= ry - 8.0
                && cursor_y <= ry + rh + 8.0;
            let was_hovered = strip.hovered;
            strip.hovered = is_hovered;

            // Phase transitions.
            match strip.phase {
                StripPhase::Typing => {
                    let idle = now.duration_since(strip.last_key_at).as_secs_f32();
                    if strip.glyphs.is_empty() {
                        // Armed via right-click but nothing typed yet: auto-dismiss after 8.0s.
                        if idle >= 8.0 {
                            strip.phase = StripPhase::Exiting;
                            strip.phase_started_at = now;
                        }
                    } else if idle >= 3.5 {
                        // Generous 3.5s thinking pause before auto-committing into Hold (or Pinned in hold_mode).
                        strip.phase = commit_phase;
                        strip.phase_started_at = now;
                        strip.hold_elapsed = 0.0;
                        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
                        newly_committed.push(strip.to_snapshot());
                    }
                }
                StripPhase::Holding => {
                    if is_hovered {
                        // Pointing at a callout naturally pauses its countdown!
                        // Ensure at least 1.2s grace remains when moving away.
                        let max_elapsed = (strip.hold_duration - 1.2).max(0.0);
                        if strip.hold_elapsed > max_elapsed {
                            strip.hold_elapsed = max_elapsed;
                        }
                    } else {
                        if was_hovered {
                            let max_elapsed = (strip.hold_duration - 1.2).max(0.0);
                            if strip.hold_elapsed > max_elapsed {
                                strip.hold_elapsed = max_elapsed;
                            }
                        }
                        strip.hold_elapsed += dt;
                        if strip.hold_elapsed >= strip.hold_duration {
                            strip.phase = StripPhase::Exiting;
                            strip.phase_started_at = now;
                            events.push(TypewriterAudioEvent::Zip);
                        }
                    }
                }
                StripPhase::Pinned | StripPhase::Exiting => {}
            }
        }

        self.committed_queue.extend(newly_committed);

        self.strips
            .retain(|s| s.phase != StripPhase::Exiting || s.exit_progress(now) < 1.0);

        (events, typed_now)
    }
}

fn compute_hold_secs(len: usize) -> f32 {
    (3.0 + len as f32 * 0.085).clamp(4.0, 9.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_lifecycle_typing_to_exit() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.type_char('H', 400.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.type_char('i', 400.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Typing);

        // After 3.6s idle pause -> Holding.
        let t1 = t0 + Duration::from_millis(3600);
        tw.update(t1, 0.016, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // Advance hold_elapsed past 4.0s (not hovered) -> Exiting (emits Zip).
        let t2 = t1 + Duration::from_secs(5);
        let (evs, _) = tw.update(t2, 4.5, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert_eq!(tw.strips()[0].phase, StripPhase::Exiting);
        assert!(evs.iter().any(|e| matches!(e, TypewriterAudioEvent::Zip)));

        // After exit completes -> pruned.
        let t3 = t2 + Duration::from_millis(600);
        tw.update(t3, 0.016, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert!(tw.strips().is_empty());
    }

    #[test]
    fn hover_pauses_hold_and_right_click_dismisses_pinned() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.right_click_at(300.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.type_char('A', 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        // Backspace empties it but keeps it Armed!
        tw.backspace(t0);
        assert!(tw.has_typing_strip());

        tw.type_char('B', 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // Hover over strip center -> hold_elapsed stays paused.
        let (rx, ry, rw, rh) = tw.strips()[0].layout_rect(1440.0, 900.0);
        let t1 = t0 + Duration::from_secs(1);
        tw.update(
            t1,
            5.0,
            rx + rw * 0.5,
            ry + rh * 0.5,
            1440.0,
            900.0,
            [0.5, 0.3, 1.0, 1.0],
        );
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // Lock it, then right-click directly on it -> Exiting!
        tw.pin_current(t1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);
        let ev = tw.right_click_at(
            rx + rw * 0.5,
            ry + rh * 0.5,
            1440.0,
            900.0,
            [0.5, 0.3, 1.0, 1.0],
            t1,
        );
        assert!(matches!(ev, TypewriterAudioEvent::Zip));
        assert_eq!(tw.strips()[0].phase, StripPhase::Exiting);
    }

    #[test]
    fn smart_word_wrap_stacks_strips() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        let sentence = "The quick brown fox jumps over the lazy dog again";
        for ch in sentence.chars() {
            tw.type_char(ch, 200.0, 500.0, 1000.0, [0.5, 0.3, 1.0, 1.0], t0);
        }
        assert!(tw.strips().len() >= 2, "long sentence should word-wrap into multiple strips");
        // Earlier strip should have been nudged upward to avoid overlap.
        assert!(tw.strips()[0].anchor_y < tw.strips()[1].anchor_y);
    }

    #[test]
    fn hold_mode_pins_existing_and_new_committed_strips() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.type_char('H', 400.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // Turning hold_mode on pins existing Holding strips immediately.
        tw.set_hold_mode(true);
        assert!(tw.hold_mode());
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);

        // Newly typed & committed strip enters Pinned directly.
        tw.type_char('i', 400.0, 520.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);
        assert_eq!(tw.strips()[1].phase, StripPhase::Pinned);

        // Even after a long update, pinned strips never expire.
        let t1 = t0 + Duration::from_secs(30);
        tw.update(t1, 10.0, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert_eq!(tw.strips().len(), 2);

        // Turning hold_mode off keeps existing pinned strips, while new commits enter Holding.
        tw.set_hold_mode(false);
        tw.type_char('!', 400.0, 620.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t1);
        tw.commit_line(t1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);
        assert_eq!(tw.strips()[1].phase, StripPhase::Pinned);
        assert_eq!(tw.strips()[2].phase, StripPhase::Holding);
    }

    #[test]
    fn dismiss_erase_pop_restore_and_export_import_strips() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        for ch in "Alpha".chars() {
            tw.type_char(ch, 300.0, 300.0, 1440.0, [0.9, 0.2, 0.3, 1.0], t0);
        }
        tw.commit_line(t0);
        for ch in "Beta".chars() {
            tw.type_char(ch, 300.0, 480.0, 1440.0, [0.2, 0.8, 0.4, 1.0], t0);
        }
        tw.commit_line(t0);
        assert_eq!(tw.strips().len(), 2);

        // Export & import roundtrip.
        let exported = tw.export_strips();
        assert_eq!(exported.len(), 2);
        assert_eq!(exported[0].text, "Alpha");
        assert_eq!(exported[1].text, "Beta");
        assert!(exported[0].pinned);

        let mut tw2 = TypewriterOverlay::new();
        tw2.import_strips(&exported, t0);
        assert_eq!(tw2.strips().len(), 2);
        assert_eq!(tw2.strips()[0].text(), "Alpha");
        assert_eq!(tw2.strips()[1].text(), "Beta");

        // dismiss_strip_at returns snapshot and transitions to Exiting.
        let (rx, ry, rw, rh) = tw2.strips()[1].layout_rect(1440.0, 900.0);
        let dismissed = tw2
            .dismiss_strip_at(rx + rw * 0.5, ry + rh * 0.5, 1440.0, 900.0, t0)
            .expect("should dismiss Beta");
        assert_eq!(dismissed.text, "Beta");
        assert_eq!(tw2.strips()[1].phase, StripPhase::Exiting);

        // erase_strip_at removes immediately and returns snapshot.
        let (rx0, ry0, rw0, rh0) = tw2.strips()[0].layout_rect(1440.0, 900.0);
        let erased = tw2
            .erase_strip_at(rx0 + rw0 * 0.5, ry0 + rh0 * 0.5, 1440.0, 900.0)
            .expect("should erase Alpha");
        assert_eq!(erased.text, "Alpha");

        // pop_last_strip and restore_strip work cleanly.
        let popped = tw.pop_last_strip().expect("should pop Beta");
        assert_eq!(popped.text, "Beta");
        assert_eq!(tw.strips().len(), 1);
        tw.restore_strip(&popped, t0);
        assert_eq!(tw.strips().len(), 2);
        assert_eq!(tw.strips()[1].text(), "Beta");
    }

    #[test]
    fn drain_committed_strips_captures_auto_typed_and_idle_commits() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();

        // 1. Auto-type with newline commits immediately on '\n'.
        tw.enqueue_text("Hi\n", t0);
        let mut t = t0;
        for _ in 0..5 {
            tw.update(t, 0.016, 400.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
            t += Duration::from_millis(250);
        }
        let committed = tw.drain_committed_strips();
        assert_eq!(committed.len(), 1);
        assert_eq!(committed[0].text, "Hi");
        assert!(tw.drain_committed_strips().is_empty());

        // 2. Manual typing that idles past 3.5s auto-commits and queues a snapshot.
        tw.type_char('O', 500.0, 500.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t);
        tw.type_char('K', 500.0, 500.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t);
        assert!(tw.drain_committed_strips().is_empty());

        let t_idle = t + Duration::from_millis(3600);
        tw.update(t_idle, 0.016, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        let idle_committed = tw.drain_committed_strips();
        assert_eq!(idle_committed.len(), 1);
        assert_eq!(idle_committed[0].text, "OK");
    }
}
