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
            hold_duration: 2.2,
            display_width: STRIP_PAD_X * 2.0 + 28.0,
            recoil_x: 0.0,
            recoil_vx: 0.0,
            recoil_y: 0.0,
            recoil_vy: 0.0,
            caret_x: 0.0,
            caret_flash_at: now,
        }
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
        (now.duration_since(self.phase_started_at).as_secs_f32() / 0.42).clamp(0.0, 1.0)
    }

    /// Remaining hold fraction in `0.0..=1.0` when in `StripPhase::Holding`.
    pub fn hold_remaining(&self, now: Instant) -> f32 {
        if self.phase != StripPhase::Holding {
            return 1.0;
        }
        let elapsed = now.duration_since(self.phase_started_at).as_secs_f32();
        (1.0 - elapsed / self.hold_duration.max(0.1)).clamp(0.0, 1.0)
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
            if p < 0.19 {
                // Snappy mechanical anticipation pull-back before carriage zip.
                let u = p / 0.19;
                let pull = (u * std::f32::consts::FRAC_PI_2).sin();
                dx -= 16.0 * pull;
                rot -= 0.020 * pull;
            } else {
                // Carriage zip! Accelerates right with slight upward lift and tilt.
                let u = (p - 0.19) / 0.81;
                let ease = u * u * u;
                dx += -16.0 + 380.0 * ease;
                dy -= 22.0 * (u * u);
                rot += -0.020 + 0.058 * ease;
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
        }
    }

    pub fn strips(&self) -> &[TypeStrip] {
        &self.strips
    }

    pub fn is_animating(&self) -> bool {
        !self.strips.is_empty() || !self.auto_queue.is_empty()
    }

    pub fn has_typing_strip(&self) -> bool {
        self.strips
            .last()
            .is_some_and(|s| s.phase == StripPhase::Typing)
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
                prev.phase = StripPhase::Holding;
                prev.phase_started_at = now;
                prev.hold_duration = compute_hold_secs(prev.glyphs.len());
                prev.recoil_vx += 160.0;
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
            if strip.glyphs.is_empty() {
                self.strips.pop();
            }
            return Some(TypewriterAudioEvent::Key {
                pitch: 0.76,
                volume: 0.70,
            });
        }
        None
    }

    /// Commits the current typing strip (enters Hold with a crisp carriage-return bell *ding!*).
    pub fn commit_line(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self.strips.last_mut()?;
        if strip.phase != StripPhase::Typing || strip.glyphs.is_empty() {
            return None;
        }
        strip.phase = StripPhase::Holding;
        strip.phase_started_at = now;
        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
        strip.recoil_vx += 240.0;
        Some(TypewriterAudioEvent::Bell)
    }

    /// Pins the active/most recent strip so it stays on screen until cleared.
    pub fn pin_current(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self.strips.last_mut()?;
        if strip.glyphs.is_empty() {
            return None;
        }
        strip.phase = StripPhase::Pinned;
        strip.phase_started_at = now;
        strip.recoil_vy -= 88.0;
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

            // Phase transitions.
            match strip.phase {
                StripPhase::Typing => {
                    if !strip.glyphs.is_empty()
                        && now.duration_since(strip.last_key_at).as_secs_f32() >= 1.25
                    {
                        strip.phase = StripPhase::Holding;
                        strip.phase_started_at = now;
                        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
                    }
                }
                StripPhase::Holding => {
                    if now.duration_since(strip.phase_started_at).as_secs_f32()
                        >= strip.hold_duration
                    {
                        strip.phase = StripPhase::Exiting;
                        strip.phase_started_at = now;
                        events.push(TypewriterAudioEvent::Zip);
                    }
                }
                StripPhase::Pinned | StripPhase::Exiting => {}
            }
        }

        self.strips
            .retain(|s| s.phase != StripPhase::Exiting || s.exit_progress(now) < 1.0);

        (events, typed_now)
    }
}

fn compute_hold_secs(len: usize) -> f32 {
    (1.9 + len as f32 * 0.048).clamp(2.0, 4.4)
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

        // After idle pause -> Holding.
        let t1 = t0 + Duration::from_millis(1300);
        tw.update(t1, 0.016, 400.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // After hold expires -> Exiting (emits Zip).
        let t2 = t1 + Duration::from_secs(4);
        let (evs, _) = tw.update(t2, 0.016, 400.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert_eq!(tw.strips()[0].phase, StripPhase::Exiting);
        assert!(evs.iter().any(|e| matches!(e, TypewriterAudioEvent::Zip)));

        // After exit completes -> pruned.
        let t3 = t2 + Duration::from_millis(500);
        tw.update(t3, 0.016, 400.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        assert!(tw.strips().is_empty());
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
}
