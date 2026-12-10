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

/// Returns `true` for Unicode combining marks, variation selectors, joiners, and skin-tone modifiers
/// that attach to a preceding base character and consume zero horizontal advance cells.
#[inline]
pub fn is_zero_width_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F   // Combining Diacritical Marks
            | 0x1AB0..=0x1AFF // Combining Diacritical Marks Extended
            | 0x1DC0..=0x1DFF // Combining Diacritical Marks Supplement
            | 0x200C..=0x200D // ZWNJ / ZWJ
            | 0x20D0..=0x20FF // Combining Diacritical Marks for Symbols
            | 0xFE00..=0xFE0F // Variation Selectors
            | 0xFE20..=0xFE2F // Combining Half Marks
            | 0xFEFF          // Zero Width No-Break Space / BOM
            | 0x1F3FB..=0x1F3FF // Emoji Fitzpatrick skin-tone modifiers
            | 0xE0100..=0xE01EF // Variation Selectors Supplement
    )
}

/// Returns `true` for East Asian wide characters (CJK/Hangul/Fullwidth) and wide pictographic emoji.
#[inline]
pub fn is_wide_char(ch: char) -> bool {
    if is_zero_width_mark(ch) {
        return false;
    }
    matches!(
        ch as u32,
        0x231A..=0x231B
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x25FD..=0x25FE
            | 0x2600..=0x27BF
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7FF
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFF
    )
}

/// Logical cell width in `CELL_ADVANCE_PX` units: `0.0` for combining/zero-width marks,
/// `2.0` for wide CJK/emoji characters, `1.0` for standard narrow characters.
#[inline]
pub fn char_cell_width(ch: char) -> f32 {
    if is_zero_width_mark(ch) {
        0.0
    } else if is_wide_char(ch) {
        2.0
    } else {
        1.0
    }
}

/// Composes common Latin base + combining diacritical mark pairs into single precomposed NFC chars
/// (handles macOS NFD input/paste cleanly in single-char glyph atlases).
fn compose_nfc(base: char, mark: char) -> Option<char> {
    let composed = match (base, mark) {
        // Acute accent (U+0301)
        ('a', '\u{0301}') => 'á', ('A', '\u{0301}') => 'Á',
        ('c', '\u{0301}') => 'ć', ('C', '\u{0301}') => 'Ć',
        ('e', '\u{0301}') => 'é', ('E', '\u{0301}') => 'É',
        ('i', '\u{0301}') => 'í', ('I', '\u{0301}') => 'Í',
        ('n', '\u{0301}') => 'ń', ('N', '\u{0301}') => 'Ń',
        ('o', '\u{0301}') => 'ó', ('O', '\u{0301}') => 'Ó',
        ('s', '\u{0301}') => 'ś', ('S', '\u{0301}') => 'Ś',
        ('u', '\u{0301}') => 'ú', ('U', '\u{0301}') => 'Ú',
        ('y', '\u{0301}') => 'ý', ('Y', '\u{0301}') => 'Ý',
        ('z', '\u{0301}') => 'ź', ('Z', '\u{0301}') => 'Ź',
        // Grave accent (U+0300)
        ('a', '\u{0300}') => 'à', ('A', '\u{0300}') => 'À',
        ('e', '\u{0300}') => 'è', ('E', '\u{0300}') => 'È',
        ('i', '\u{0300}') => 'ì', ('I', '\u{0300}') => 'Ì',
        ('o', '\u{0300}') => 'ò', ('O', '\u{0300}') => 'Ò',
        ('u', '\u{0300}') => 'ù', ('U', '\u{0300}') => 'Ù',
        // Circumflex (U+0302)
        ('a', '\u{0302}') => 'â', ('A', '\u{0302}') => 'Â',
        ('e', '\u{0302}') => 'ê', ('E', '\u{0302}') => 'Ê',
        ('i', '\u{0302}') => 'î', ('I', '\u{0302}') => 'Î',
        ('o', '\u{0302}') => 'ô', ('O', '\u{0302}') => 'Ô',
        ('u', '\u{0302}') => 'û', ('U', '\u{0302}') => 'Û',
        // Tilde (U+0303)
        ('a', '\u{0303}') => 'ã', ('A', '\u{0303}') => 'Ã',
        ('n', '\u{0303}') => 'ñ', ('N', '\u{0303}') => 'Ñ',
        ('o', '\u{0303}') => 'õ', ('O', '\u{0303}') => 'Õ',
        // Diaeresis / Umlaut (U+0308)
        ('a', '\u{0308}') => 'ä', ('A', '\u{0308}') => 'Ä',
        ('e', '\u{0308}') => 'ë', ('E', '\u{0308}') => 'Ë',
        ('i', '\u{0308}') => 'ï', ('I', '\u{0308}') => 'Ï',
        ('o', '\u{0308}') => 'ö', ('O', '\u{0308}') => 'Ö',
        ('u', '\u{0308}') => 'ü', ('U', '\u{0308}') => 'Ü',
        ('y', '\u{0308}') => 'ÿ', ('Y', '\u{0308}') => 'Ÿ',
        // Ring above (U+030A), Cedilla (U+0327), Ogonek (U+0328), Dot above (U+0307), Caron (U+030C)
        ('a', '\u{030A}') => 'å', ('A', '\u{030A}') => 'Å',
        ('c', '\u{0327}') => 'ç', ('C', '\u{0327}') => 'Ç',
        ('a', '\u{0328}') => 'ą', ('A', '\u{0328}') => 'Ą',
        ('e', '\u{0328}') => 'ę', ('E', '\u{0328}') => 'Ę',
        ('z', '\u{0307}') => 'ż', ('Z', '\u{0307}') => 'Ż',
        ('c', '\u{030C}') => 'č', ('C', '\u{030C}') => 'Č',
        ('s', '\u{030C}') => 'š', ('S', '\u{030C}') => 'Š',
        ('z', '\u{030C}') => 'ž', ('Z', '\u{030C}') => 'Ž',
        ('r', '\u{030C}') => 'ř', ('R', '\u{030C}') => 'Ř',
        ('e', '\u{030C}') => 'ě', ('E', '\u{030C}') => 'Ě',
        ('l', '\u{0335}') => 'ł', ('L', '\u{0335}') => 'Ł',
        _ => return None,
    };
    Some(composed)
}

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
    /// Visual scale multiplier (`0.65..=1.5`, default `1.0`).
    pub font_scale: f32,
    /// Whether all text in this active typing strip is currently selected (`Cmd+A` / `Ctrl+A`).
    pub selected_all: bool,
}

impl TypeStrip {
    fn new(
        anchor_x: f32,
        anchor_y: f32,
        accent_color: [f32; 4],
        font_scale: f32,
        now: Instant,
    ) -> Self {
        let scale = if font_scale.is_finite() {
            font_scale.clamp(0.65, 1.5)
        } else {
            1.0
        };
        let ax = sanitize_f32(anchor_x, STRIP_MARGIN_X + 40.0);
        let ay = sanitize_f32(anchor_y, MIN_STRIP_Y + 40.0);
        let accent = [
            sanitize_f32(accent_color[0], 0.5).clamp(0.0, 1.0),
            sanitize_f32(accent_color[1], 0.5).clamp(0.0, 1.0),
            sanitize_f32(accent_color[2], 1.0).clamp(0.0, 1.0),
            sanitize_f32(accent_color[3], 1.0).clamp(0.0, 1.0),
        ];
        Self {
            glyphs: Vec::new(),
            sparks: Vec::new(),
            anchor_x: ax,
            anchor_y: ay,
            display_x: ax,
            display_y: ay,
            accent_color: accent,
            created_at: now,
            last_key_at: now,
            phase: StripPhase::Typing,
            phase_started_at: now,
            hold_duration: 4.0,
            hold_elapsed: 0.0,
            hovered: false,
            display_width: (STRIP_PAD_X * 2.0 + 28.0) * scale,
            recoil_x: 0.0,
            recoil_vx: 0.0,
            recoil_y: 0.0,
            recoil_vy: 0.0,
            caret_x: 0.0,
            caret_flash_at: now,
            font_scale: scale,
            selected_all: false,
        }
    }

    #[inline]
    pub fn font_size_px(&self) -> f32 {
        FONT_SIZE_PX * self.font_scale
    }

    #[inline]
    pub fn cell_advance_px(&self) -> f32 {
        CELL_ADVANCE_PX * self.font_scale
    }

    #[inline]
    pub fn pad_x(&self) -> f32 {
        STRIP_PAD_X * self.font_scale
    }

    #[inline]
    pub fn pad_y(&self) -> f32 {
        STRIP_PAD_Y * self.font_scale
    }

    #[inline]
    pub fn strip_height(&self) -> f32 {
        STRIP_HEIGHT * self.font_scale
    }

    pub fn text(&self) -> String {
        self.glyphs.iter().map(|g| g.ch).collect()
    }

    pub fn to_snapshot(&self) -> StripSnapshot {
        StripSnapshot {
            text: self.text(),
            anchor_x: self.anchor_x,
            anchor_y: self.anchor_y,
            font_size: self.font_size_px(),
            accent_color: self.accent_color,
            pinned: self.phase == StripPhase::Pinned,
        }
    }

    pub fn from_snapshot(snap: &StripSnapshot, now: Instant) -> Self {
        let ax = sanitize_f32(snap.anchor_x, STRIP_MARGIN_X + 40.0);
        let ay = sanitize_f32(snap.anchor_y, MIN_STRIP_Y + 40.0);
        let accent = [
            sanitize_f32(snap.accent_color[0], 0.5).clamp(0.0, 1.0),
            sanitize_f32(snap.accent_color[1], 0.5).clamp(0.0, 1.0),
            sanitize_f32(snap.accent_color[2], 1.0).clamp(0.0, 1.0),
            sanitize_f32(snap.accent_color[3], 1.0).clamp(0.0, 1.0),
        ];
        let scale = if snap.font_size.is_finite() && snap.font_size > 0.0 {
            (snap.font_size / FONT_SIZE_PX).clamp(0.65, 1.5)
        } else {
            1.0
        };
        let mut strip = Self::new(ax, ay, accent, scale, now);
        // Backdate `born_at` slightly so restored strips appear settled immediately without slam-pop.
        let settled = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
        strip.created_at = settled;
        strip.last_key_at = settled;
        strip.phase_started_at = now;
        for ch in snap.text.chars() {
            let ch = if ch == '\t' { ' ' } else { ch };
            if ch.is_control() {
                continue;
            }
            if is_zero_width_mark(ch) {
                if let Some(last) = strip.glyphs.last_mut() {
                    if let Some(composed) = compose_nfc(last.ch, ch) {
                        last.ch = composed;
                        continue;
                    }
                }
            }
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
        strip.caret_x = strip.visual_cell_units() * strip.cell_advance_px();
        strip
    }

    /// Total visual width of the strip's glyphs in monospace cell units
    /// (`0.0` for combining/zero-width marks, `2.0` for wide CJK/emoji, `1.0` otherwise).
    pub fn visual_cell_units(&self) -> f32 {
        self.glyphs.iter().map(|g| char_cell_width(g.ch)).sum()
    }

    /// Logical horizontal offset (px) from strip text start to glyph `idx`.
    pub fn glyph_offset_x(&self, idx: usize) -> f32 {
        let adv = self.cell_advance_px();
        self.glyphs
            .iter()
            .take(idx)
            .map(|g| char_cell_width(g.ch) * adv)
            .sum()
    }

    pub fn target_width(&self) -> f32 {
        let cells = self.visual_cell_units().max(1.0);
        let caret_extra = if self.phase == StripPhase::Typing {
            16.0 * self.font_scale
        } else {
            0.0
        };
        self.pad_x() * 2.0 + cells * self.cell_advance_px() + caret_extra
    }

    fn clamped_target_pos(&self, screen_w: f32, screen_h: f32) -> (f32, f32) {
        let sw = sanitize_screen_dim(screen_w, 1440.0);
        let sh = sanitize_screen_dim(screen_h, 900.0);
        let w = sanitize_f32(self.display_width, self.target_width()).max(self.pad_x() * 2.0);
        let h = self.strip_height();
        let max_x = (sw - w - STRIP_MARGIN_X).max(STRIP_MARGIN_X);
        let max_y = (sh - h - 104.0).max(MIN_STRIP_Y);
        let x = sanitize_f32(self.anchor_x, STRIP_MARGIN_X).clamp(STRIP_MARGIN_X, max_x);
        let y = sanitize_f32(self.anchor_y, MIN_STRIP_Y).clamp(MIN_STRIP_Y, max_y);
        (x, y)
    }

    /// Returns `(left_x, top_y, width, height)` smoothly clamped inside the screen.
    pub fn layout_rect(&self, screen_w: f32, screen_h: f32) -> (f32, f32, f32, f32) {
        let sw = sanitize_screen_dim(screen_w, 1440.0);
        let sh = sanitize_screen_dim(screen_h, 900.0);
        let w = sanitize_f32(self.display_width, self.target_width()).max(self.pad_x() * 2.0);
        let h = self.strip_height();
        let max_x = (sw - w - STRIP_MARGIN_X).max(STRIP_MARGIN_X);
        let max_y = (sh - h - 104.0).max(MIN_STRIP_Y);
        let x = sanitize_f32(self.display_x, STRIP_MARGIN_X).clamp(STRIP_MARGIN_X, max_x);
        let y = sanitize_f32(self.display_y, MIN_STRIP_Y).clamp(MIN_STRIP_Y, max_y);
        (x, y, w, h)
    }

    /// Exit progress in `0.0..=1.0` when in `StripPhase::Exiting`.
    pub fn exit_progress(&self, now: Instant) -> f32 {
        if self.phase != StripPhase::Exiting {
            return 0.0;
        }
        (now.saturating_duration_since(self.phase_started_at)
            .as_secs_f32()
            / 0.50)
            .clamp(0.0, 1.0)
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
        let born_age = now.saturating_duration_since(self.created_at).as_secs_f32();
        let intro_alpha = (born_age / 0.075).clamp(0.0, 1.0);
        let intro_y = if born_age < 0.18 {
            let t = 1.0 - born_age / 0.18;
            t * t * 14.0
        } else {
            0.0
        };

        let mut dx = sanitize_f32(self.recoil_x, 0.0);
        let mut dy = sanitize_f32(self.recoil_y, 0.0) + intro_y;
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
        let Some(g) = self.glyphs.get(idx) else {
            return (0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0);
        };
        let age = now.saturating_duration_since(g.born_at).as_secs_f32();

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
                rot += 0.14 * lift * if idx.is_multiple_of(2) { 1.0 } else { -1.0 };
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
    font_scale: f32,
    dragging: Option<(usize, f32, f32)>, // (strip_index, grab_offset_x, grab_offset_y)
    committed_queue: Vec<StripSnapshot>,
    last_screen: Option<(f32, f32)>,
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
            font_scale: 1.0,
            dragging: None,
            committed_queue: Vec::new(),
            last_screen: None,
        }
    }

    pub fn font_scale(&self) -> f32 {
        self.font_scale
    }

    pub fn set_font_scale(&mut self, scale: f32) {
        if scale.is_finite() {
            self.font_scale = scale.clamp(0.65, 1.5);
        }
    }

    pub fn is_dragging_strip(&self) -> bool {
        self.dragging.is_some()
    }

    /// Starts dragging the topmost strip under `(x, y)` so presenters can reposition labels live.
    pub fn begin_drag_strip_at(&mut self, x: f32, y: f32, screen_w: f32, screen_h: f32) -> bool {
        let Some(idx) = self.hit_test_strip(x, y, screen_w, screen_h) else {
            return false;
        };
        let (rx, ry, _, _) = self.strips[idx].layout_rect(screen_w, screen_h);
        self.dragging = Some((idx, x - rx, y - ry));
        true
    }

    /// Updates the dragged strip position to follow cursor `(x, y)`.
    pub fn drag_strip_to(&mut self, x: f32, y: f32, screen_w: f32, screen_h: f32) -> bool {
        let Some((idx, ox, oy)) = self.dragging else {
            return false;
        };
        let Some(strip) = self.strips.get_mut(idx) else {
            self.dragging = None;
            return false;
        };
        strip.anchor_x = x - ox;
        strip.anchor_y = y - oy;
        let (tx, ty) = strip.clamped_target_pos(screen_w, screen_h);
        strip.anchor_x = tx;
        strip.anchor_y = ty;
        strip.display_x = tx;
        strip.display_y = ty;
        strip.hold_elapsed = 0.0;
        true
    }

    pub fn end_drag_strip(&mut self) -> bool {
        self.dragging.take().is_some()
    }

    /// Removes the strip at `idx` while keeping any active `dragging` strip index synchronized.
    fn remove_strip_at(&mut self, idx: usize) -> TypeStrip {
        if let Some((drag_idx, ox, oy)) = self.dragging {
            if drag_idx == idx {
                self.dragging = None;
            } else if drag_idx > idx {
                self.dragging = Some((drag_idx - 1, ox, oy));
            }
        }
        self.strips.remove(idx)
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

    fn strip_is_physically_settling(&self, s: &TypeStrip, now: Instant) -> bool {
        let (tx, ty) = match self.last_screen {
            Some((sw, sh)) => s.clamped_target_pos(sw, sh),
            None => (s.anchor_x, s.anchor_y),
        };
        !s.sparks.is_empty()
            || now.saturating_duration_since(s.created_at).as_secs_f32() < 0.25
            || now.saturating_duration_since(s.last_key_at).as_secs_f32() < 0.35
            || now.saturating_duration_since(s.phase_started_at).as_secs_f32() < 0.35
            || s.recoil_x.abs() > 0.05
            || s.recoil_y.abs() > 0.05
            || s.recoil_vx.abs() > 0.5
            || s.recoil_vy.abs() > 0.5
            || (s.display_x - tx).abs() > 0.15
            || (s.display_y - ty).abs() > 0.15
            || (s.display_width - s.target_width()).abs() > 0.15
    }

    pub fn is_animating(&self) -> bool {
        if !self.auto_queue.is_empty() {
            return true;
        }
        let now = Instant::now();
        self.strips.iter().any(|s| match s.phase {
            StripPhase::Typing | StripPhase::Exiting => true,
            // While hovering a settled Holding strip, its countdown fuse is paused and its
            // border/accent are static — avoid spinning 120 Hz GPU redraws until unhovered.
            StripPhase::Holding => !s.hovered || self.strip_is_physically_settling(s, now),
            StripPhase::Pinned => self.strip_is_physically_settling(s, now),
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
        let mut pop_empty_tail = false;
        if let Some(last) = self.strips.last_mut() {
            if last.phase == StripPhase::Typing {
                if last.glyphs.is_empty() {
                    pop_empty_tail = true;
                } else {
                    last.phase = commit_phase;
                    last.selected_all = false;
                    last.phase_started_at = now;
                    last.hold_elapsed = 0.0;
                    last.hold_duration = compute_hold_secs(last.glyphs.len());
                    last.recoil_vx += 180.0;
                    committed_snap = Some(last.to_snapshot());
                    audio = TypewriterAudioEvent::Bell;
                }
            }
        }
        if pop_empty_tail && !self.strips.is_empty() {
            let last_idx = self.strips.len() - 1;
            let _ = self.remove_strip_at(last_idx);
        }
        if let Some(snap) = committed_snap {
            self.committed_queue.push(snap);
        }
        let sw = sanitize_screen_dim(screen_w, 1440.0);
        let sh = sanitize_screen_dim(screen_h, 900.0);
        self.last_screen = Some((sw, sh));
        let cx = sanitize_f32(cursor_x, sw * 0.5);
        let cy = sanitize_f32(cursor_y, sh * 0.5);
        let (ax, ay) = self.strip_anchor_for_cursor(cx, cy);
        let final_ay = self.make_room_for_new_strip(ax, ay);
        let mut strip = TypeStrip::new(ax, final_ay, accent_color, self.font_scale, now);
        let (tx, ty) = strip.clamped_target_pos(sw, sh);
        strip.display_x = tx;
        strip.display_y = ty;
        self.strips.push(strip);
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
            let last_idx = self.strips.len() - 1;
            let _ = self.remove_strip_at(last_idx);
            None
        } else {
            last.phase = commit_phase;
            last.selected_all = false;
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
        let strip = self.remove_strip_at(idx);
        if strip.glyphs.is_empty() {
            None
        } else {
            Some(strip.to_snapshot())
        }
    }

    /// Removes and returns the most recent non-exiting, non-empty strip as a `StripSnapshot` (for undo).
    pub fn pop_last_strip(&mut self) -> Option<StripSnapshot> {
        let idx = self
            .strips
            .iter()
            .rposition(|s| s.phase != StripPhase::Exiting && !s.glyphs.is_empty())?;
        let strip = self.remove_strip_at(idx);
        Some(strip.to_snapshot())
    }

    /// Removes the most recent non-exiting strip matching `snapshot` (preferring exact anchor match,
    /// falling back to matching text & X in case platen stacking nudged `anchor_y`),
    /// returning `true` if a matching strip was found and removed.
    pub fn remove_matching_strip(&mut self, snapshot: &StripSnapshot) -> bool {
        if let Some(idx) = self.strips.iter().rposition(|s| {
            s.phase != StripPhase::Exiting
                && (s.anchor_x - snapshot.anchor_x).abs() < 1.0
                && (s.anchor_y - snapshot.anchor_y).abs() < 1.0
                && s.text() == snapshot.text
        }) {
            let _ = self.remove_strip_at(idx);
            return true;
        }
        if let Some(idx) = self.strips.iter().rposition(|s| {
            s.phase != StripPhase::Exiting
                && (s.anchor_x - snapshot.anchor_x).abs() < 1.0
                && s.text() == snapshot.text
        }) {
            let _ = self.remove_strip_at(idx);
            return true;
        }
        false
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
        let mut strip = TypeStrip::from_snapshot(&adjusted, now);
        if let Some((sw, sh)) = self.last_screen {
            let (tx, ty) = strip.clamped_target_pos(sw, sh);
            strip.display_x = tx;
            strip.display_y = ty;
        }
        self.strips.push(strip);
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
                let mut adjusted = snap.clone();
                if self.hold_mode {
                    adjusted.pinned = true;
                }
                let mut strip = TypeStrip::from_snapshot(&adjusted, now);
                if let Some((sw, sh)) = self.last_screen {
                    let (tx, ty) = strip.clamped_target_pos(sw, sh);
                    strip.display_x = tx;
                    strip.display_y = ty;
                }
                self.strips.push(strip);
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
            let last_idx = self.strips.len() - 1;
            let _ = self.remove_strip_at(last_idx);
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
        self.dragging = None;
        self.committed_queue.clear();
    }

    fn next_rand_f32(&mut self) -> f32 {
        self.rng_state ^= self.rng_state << 13;
        self.rng_state ^= self.rng_state >> 17;
        self.rng_state ^= self.rng_state << 5;
        (self.rng_state & 0x00FF_FFFF) as f32 / 16_777_215.0
    }

    /// Enqueues a string to be automatically typed with realistic mechanical cadence
    /// (used by `tappy type "..."`).
    pub fn enqueue_text(&mut self, text: &str, now: Instant) {
        let mut chars = text.chars().peekable();
        while let Some(raw_ch) = chars.next() {
            let ch = match raw_ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                    }
                    '\n'
                }
                '\t' => ' ',
                c if c != '\n' && c.is_control() => continue,
                c => c,
            };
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
        if !self.auto_queue.is_empty() && self.next_auto_at.is_none() {
            self.next_auto_at = Some(now);
        }
    }

    /// Computes max characters per strip based on current screen width (~72% of screen) at 1.0x scale.
    #[cfg_attr(not(test), allow(dead_code))]
    fn max_chars_for_screen(screen_w: f32) -> usize {
        Self::max_chars_for_screen_scaled(screen_w, 1.0)
    }

    /// Computes max characters per strip for a given screen width and font scale (~72% of screen).
    fn max_chars_for_screen_scaled(screen_w: f32, font_scale: f32) -> usize {
        let sw = sanitize_screen_dim(screen_w, 1440.0);
        let scale = if font_scale.is_finite() {
            font_scale.clamp(0.65, 1.5)
        } else {
            1.0
        };
        let cell_adv = CELL_ADVANCE_PX * scale;
        let pad_x = STRIP_PAD_X * scale;
        let min_chars = (16.0 / scale).round().clamp(10.0, 22.0) as usize;
        let max_chars = (44.0 / scale).round().clamp(20.0, 64.0) as usize;
        let usable = (sw * 0.72 - pad_x * 2.0 - 16.0 * scale).max(cell_adv * min_chars as f32);
        ((usable / cell_adv).floor() as usize).clamp(min_chars, max_chars)
    }

    /// Places a newly opened typewriter strip directly where the hand is pointing so the
    /// blinking caret / first character aligns with `(cursor_x, cursor_y)`.
    fn strip_anchor_for_cursor(&self, cursor_x: f32, cursor_y: f32) -> (f32, f32) {
        let strip_h = STRIP_HEIGHT * self.font_scale;
        let pad_x = STRIP_PAD_X * self.font_scale;
        let ax = (cursor_x - pad_x).max(STRIP_MARGIN_X);
        let ay = (cursor_y - strip_h * 0.5).max(MIN_STRIP_Y);
        (ax, ay)
    }

    /// Makes room for a newly spawned strip at `(ax, ay)` by cascading colliding non-exiting strips
    /// upward like a typewriter platen. If cascading upward would push strips off the top edge,
    /// places the new strip cleanly below the colliding stack instead.
    /// Returns the resolved `anchor_y` for the new strip.
    fn make_room_for_new_strip(&mut self, ax: f32, ay: f32) -> f32 {
        // Evict oldest non-pinned strip if we're at capacity.
        while self.strips.len() >= MAX_ACTIVE_STRIPS {
            if let Some(pos) = self
                .strips
                .iter()
                .position(|s| s.phase != StripPhase::Pinned)
            {
                let _ = self.remove_strip_at(pos);
            } else {
                let _ = self.remove_strip_at(0);
            }
        }

        let new_h = STRIP_HEIGHT * self.font_scale;
        let base_step = new_h + STRIP_GAP_Y;
        // Dry-run the upward cascade to see which strips collide and whether they'd stay on-screen.
        let mut colliding: Vec<(usize, f32)> = Vec::new();
        let mut cursor_y = ay;
        let mut cursor_h = new_h;
        let mut lowest_colliding_bottom = ay + new_h;
        for (idx, s) in self.strips.iter().enumerate().rev() {
            if s.phase == StripPhase::Exiting {
                continue;
            }
            let s_h = s.strip_height();
            let pair_step = s_h.max(cursor_h) + STRIP_GAP_Y;
            let overlap_y = (s.anchor_y - cursor_y).abs() < pair_step - 0.5;
            let overlap_x = (s.anchor_x - ax).abs() < s.display_width.max(320.0);
            if overlap_y && overlap_x {
                if colliding.is_empty() {
                    lowest_colliding_bottom = s.anchor_y + s_h;
                }
                let next_y = cursor_y - (s_h + STRIP_GAP_Y);
                colliding.push((idx, next_y));
                cursor_y = next_y;
                cursor_h = s_h;
            }
        }

        if colliding.is_empty() {
            return ay;
        }

        let topmost_new_y = colliding.last().map(|&(_, y)| y).unwrap_or(ay);
        if topmost_new_y >= MIN_STRIP_Y {
            for (idx, new_y) in colliding {
                self.strips[idx].anchor_y = new_y;
            }
            ay
        } else {
            // Near the top edge: keep existing strips readable and stack the new strip below
            // any occupied rows at overlapping X so strips never pile on top of each other.
            let mut candidate_y = lowest_colliding_bottom + STRIP_GAP_Y;
            for _ in 0..MAX_ACTIVE_STRIPS {
                let blocker_bottom = self
                    .strips
                    .iter()
                    .filter(|s| {
                        s.phase != StripPhase::Exiting
                            && (s.anchor_x - ax).abs() < s.display_width.max(320.0)
                            && candidate_y < s.anchor_y + s.strip_height() + STRIP_GAP_Y - 0.5
                            && candidate_y + new_h + STRIP_GAP_Y - 0.5 > s.anchor_y
                    })
                    .map(|s| s.anchor_y + s.strip_height())
                    .fold(None::<f32>, |acc, b| Some(acc.map_or(b, |a| a.max(b))));
                if let Some(bottom) = blocker_bottom {
                    candidate_y = (bottom + STRIP_GAP_Y).max(candidate_y + base_step);
                } else {
                    break;
                }
            }
            candidate_y
        }
    }

    /// Pastes a multi-character / multi-line string immediately at `(cursor_x, cursor_y)`,
    /// normalizing `\r\n`, tabs, and control characters cleanly.
    pub fn paste_text(
        &mut self,
        text: &str,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        accent_color: [f32; 4],
        now: Instant,
    ) -> Vec<TypewriterAudioEvent> {
        let mut events = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(raw_ch) = chars.next() {
            if raw_ch == '\r' {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                if let Some(ev) = self.commit_line(now) {
                    events.push(ev);
                }
                continue;
            }
            events.extend(self.type_char(raw_ch, cursor_x, cursor_y, screen_w, accent_color, now));
        }
        events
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
        if ch == '\n' {
            return self.commit_line(now).into_iter().collect();
        }
        if ch == '\r' {
            return Vec::new();
        }
        let ch = if ch == '\t' { ' ' } else { ch };
        if ch.is_control() {
            return Vec::new();
        }

        // Typing any printable character while all text is selected replaces the selection.
        if let Some(strip) = self
            .strips
            .last_mut()
            .filter(|s| s.phase == StripPhase::Typing && s.selected_all)
        {
            strip.glyphs.clear();
            strip.selected_all = false;
            strip.caret_x = 0.0;
        }

        let sw = sanitize_screen_dim(screen_w, 1440.0);
        let cx = sanitize_f32(cursor_x, sw * 0.5);
        let cy = sanitize_f32(cursor_y, 450.0);
        let mut audio_events = Vec::new();
        let active_scale = self
            .strips
            .last()
            .filter(|s| s.phase == StripPhase::Typing)
            .map(|s| s.font_scale)
            .unwrap_or(self.font_scale);
        let max_chars = Self::max_chars_for_screen_scaled(sw, active_scale);

        // If a combining/zero-width mark arrives while typing on an existing strip, compose NFC
        // in-place when possible or attach without triggering a line wrap.
        let is_zw_mark = is_zero_width_mark(ch);
        if is_zw_mark {
            if let Some(strip) = self
                .strips
                .last_mut()
                .filter(|s| s.phase == StripPhase::Typing && !s.glyphs.is_empty())
            {
                if let Some(last) = strip.glyphs.last_mut() {
                    if let Some(composed) = compose_nfc(last.ch, ch) {
                        last.ch = composed;
                        last.born_at = now;
                        strip.last_key_at = now;
                        strip.caret_flash_at = now;
                        strip.accent_color = accent_color;
                        return audio_events;
                    }
                }
                strip.glyphs.push(TypedGlyph {
                    ch,
                    born_at: now,
                    tilt_rad: 0.0,
                    y_jitter: 0.0,
                    ink_alpha: 0.96,
                });
                strip.last_key_at = now;
                strip.caret_flash_at = now;
                strip.accent_color = accent_color;
                return audio_events;
            }
        }

        let incoming_cells = char_cell_width(ch);
        let need_wrap = !is_zw_mark
            && self.strips.last().is_some_and(|s| {
                s.phase == StripPhase::Typing
                    && !s.glyphs.is_empty()
                    && (s.visual_cell_units() >= max_chars as f32
                        || s.visual_cell_units() + incoming_cells > max_chars as f32)
            });

        let need_new = match self.strips.last() {
            Some(s) if s.phase == StripPhase::Typing => need_wrap,
            _ => true,
        };

        let mut carried_word: Vec<TypedGlyph> = Vec::new();

        if need_wrap {
            // Smart word wrap: carry the trailing partial word onto the next strip if there's whitespace
            // preceded by non-whitespace (so the wrapped line never becomes an empty ghost strip).
            let commit_phase = self.committed_phase();
            let mut wrapped_snap: Option<StripSnapshot> = None;
            if let Some(prev) = self.strips.last_mut() {
                if !ch.is_whitespace() {
                    if let Some(space_idx) =
                        prev.glyphs.iter().rposition(|g| g.ch.is_whitespace())
                    {
                        let tail_len = prev.glyphs.len() - space_idx - 1;
                        let has_prefix_content = prev.glyphs[..space_idx]
                            .iter()
                            .any(|g| !g.ch.is_whitespace());
                        if tail_len > 0 && tail_len <= max_chars / 2 && has_prefix_content {
                            carried_word = prev.glyphs.split_off(space_idx + 1);
                            // Trim all trailing whitespace on the wrapped line.
                            while prev.glyphs.last().is_some_and(|g| g.ch.is_whitespace()) {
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
                    self.strip_anchor_for_cursor(cx, cy)
                }
            } else {
                self.strip_anchor_for_cursor(cx, cy)
            };

            let final_ay = self.make_room_for_new_strip(ax, ay);
            let mut strip = TypeStrip::new(ax, final_ay, accent_color, self.font_scale, now);
            if !carried_word.is_empty() {
                strip.glyphs = carried_word;
                strip.display_width = strip.target_width();
                strip.caret_x = strip.visual_cell_units() * strip.cell_advance_px();
            }
            if let Some((_, sh)) = self.last_screen {
                let (tx, ty) = strip.clamped_target_pos(sw, sh);
                strip.display_x = tx;
                strip.display_y = ty;
            }
            self.strips.push(strip);

            // If we just wrapped on whitespace, skip leading space on the new line.
            if need_wrap && ch.is_whitespace() {
                return audio_events;
            }
        }

        let r1 = self.next_rand_f32();
        let r2 = self.next_rand_f32();
        let r3 = self.next_rand_f32();
        let r4 = self.next_rand_f32();

        // Spawn 8 crisp micro ink-sparks on non-whitespace strikes.
        let mut new_sparks = Vec::new();
        if !ch.is_whitespace() && !is_zw_mark {
            let (cell_offset, pad_x, pad_y, cell_adv, font_px) = self
                .strips
                .last()
                .map(|s| {
                    (
                        s.visual_cell_units(),
                        s.pad_x(),
                        s.pad_y(),
                        s.cell_advance_px(),
                        s.font_size_px(),
                    )
                })
                .unwrap_or((0.0, STRIP_PAD_X, STRIP_PAD_Y, CELL_ADVANCE_PX, FONT_SIZE_PX));
            let sx = pad_x + (cell_offset + char_cell_width(ch) * 0.5) * cell_adv;
            let sy = pad_y + font_px * 0.52;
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

    /// Selects all text in the currently active typing strip (`Cmd+A` / `Ctrl+A`).
    /// Returns `true` if there was non-empty text to select.
    pub fn select_all(&mut self, now: Instant) -> bool {
        let Some(strip) = self
            .strips
            .last_mut()
            .filter(|s| s.phase == StripPhase::Typing && !s.glyphs.is_empty())
        else {
            return false;
        };
        strip.selected_all = true;
        strip.last_key_at = now;
        strip.caret_flash_at = now;
        true
    }

    /// Deletes the last visible grapheme cluster (combining marks, variation selectors, and ZWJ
    /// sequences together with their base character in a single backspace), or clears the entire
    /// strip when all text is selected via `select_all`.
    pub fn backspace(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self.strips.last_mut()?;
        if strip.phase != StripPhase::Typing || strip.glyphs.is_empty() {
            return None;
        }
        if strip.selected_all {
            strip.glyphs.clear();
            strip.selected_all = false;
            strip.caret_x = 0.0;
            strip.last_key_at = now;
            strip.caret_flash_at = now;
            strip.recoil_vx += 210.0;
            return Some(TypewriterAudioEvent::Zip);
        }
        let mut removed_any = false;
        loop {
            // First strip any trailing combining marks / variation selectors / skin-tone modifiers.
            while strip
                .glyphs
                .last()
                .is_some_and(|g| is_zero_width_mark(g.ch))
            {
                strip.glyphs.pop();
                removed_any = true;
            }
            // Pop the base character beneath those marks.
            if strip.glyphs.pop().is_some() {
                removed_any = true;
            }
            // If a ZWJ immediately precedes the removed base char, pop the ZWJ and keep deleting
            // the joined cluster so emoji ZWJ sequences erase in one backspace.
            if strip.glyphs.last().is_some_and(|g| g.ch == '\u{200D}') {
                strip.glyphs.pop();
                continue;
            }
            break;
        }
        if removed_any {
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
        strip.selected_all = false;
        strip.phase_started_at = now;
        strip.hold_elapsed = 0.0;
        strip.hold_duration = compute_hold_secs(strip.glyphs.len());
        strip.recoil_vx += 240.0;
        let snap = strip.to_snapshot();
        self.committed_queue.push(snap);
        Some(TypewriterAudioEvent::Bell)
    }

    /// Pins (locks) the active/most recent non-exiting, non-empty strip so it stays on screen until dismissed.
    pub fn pin_current(&mut self, now: Instant) -> Option<TypewriterAudioEvent> {
        let strip = self
            .strips
            .iter_mut()
            .rev()
            .find(|s| s.phase != StripPhase::Exiting && !s.glyphs.is_empty())?;
        let was_typing = strip.phase == StripPhase::Typing;
        strip.phase = StripPhase::Pinned;
        strip.selected_all = false;
        strip.phase_started_at = now;
        strip.hold_elapsed = 0.0;
        strip.recoil_vy -= 88.0;
        if was_typing {
            let snap = strip.to_snapshot();
            self.committed_queue.push(snap);
        }
        Some(TypewriterAudioEvent::Bell)
    }

    /// Advances physics, timers, and any auto-typed characters using a `TypewriterFrame` bundle.
    /// Returns audio events and whether a keystroke just landed (for hand micro-tap).
    pub fn update_frame(&mut self, frame: TypewriterFrame) -> (Vec<TypewriterAudioEvent>, bool) {
        let TypewriterFrame {
            now,
            dt,
            cursor_x,
            cursor_y,
            screen_w,
            screen_h,
            accent_color,
        } = frame;
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        let screen_w = sanitize_screen_dim(screen_w, 1440.0);
        let screen_h = sanitize_screen_dim(screen_h, 900.0);
        let cursor_x = sanitize_f32(cursor_x, -1000.0);
        let cursor_y = sanitize_f32(cursor_y, -1000.0);
        self.last_screen = Some((screen_w, screen_h));

        let mut events = Vec::new();
        let mut typed_now = false;

        // Drive auto-type queue if populated (CLI `tappy type "..."`).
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

        let frames = (dt * 120.0).clamp(0.0, 4.0);
        let width_follow = 1.0 - (1.0 - 0.25_f32).powf(frames);
        let pos_follow = 1.0 - (1.0 - 0.20_f32).powf(frames);
        let caret_follow = 1.0 - (1.0 - 0.36_f32).powf(frames);
        let spark_dt = dt.min(0.05);
        let spark_drag = (-3.4 * spark_dt).exp();

        let commit_phase = self.committed_phase();
        let mut newly_committed = Vec::new();
        for strip in &mut self.strips {
            // Spring-smooth ribbon width, position (for stacking/clamping), and caret X.
            let target_w = strip.target_width();
            if !strip.display_width.is_finite() {
                strip.display_width = target_w;
            }
            strip.display_width += (target_w - strip.display_width) * width_follow;
            if (target_w - strip.display_width).abs() < 0.02 {
                strip.display_width = target_w;
            }
            let (tx, ty) = strip.clamped_target_pos(screen_w, screen_h);
            if !strip.display_x.is_finite() {
                strip.display_x = tx;
            }
            if !strip.display_y.is_finite() {
                strip.display_y = ty;
            }
            strip.display_x += (tx - strip.display_x) * pos_follow;
            strip.display_y += (ty - strip.display_y) * pos_follow;
            if (tx - strip.display_x).abs() < 0.02 {
                strip.display_x = tx;
            }
            if (ty - strip.display_y).abs() < 0.02 {
                strip.display_y = ty;
            }

            let target_caret = strip.visual_cell_units() * strip.cell_advance_px();
            if !strip.caret_x.is_finite() {
                strip.caret_x = target_caret;
            }
            strip.caret_x += (target_caret - strip.caret_x) * caret_follow;
            if (target_caret - strip.caret_x).abs() < 0.02 {
                strip.caret_x = target_caret;
            }
            if !strip.hold_duration.is_finite() || strip.hold_duration < 0.1 {
                strip.hold_duration = compute_hold_secs(strip.glyphs.len());
            }
            if !strip.hold_elapsed.is_finite() || strip.hold_elapsed < 0.0 {
                strip.hold_elapsed = 0.0;
            }

            // Exact analytical damped harmonic oscillator for horizontal & vertical carriage recoil
            // (unconditionally stable for arbitrary dt spikes).
            let (rx, rvx) = step_damped_spring(strip.recoil_x, strip.recoil_vx, 420.0, 27.0, dt);
            strip.recoil_x = rx;
            strip.recoil_vx = rvx;

            let (ry, rvy) = step_damped_spring(strip.recoil_y, strip.recoil_vy, 500.0, 31.0, dt);
            strip.recoil_y = ry;
            strip.recoil_vy = rvy;

            // Update impact sparks.
            strip.sparks.retain_mut(|sp| {
                let age = now.saturating_duration_since(sp.born_at).as_secs_f32();
                if age >= sp.lifetime {
                    return false;
                }
                sp.vy += 320.0 * spark_dt;
                sp.vx *= spark_drag;
                sp.x += sp.vx * spark_dt;
                sp.y += sp.vy * spark_dt;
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
                    let idle = now.saturating_duration_since(strip.last_key_at).as_secs_f32();
                    if strip.glyphs.is_empty() {
                        // Armed via right-click but nothing typed yet: auto-dismiss after 8.0s.
                        if idle >= 8.0 {
                            strip.phase = StripPhase::Exiting;
                            strip.phase_started_at = now;
                        }
                    } else if idle >= 3.5 {
                        // Generous 3.5s thinking pause before auto-committing into Hold (or Pinned in hold_mode).
                        strip.phase = commit_phase;
                        strip.selected_all = false;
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

        // Prune finished Exiting strips while keeping `self.dragging` index synchronized.
        let mut new_dragging = self.dragging;
        let mut write = 0usize;
        let orig_len = self.strips.len();
        for read in 0..orig_len {
            let keep = self.strips[read].phase != StripPhase::Exiting
                || self.strips[read].exit_progress(now) < 1.0;
            if keep {
                if let Some((drag_idx, ox, oy)) = self.dragging {
                    if drag_idx == read {
                        new_dragging = Some((write, ox, oy));
                    }
                }
                if write != read {
                    self.strips.swap(write, read);
                }
                write += 1;
            } else if let Some((drag_idx, _, _)) = self.dragging {
                if drag_idx == read {
                    new_dragging = None;
                }
            }
        }
        self.strips.truncate(write);
        self.dragging = new_dragging;

        (events, typed_now)
    }

    /// Advances physics, timers, and any auto-typed characters.
    /// Returns audio events and whether a keystroke just landed (for hand micro-tap).
    #[allow(clippy::too_many_arguments)]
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
        self.update_frame(TypewriterFrame {
            now,
            dt,
            cursor_x,
            cursor_y,
            screen_w,
            screen_h,
            accent_color,
        })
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

    #[test]
    fn recoil_spring_remains_stable_on_large_dt_spikes_and_nan() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        tw.type_char('X', 400.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert!(tw.strips()[0].recoil_vx.abs() > 100.0);

        // Huge dt spike (previously exploded Euler spring to >100,000 px / NaN).
        let t1 = t0 + Duration::from_secs(5);
        tw.update(t1, 4.5, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        let s = &tw.strips()[0];
        assert!(s.recoil_x.is_finite() && s.recoil_x.abs() < 1.0);
        assert!(s.recoil_y.is_finite() && s.recoil_y.abs() < 1.0);
        assert!(s.recoil_vx.is_finite() && s.recoil_vx.abs() < 1.0);

        // NaN dt must not poison strip state.
        tw.update(t1, f32::NAN, f32::NAN, f32::NAN, 0.0, -10.0, [0.5, 0.3, 1.0, 1.0]);
        let s = &tw.strips()[0];
        assert!(s.display_x.is_finite() && s.display_y.is_finite() && s.recoil_x.is_finite());
    }

    #[test]
    fn edge_clamped_pinned_strip_settles_so_is_animating_turns_false() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now().checked_sub(Duration::from_secs(2)).unwrap_or_else(Instant::now);
        tw.set_hold_mode(true);
        // Spawn right near the right edge so anchor_x > max_x (clamped!).
        tw.type_char('A', 1420.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);

        // Step until converged.
        let mut t = t0;
        for _ in 0..90 {
            t += Duration::from_millis(16);
            tw.update(t, 0.016, 10.0, 10.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0]);
        }
        assert!(
            !tw.is_animating(),
            "edge-clamped pinned strip must settle and stop animating"
        );
    }

    #[test]
    fn top_edge_stacking_places_new_strip_below_without_overlap() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        // Type near the very top edge of the screen and wrap across two lines.
        let long = "Top edge line that wraps cleanly onto a second visible line";
        for ch in long.chars() {
            tw.type_char(ch, 200.0, 100.0, 1000.0, [0.5, 0.3, 1.0, 1.0], t0);
        }
        assert!(tw.strips().len() >= 2);
        let y0 = tw.strips()[0].anchor_y;
        let y1 = tw.strips()[1].anchor_y;
        assert!(y0 >= MIN_STRIP_Y, "top strip must stay on-screen, got {y0}");
        assert!(
            (y1 - y0).abs() >= STRIP_HEIGHT + STRIP_GAP_Y - 1.0,
            "strips near top edge must not overlap: y0={y0}, y1={y1}"
        );
    }

    #[test]
    fn unicode_paste_newlines_control_chars_and_backspace() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        tw.paste_text("Cześć\t🚀\r\n日本語\x00\x1b", 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert_eq!(tw.strips().len(), 2);
        assert_eq!(tw.strips()[0].text(), "Cześć 🚀");
        assert_eq!(tw.strips()[1].text(), "日本語");

        // Backspace removes multi-byte char cleanly.
        assert!(tw.backspace(t0).is_some());
        assert_eq!(tw.strips()[1].text(), "日本");

        // Direct '\n' in type_char commits the active line instead of inserting a newline glyph.
        let evs = tw.type_char('\n', 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert!(evs.iter().any(|e| matches!(e, TypewriterAudioEvent::Bell)));
        assert_eq!(tw.strips()[1].phase, StripPhase::Pinned);
    }

    #[test]
    fn word_wrap_trims_spaces_and_never_creates_empty_ghost_strip() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        // Fill line with spaces then a short word, forcing wrap on the next char.
        let max_c = TypewriterOverlay::max_chars_for_screen(800.0);
        for _ in 0..(max_c - 3) {
            tw.type_char(' ', 200.0, 400.0, 800.0, [0.5, 0.3, 1.0, 1.0], t0);
        }
        for ch in "abcde".chars() {
            tw.type_char(ch, 200.0, 400.0, 800.0, [0.5, 0.3, 1.0, 1.0], t0);
        }
        assert!(tw.strips().iter().all(|s| !s.glyphs.is_empty()));
    }

    #[test]
    fn pop_last_strip_skips_empty_armed_and_pin_skips_exiting() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.type_char('A', 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);
        // Right-click elsewhere arms an empty Typing strip at the tail.
        tw.right_click_at(700.0, 400.0, 1440.0, 900.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert_eq!(tw.strips().len(), 2);
        assert!(tw.strips()[1].glyphs.is_empty());

        // pin_current should pin "A", not fail on the empty tail strip.
        assert!(tw.pin_current(t0).is_some());
        assert_eq!(tw.strips()[0].phase, StripPhase::Pinned);

        // pop_last_strip should pop "A" (non-empty), not the empty placeholder.
        let popped = tw.pop_last_strip().expect("should pop A");
        assert_eq!(popped.text, "A");
    }

    #[test]
    fn backward_clock_and_oob_glyph_transform_do_not_panic() {
        let mut tw = TypewriterOverlay::new();
        let t_later = Instant::now();
        let t_earlier = t_later.checked_sub(Duration::from_secs(5)).unwrap_or(t_later);
        tw.type_char('Z', 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t_later);
        let s = &tw.strips()[0];
        let _ = s.exit_progress(t_earlier);
        let _ = s.strip_transform(t_earlier);
        let _ = s.glyph_transform(0, t_earlier);
        let (_, _, _, _, _, _, alpha) = s.glyph_transform(99, t_later);
        assert_eq!(alpha, 0.0);
    }

    #[test]
    fn combining_marks_compose_nfc_and_backspace_deletes_grapheme_cluster() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        // macOS NFD "Cafe\u{0301}" should compose into 4-char "Café" taking 4 cells.
        tw.paste_text("Cafe\u{0301}", 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert_eq!(tw.strips()[0].text(), "Café");
        assert_eq!(tw.strips()[0].glyphs.len(), 4);
        assert!((tw.strips()[0].visual_cell_units() - 4.0).abs() < 1e-4);

        // Single backspace deletes 'é', leaving "Caf".
        assert!(tw.backspace(t0).is_some());
        assert_eq!(tw.strips()[0].text(), "Caf");

        // Uncomposed stacked combining marks still take 0 extra cell width and erase in 1 backspace.
        let mut tw2 = TypewriterOverlay::new();
        tw2.paste_text("x\u{0301}\u{0323}", 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert!((tw2.strips()[0].visual_cell_units() - 1.0).abs() < 1e-4);
        assert!(tw2.backspace(t0).is_some());
        assert!(tw2.strips()[0].glyphs.is_empty());

        // ZWJ emoji cluster erases cleanly in a single backspace.
        let mut tw3 = TypewriterOverlay::new();
        tw3.paste_text("Hi 👩\u{200D}💻", 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        assert!(tw3.backspace(t0).is_some());
        assert_eq!(tw3.strips()[0].text(), "Hi ");
    }

    #[test]
    fn wide_cjk_and_emoji_advance_widths_scale_ribbon_and_wrap() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.paste_text("日本語", 300.0, 400.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        // 3 wide CJK chars -> 6.0 cell units.
        assert!((tw.strips()[0].visual_cell_units() - 6.0).abs() < 1e-4);
        let expected_w = STRIP_PAD_X * 2.0 + 6.0 * CELL_ADVANCE_PX + 16.0;
        assert!((tw.strips()[0].target_width() - expected_w).abs() < 1e-3);
        assert!((tw.strips()[0].glyph_offset_x(2) - 4.0 * CELL_ADVANCE_PX).abs() < 1e-3);
    }

    #[test]
    fn top_edge_stacking_skips_occupied_lower_rows_without_overlap() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        // Place two stacked strips starting at the top edge.
        tw.type_char('1', 300.0, 100.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);

        tw.type_char('2', 300.0, 100.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);
        tw.commit_line(t0);

        // Typing on the top row again must skip BOTH occupied rows.
        tw.type_char('3', 300.0, 100.0, 1440.0, [0.5, 0.3, 1.0, 1.0], t0);

        assert_eq!(tw.strips().len(), 3);
        let ys: Vec<f32> = tw.strips().iter().map(|s| s.anchor_y).collect();
        for i in 0..ys.len() {
            for j in (i + 1)..ys.len() {
                assert!(
                    (ys[i] - ys[j]).abs() >= STRIP_HEIGHT + STRIP_GAP_Y - 1.0,
                    "strips {i} and {j} overlap: ys={ys:?}"
                );
            }
        }
    }

    #[test]
    fn font_scale_and_strip_dragging_work_and_roundtrip() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        tw.set_font_scale(0.75);
        tw.paste_text("Compact", 200.0, 300.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.commit_line(t0);

        let (rx, ry, rw, rh) = tw.strips()[0].layout_rect(1440.0, 900.0);
        assert!((rh - STRIP_HEIGHT * 0.75).abs() < 0.1);
        assert!(tw.begin_drag_strip_at(rx + rw * 0.5, ry + rh * 0.5, 1440.0, 900.0));
        assert!(tw.is_dragging_strip());
        assert!(tw.drag_strip_to(rx + rw * 0.5 + 120.0, ry + rh * 0.5 + 80.0, 1440.0, 900.0));
        assert!(tw.end_drag_strip());
        assert!((tw.strips()[0].anchor_x - (rx + 120.0)).abs() < 1.0);
        assert!((tw.strips()[0].anchor_y - (ry + 80.0)).abs() < 1.0);

        let snap = tw.strips()[0].to_snapshot();
        let restored = TypeStrip::from_snapshot(&snap, t0);
        assert!((restored.font_scale - 0.75).abs() < 1e-3);
    }

    #[test]
    fn strip_drag_index_stays_valid_when_earlier_exiting_strip_is_pruned() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        // Strip 0: Holding -> dismiss into Exiting.
        tw.paste_text("First", 200.0, 260.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.commit_line(t0);
        // Strip 1: Pinned strip that the user starts dragging.
        tw.set_hold_mode(true);
        tw.paste_text("Second", 200.0, 480.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.commit_line(t0);
        assert_eq!(tw.strips().len(), 2);

        let (r0x, r0y, r0w, r0h) = tw.strips()[0].layout_rect(1440.0, 900.0);
        assert!(tw.dismiss_strip_at(r0x + r0w * 0.5, r0y + r0h * 0.5, 1440.0, 900.0, t0).is_some());
        assert_eq!(tw.strips()[0].phase, StripPhase::Exiting);

        let (r1x, r1y, r1w, r1h) = tw.strips()[1].layout_rect(1440.0, 900.0);
        assert!(tw.begin_drag_strip_at(r1x + r1w * 0.5, r1y + r1h * 0.5, 1440.0, 900.0));
        assert!(tw.is_dragging_strip());

        // Advance time past exit duration -> strip 0 is pruned and strip 1 shifts to index 0.
        let t1 = t0 + Duration::from_millis(600);
        tw.update(t1, 0.016, 0.0, 0.0, 1440.0, 900.0, [0.4, 0.7, 1.0, 1.0]);
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].text(), "Second");
        assert!(tw.is_dragging_strip(), "drag must stay active after earlier strip prunes");

        assert!(tw.drag_strip_to(r1x + r1w * 0.5 + 90.0, r1y + r1h * 0.5 + 40.0, 1440.0, 900.0));
        assert!((tw.strips()[0].anchor_x - (r1x + 90.0)).abs() < 1.0);
        assert!((tw.strips()[0].anchor_y - (r1y + 40.0)).abs() < 1.0);
    }

    #[test]
    fn high_font_scale_wraps_within_screen_and_mixed_scales_do_not_overlap() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.set_hold_mode(true);
        tw.set_font_scale(1.5);
        // 30 ASCII chars at 1.5x would be >1300px without scale-aware wrap on a 1280px screen.
        tw.paste_text(
            "Alpha Beta Gamma Delta Epsilon Zeta",
            100.0,
            400.0,
            1280.0,
            [0.4, 0.7, 1.0, 1.0],
            t0,
        );
        assert!(tw.strips().len() >= 2, "1.5x text must wrap before overflowing screen");
        for s in tw.strips() {
            assert!(
                s.target_width() <= 1280.0 - STRIP_MARGIN_X * 2.0,
                "wrapped 1.5x strip width {} exceeded screen",
                s.target_width()
            );
        }

        // Now shrink font scale to 0.7x and spawn another strip at the same anchor near top:
        // must not overlap the taller 1.5x strip.
        let mut tw2 = TypewriterOverlay::new();
        tw2.set_hold_mode(true);
        tw2.set_font_scale(1.5);
        tw2.type_char('A', 300.0, 120.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw2.commit_line(t0);

        tw2.set_font_scale(0.7);
        tw2.type_char('B', 300.0, 120.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        let s0 = &tw2.strips()[0];
        let s1 = &tw2.strips()[1];
        let separated = s1.anchor_y >= s0.anchor_y + s0.strip_height() + STRIP_GAP_Y - 1.0
            || s0.anchor_y >= s1.anchor_y + s1.strip_height() + STRIP_GAP_Y - 1.0;
        assert!(
            separated,
            "mixed-scale strips overlap: s0=({},{}) s1=({},{})",
            s0.anchor_y,
            s0.strip_height(),
            s1.anchor_y,
            s1.strip_height()
        );
    }

    #[test]
    fn zero_dt_does_not_advance_interpolation() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now();
        tw.type_char('H', 400.0, 400.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.type_char('i', 400.0, 400.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        let w_before = tw.strips()[0].display_width;
        let c_before = tw.strips()[0].caret_x;
        tw.update(t0, 0.0, 10.0, 10.0, 1440.0, 900.0, [0.4, 0.7, 1.0, 1.0]);
        assert_eq!(tw.strips()[0].display_width, w_before);
        assert_eq!(tw.strips()[0].caret_x, c_before);
    }

    #[test]
    fn hovered_settled_holding_strip_pauses_animation_and_resumes_on_unhover() {
        let mut tw = TypewriterOverlay::new();
        let t0 = Instant::now()
            .checked_sub(Duration::from_secs(2))
            .unwrap_or_else(Instant::now);
        tw.type_char('H', 400.0, 400.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.type_char('i', 400.0, 400.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
        tw.commit_line(t0);
        assert_eq!(tw.strips()[0].phase, StripPhase::Holding);

        // Hover over the strip and step until recoil/width/sparks settle.
        let (rx, ry, rw, rh) = tw.strips()[0].layout_rect(1440.0, 900.0);
        let mut t = t0;
        for _ in 0..90 {
            t += Duration::from_millis(16);
            tw.update(
                t,
                0.016,
                rx + rw * 0.5,
                ry + rh * 0.5,
                1440.0,
                900.0,
                [0.4, 0.7, 1.0, 1.0],
            );
        }
        assert!(tw.strips()[0].hovered);
        assert!(
            !tw.is_animating(),
            "settled hovered Holding strip should not spin 120 Hz redraws"
        );

        // Moving pointer away immediately resumes countdown animation.
        t += Duration::from_millis(16);
        tw.update(t, 0.016, 10.0, 10.0, 1440.0, 900.0, [0.4, 0.7, 1.0, 1.0]);
        assert!(!tw.strips()[0].hovered);
        assert!(tw.is_animating());
    }

    #[test]
    fn strip_spawns_directly_where_hand_is_pointing() {
        let t0 = Instant::now();
        for scale in [1.0_f32, 1.5_f32] {
            let mut tw = TypewriterOverlay::new();
            tw.set_font_scale(scale);
            tw.right_click_at(500.0, 420.0, 1440.0, 900.0, [0.4, 0.7, 1.0, 1.0], t0);
            let s = &tw.strips()[0];
            let caret_x = s.anchor_x + s.pad_x();
            let center_y = s.anchor_y + s.strip_height() * 0.5;
            assert!((caret_x - 500.0).abs() < 0.01, "scale={scale}: caret_x={caret_x}");
            assert!((center_y - 420.0).abs() < 0.01, "scale={scale}: center_y={center_y}");

            let mut tw2 = TypewriterOverlay::new();
            tw2.set_font_scale(scale);
            tw2.type_char('H', 640.0, 360.0, 1440.0, [0.4, 0.7, 1.0, 1.0], t0);
            let s2 = &tw2.strips()[0];
            assert!(((s2.anchor_x + s2.pad_x()) - 640.0).abs() < 0.01);
            assert!(((s2.anchor_y + s2.strip_height() * 0.5) - 360.0).abs() < 0.01);
        }
    }

    #[test]
    fn select_all_highlights_clears_on_backspace_and_replaces_on_type() {
        let t0 = Instant::now();
        let mut tw = TypewriterOverlay::new();
        let col = [0.5, 0.4, 1.0, 1.0];

        // Nothing to select when empty or merely armed.
        assert!(!tw.select_all(t0));
        tw.right_click_at(300.0, 300.0, 1440.0, 900.0, col, t0);
        assert!(!tw.select_all(t0));

        // Type text, select all, then Backspace clears the whole strip while staying armed.
        for ch in "Hello world".chars() {
            tw.type_char(ch, 300.0, 300.0, 1440.0, col, t0);
        }
        assert!(tw.select_all(t0));
        assert!(tw.strips()[0].selected_all);
        let ev = tw.backspace(t0);
        assert!(matches!(ev, Some(TypewriterAudioEvent::Zip)));
        assert_eq!(tw.strips().len(), 1);
        assert_eq!(tw.strips()[0].phase, StripPhase::Typing);
        assert!(tw.strips()[0].glyphs.is_empty());
        assert!(!tw.strips()[0].selected_all);

        // Type new text, select all, then typing a character replaces the whole string.
        for ch in "Old text".chars() {
            tw.type_char(ch, 300.0, 300.0, 1440.0, col, t0);
        }
        assert!(tw.select_all(t0));
        tw.type_char('N', 300.0, 300.0, 1440.0, col, t0);
        tw.type_char('e', 300.0, 300.0, 1440.0, col, t0);
        tw.type_char('w', 300.0, 300.0, 1440.0, col, t0);
        assert_eq!(tw.strips()[0].text(), "New");
        assert!(!tw.strips()[0].selected_all);

        // Committing clears selection.
        assert!(tw.select_all(t0));
        assert!(tw.commit_line(t0).is_some());
        assert!(!tw.strips()[0].selected_all);
        assert!(!tw.select_all(t0));
    }
}
