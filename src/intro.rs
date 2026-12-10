use crate::arm_physics::ArmPhysics;
use crate::ink::{InkCanvas, Point, TapRipple};
use crate::preferences::TapSoundChoice;
use crate::spotlight::{SpotlightController, SpotlightRenderState, SpotlightShape};
use crate::typewriter::{
    TypewriterAudioEvent, TypewriterFrame, TypewriterOverlay, CELL_ADVANCE_PX, STRIP_PAD_X,
};
use std::f32::consts::{PI, TAU};
use std::time::Instant;

/// Total runtime of the 5-chapter showcase choreography (seconds).
pub const INTRO_TOTAL_DURATION: f32 = 11.6;
/// Brief celebratory hold after the finale before auto-closing cleanly (seconds).
pub const INTRO_AUTO_CLOSE_DELAY: f32 = 1.4;

/// Built-in hand styles used during the showcase (7 textures + procedural laser = fits cleanly
/// inside `MAX_CACHED_HAND_TEXTURES = 8` with zero GPU evictions).
pub const INTRO_PREWARM_STYLES: &[&str] = &[
    "lavender",
    "coral",
    "robot",
    "astro",
    "holo",
    "neon",
    "plush",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroChapterIcon {
    Tap,
    Draw,
    Typewriter,
    Spotlight,
    Styles,
}

#[derive(Debug, Clone, Copy)]
pub struct IntroChapter {
    pub index: usize,
    pub start: f32,
    pub end: f32,
    pub badge: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub accent_rgb: [u8; 3],
    pub icon: IntroChapterIcon,
}

pub const INTRO_CHAPTERS: &[IntroChapter] = &[
    IntroChapter {
        index: 0,
        start: 0.0,
        end: 2.0,
        badge: "01 · POINT & TAP",
        title: "Point & Tap",
        subtitle: "120 Hz spring-physics hand on a stick with crisp tap ripples & sound",
        accent_rgb: [167, 139, 250], // Violet
        icon: IntroChapterIcon::Tap,
    },
    IntroChapter {
        index: 1,
        start: 2.0,
        end: 4.7,
        badge: "02 · SKETCH & SNAP",
        title: "Draw, Highlight & Smart Shapes",
        subtitle: "Freehand ink auto-snaps to crisp shapes, plus translucent highlighter & arrows",
        accent_rgb: [251, 113, 133], // Coral
        icon: IntroChapterIcon::Draw,
    },
    IntroChapter {
        index: 2,
        start: 4.7,
        end: 7.3,
        badge: "03 · LIVE TYPEWRITER",
        title: "Live Mechanical Typewriter",
        subtitle: "Stamp bold headline strips anywhere with sparks, recoil & carriage bell",
        accent_rgb: [52, 211, 153], // Emerald
        icon: IntroChapterIcon::Typewriter,
    },
    IntroChapter {
        index: 3,
        start: 7.3,
        end: 9.1,
        badge: "04 · SPOTLIGHT STAGE",
        title: "Spotlight Stage & Focus Stops",
        subtitle: "Dim distractions with Circle, Rounded Box, Reading Slit & guided stops",
        accent_rgb: [56, 189, 248], // Sky cyan
        icon: IntroChapterIcon::Spotlight,
    },
    IntroChapter {
        index: 4,
        start: 9.1,
        end: INTRO_TOTAL_DURATION,
        badge: "05 · HANDS + LASER SMILE",
        title: "36 Hands & Laser Smiley!",
        subtitle: "Swap pointers on the fly — and light up the screen with the laser",
        accent_rgb: [250, 204, 21], // Sunny gold
        icon: IntroChapterIcon::Styles,
    },
];

#[derive(Debug, Clone, Copy)]
pub enum IntroAudioCue {
    Tap(TapSoundChoice),
    TapPitched {
        choice: TapSoundChoice,
        pitch: f32,
        volume: f32,
    },
    TuneNote {
        freq_hz: f32,
        duration: f32,
        volume: f32,
    },
    Typewriter(TypewriterAudioEvent),
    SnapChime,
}

// Upbeat C-Major marimba + tap-sound "pam-pa-ra-pam-pa!" soundtrack cues.
const N_C5: f32 = 523.25;
const N_D5: f32 = 587.33;
const N_E5: f32 = 659.25;
const N_G5: f32 = 783.99;
const N_A5: f32 = 880.00;
const N_C6: f32 = 1046.50;
const N_D6: f32 = 1174.66;
const N_E6: f32 = 1318.51;

#[derive(Debug, Clone, Copy)]
struct MelodyBeat {
    at: f32,
    cue: IntroAudioCue,
}

const INTRO_MELODY: &[MelodyBeat] = &[
    // ── Chapter 1: "PAM - pa - ra - PAM - PA!" joyful bounce ──
    MelodyBeat { at: 0.14, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.22, volume: 0.80 } },
    MelodyBeat { at: 0.14, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Wood, pitch: 0.96, volume: 0.52 } },
    MelodyBeat { at: 0.34, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.20, volume: 0.82 } },
    MelodyBeat { at: 0.55, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.24, volume: 0.92 } },
    MelodyBeat { at: 0.75, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.16, volume: 0.85 } },
    MelodyBeat { at: 0.75, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Blip, pitch: 1.12, volume: 0.45 } },
    MelodyBeat { at: 0.87, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.16, volume: 0.82 } },
    MelodyBeat { at: 0.99, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.24, volume: 0.92 } },
    MelodyBeat { at: 1.19, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.20, volume: 0.86 } },
    MelodyBeat { at: 1.19, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Snap, pitch: 1.08, volume: 0.50 } },
    MelodyBeat { at: 1.43, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.28, volume: 0.95 } },
    MelodyBeat { at: 1.43, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Coin, pitch: 1.05, volume: 0.58 } },
    MelodyBeat { at: 1.66, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.18, volume: 0.78 } },
    MelodyBeat { at: 1.82, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.18, volume: 0.82 } },
    MelodyBeat { at: 1.82, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Pop, pitch: 1.22, volume: 0.48 } },

    // ── Chapter 2: Sketch, Snap & Highlighter groove ──
    MelodyBeat { at: 2.04, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.22, volume: 0.74 } },
    MelodyBeat { at: 2.28, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.20, volume: 0.74 } },
    MelodyBeat { at: 2.52, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.20, volume: 0.78 } },
    MelodyBeat { at: 2.80, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.30, volume: 0.92 } },
    MelodyBeat { at: 2.82, cue: IntroAudioCue::TuneNote { freq_hz: N_E6, duration: 0.30, volume: 0.72 } },
    MelodyBeat { at: 3.06, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.20, volume: 0.80 } },
    MelodyBeat { at: 3.26, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.16, volume: 0.82 } },
    MelodyBeat { at: 3.26, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Blip, pitch: 1.15, volume: 0.42 } },
    MelodyBeat { at: 3.38, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.16, volume: 0.78 } },
    MelodyBeat { at: 3.52, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.22, volume: 0.82 } },
    MelodyBeat { at: 3.86, cue: IntroAudioCue::TuneNote { freq_hz: N_D5, duration: 0.18, volume: 0.75 } },
    MelodyBeat { at: 4.08, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.18, volume: 0.78 } },
    MelodyBeat { at: 4.28, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.18, volume: 0.82 } },
    MelodyBeat { at: 4.48, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.28, volume: 0.90 } },

    // ── Chapter 3: Soft marimba accents underneath mechanical typewriter clacks ──
    MelodyBeat { at: 4.78, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.24, volume: 0.52 } },
    MelodyBeat { at: 5.26, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.22, volume: 0.52 } },
    MelodyBeat { at: 5.78, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.26, volume: 0.68 } },
    MelodyBeat { at: 6.00, cue: IntroAudioCue::TuneNote { freq_hz: N_D5, duration: 0.22, volume: 0.52 } },
    MelodyBeat { at: 6.48, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.22, volume: 0.52 } },
    MelodyBeat { at: 7.02, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.28, volume: 0.68 } },

    // ── Chapter 4: Spotlight rising triad ──
    MelodyBeat { at: 7.31, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.28, volume: 0.82 } },
    MelodyBeat { at: 7.33, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.28, volume: 0.66 } },
    MelodyBeat { at: 7.90, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.28, volume: 0.84 } },
    MelodyBeat { at: 7.92, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.28, volume: 0.68 } },
    MelodyBeat { at: 8.50, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.28, volume: 0.86 } },
    MelodyBeat { at: 8.52, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.30, volume: 0.72 } },
    MelodyBeat { at: 8.84, cue: IntroAudioCue::TuneNote { freq_hz: N_D6, duration: 0.22, volume: 0.80 } },
    MelodyBeat { at: 8.84, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Snap, pitch: 1.15, volume: 0.50 } },

    // ── Chapter 5: Style Parade ascending scale + Laser Smiley "PAM-pa-ra-PAM-PA!" finale! ──
    MelodyBeat { at: 9.14, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.18, volume: 0.84 } },
    MelodyBeat { at: 9.29, cue: IntroAudioCue::TuneNote { freq_hz: N_D5, duration: 0.18, volume: 0.84 } },
    MelodyBeat { at: 9.44, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.18, volume: 0.86 } },
    MelodyBeat { at: 9.59, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.18, volume: 0.88 } },
    MelodyBeat { at: 9.74, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.18, volume: 0.90 } },
    MelodyBeat { at: 9.89, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.24, volume: 0.94 } },

    // Laser Smiley face circle arpeggio (10.10..10.62)
    MelodyBeat { at: 10.12, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.20, volume: 0.86 } },
    MelodyBeat { at: 10.26, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.20, volume: 0.88 } },
    MelodyBeat { at: 10.40, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.20, volume: 0.90 } },
    MelodyBeat { at: 10.56, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.26, volume: 0.94 } },

    // Smiley eyes boop-boop! (10.68, 10.84)
    MelodyBeat { at: 10.68, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.18, volume: 0.92 } },
    MelodyBeat { at: 10.84, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.20, volume: 0.96 } },

    // Big Happy Smile sweep: "PAM - pa - ra - PAM - PA!" (10.96..11.36)
    MelodyBeat { at: 10.96, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.16, volume: 0.94 } },
    MelodyBeat { at: 10.96, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Wood, pitch: 1.12, volume: 0.55 } },
    MelodyBeat { at: 11.06, cue: IntroAudioCue::TuneNote { freq_hz: N_A5, duration: 0.14, volume: 0.92 } },
    MelodyBeat { at: 11.06, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Blip, pitch: 1.22, volume: 0.48 } },
    MelodyBeat { at: 11.15, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.14, volume: 0.90 } },
    MelodyBeat { at: 11.24, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.16, volume: 0.92 } },
    MelodyBeat { at: 11.24, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Snap, pitch: 1.16, volume: 0.55 } },
    MelodyBeat { at: 11.34, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.34, volume: 1.00 } },
    MelodyBeat { at: 11.34, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Coin, pitch: 1.12, volume: 0.68 } },

    // Happy C-Major fanfare chord on "MEET TAPPY"!
    MelodyBeat { at: 11.48, cue: IntroAudioCue::TuneNote { freq_hz: N_C5, duration: 0.55, volume: 0.72 } },
    MelodyBeat { at: 11.49, cue: IntroAudioCue::TuneNote { freq_hz: N_E5, duration: 0.55, volume: 0.74 } },
    MelodyBeat { at: 11.50, cue: IntroAudioCue::TuneNote { freq_hz: N_G5, duration: 0.55, volume: 0.76 } },
    MelodyBeat { at: 11.51, cue: IntroAudioCue::TuneNote { freq_hz: N_C6, duration: 0.62, volume: 0.88 } },
    MelodyBeat { at: 11.52, cue: IntroAudioCue::TapPitched { choice: TapSoundChoice::Chirp, pitch: 1.10, volume: 0.58 } },
];

#[derive(Debug, Clone)]
pub struct IntroHudSnapshot {
    pub chapter_index: usize,
    pub chapter: IntroChapter,
    pub chapter_progress: f32,
    pub total_progress: f32,
    pub elapsed: f32,
    pub total_duration: f32,
    pub finished: bool,
    pub paused: bool,
    pub muted: bool,
    pub active_style_id: String,
    pub live_chip: String,
}

const COLOR_VIOLET: [f32; 4] = [0.58, 0.38, 0.98, 1.0];
const COLOR_CORAL: [f32; 4] = [1.0, 0.33, 0.34, 1.0];
const COLOR_GOLD: [f32; 4] = [1.0, 0.82, 0.08, 1.0];
const COLOR_BLUE: [f32; 4] = [0.16, 0.58, 1.0, 1.0];
const COLOR_MINT: [f32; 4] = [0.16, 0.78, 0.56, 1.0];
const COLOR_PINK: [f32; 4] = [0.95, 0.28, 0.65, 1.0];
const COLOR_CYAN: [f32; 4] = [0.22, 0.74, 0.97, 1.0];

const PARADE_STYLES: &[(&str, &str, [f32; 4], TapSoundChoice)] = &[
    ("holo", "Holo", COLOR_VIOLET, TapSoundChoice::Pop),
    ("neon", "Neon", COLOR_PINK, TapSoundChoice::Blip),
    ("plush", "Plush", COLOR_BLUE, TapSoundChoice::Boop),
    ("robot", "Robot", COLOR_MINT, TapSoundChoice::Click),
    ("coral", "Coral vinyl", COLOR_CORAL, TapSoundChoice::Coin),
    ("lavender", "Lavender toy", COLOR_VIOLET, TapSoundChoice::Thock),
];

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let x = 1.0 - t.clamp(0.0, 1.0);
    1.0 - x * x * x
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn lerp2(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (lerp(a.0, b.0, t), lerp(a.1, b.1, t))
}

#[inline]
fn quad_bezier(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    (
        u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
        u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
    )
}

#[inline]
fn seg_t(t: f32, t0: f32, t1: f32) -> f32 {
    if t1 <= t0 {
        return 1.0;
    }
    ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
}

fn sanitize_dim(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 1.0 {
        v
    } else {
        fallback
    }
}

/// Computes the exact anchor X so a typewriter strip of `char_count` characters is centered on `sw`.
fn centered_typewriter_cursor_x(char_count: usize, sw: f32, font_scale: f32) -> f32 {
    let scale = font_scale.clamp(0.65, 1.5);
    let strip_w = char_count as f32 * CELL_ADVANCE_PX * scale + STRIP_PAD_X * 2.0 * scale;
    let left_x = ((sw - strip_w) * 0.5).max(32.0);
    // `TypewriterOverlay::strip_anchor_for_cursor` subtracts `STRIP_PAD_X * scale` from `cursor_x`.
    left_x + STRIP_PAD_X * scale
}

/// Self-contained, deterministic 120 Hz choreographer for the first-launch live showcase.
/// Never touches the user's real canvas, boards, or preferences.
pub struct IntroShowcase {
    pub physics: ArmPhysics,
    pub ink: InkCanvas,
    pub typewriter: TypewriterOverlay,
    pub spotlight: SpotlightController,
    pub tap_ripples: Vec<TapRipple>,
    pub style_id: String,
    pub cursor: (f32, f32),
    pub spotlight_render: SpotlightRenderState,

    elapsed: f32,
    idle_time: f32,
    paused: bool,
    finished: bool,
    muted: bool,
    live_chip: String,

    // Deterministic beat flags so variable frame rates never skip or double-trigger beats.
    tap1_fired: bool,
    tap1_released: bool,
    tap2_fired: bool,
    tap2_released: bool,
    tap3_fired: bool,
    tap3_released: bool,

    circle_started: bool,
    circle_snapped: bool,
    circle_ended: bool,

    hl_started: bool,
    hl_ended: bool,

    arrow_started: bool,
    arrow_ended: bool,

    ch3_entered: bool,
    line1_chars_typed: usize,
    line1_committed: bool,
    line2_chars_typed: usize,
    line2_committed: bool,

    ch4_entered: bool,
    stop2_fired: bool,
    stop3_fired: bool,

    ch5_entered: bool,
    parade_index: usize,
    smiley_face_started: bool,
    smiley_face_snapped: bool,
    smiley_left_eye: bool,
    smiley_right_eye: bool,
    smiley_mouth_started: bool,
    smiley_mouth_ended: bool,
    finale_chars_typed: usize,
    finale_committed: bool,
    melody_idx: usize,
}

const LINE1_TEXT: &str = "POINT. DRAW. TYPE.";
const LINE2_TEXT: &str = "LIVE ON ANY SCREEN";
const FINALE_TEXT: &str = "MEET TAPPY";

impl IntroShowcase {
    pub fn new(screen_w: f32, screen_h: f32, muted: bool, now: Instant) -> Self {
        let sw = sanitize_dim(screen_w, 1440.0);
        let sh = sanitize_dim(screen_h, 900.0);
        let mut ink = InkCanvas::new(COLOR_VIOLET);
        ink.set_hold_mode(true);
        let mut typewriter = TypewriterOverlay::new();
        typewriter.set_hold_mode(true);
        typewriter.set_font_scale(if sw < 1100.0 { 0.85 } else { 1.0 });

        let mut spotlight = SpotlightController::new(true, SpotlightShape::Circle, 340.0, 0.36);
        spotlight.set_pinned(true, sw * 0.5, sh * 0.44);
        let spotlight_render = spotlight.step(sw * 0.5, sh * 0.44, 0.016);

        let start_cursor = (sw * 0.78, sh * 0.76);
        let mut s = Self {
            physics: ArmPhysics::new(),
            ink,
            typewriter,
            spotlight,
            tap_ripples: Vec::new(),
            style_id: "lavender".to_string(),
            cursor: start_cursor,
            spotlight_render,
            elapsed: 0.0,
            idle_time: 0.0,
            paused: false,
            finished: false,
            muted,
            live_chip: "Lavender toy".to_string(),
            tap1_fired: false,
            tap1_released: false,
            tap2_fired: false,
            tap2_released: false,
            tap3_fired: false,
            tap3_released: false,
            circle_started: false,
            circle_snapped: false,
            circle_ended: false,
            hl_started: false,
            hl_ended: false,
            arrow_started: false,
            arrow_ended: false,
            ch3_entered: false,
            line1_chars_typed: 0,
            line1_committed: false,
            line2_chars_typed: 0,
            line2_committed: false,
            ch4_entered: false,
            stop2_fired: false,
            stop3_fired: false,
            ch5_entered: false,
            parade_index: 0,
            smiley_face_started: false,
            smiley_face_snapped: false,
            smiley_left_eye: false,
            smiley_right_eye: false,
            smiley_mouth_started: false,
            smiley_mouth_ended: false,
            finale_chars_typed: 0,
            finale_committed: false,
            melody_idx: 0,
        };
        let _ = now;
        s.cursor = start_cursor;
        s
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Returns `true` once the finale celebration has lingered long enough to auto-close cleanly.
    pub fn should_auto_close(&self) -> bool {
        self.finished && !self.paused && self.idle_time >= INTRO_AUTO_CLOSE_DELAY
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn toggle_pause(&mut self) {
        if self.finished {
            return;
        }
        self.paused = !self.paused;
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
    }

    pub fn chapter_index(&self) -> usize {
        for ch in INTRO_CHAPTERS {
            if self.elapsed < ch.end {
                return ch.index;
            }
        }
        INTRO_CHAPTERS.len() - 1
    }

    pub fn hud_snapshot(&self) -> IntroHudSnapshot {
        let idx = self.chapter_index();
        let chapter = INTRO_CHAPTERS[idx];
        let span = (chapter.end - chapter.start).max(0.01);
        let chapter_progress = if self.finished {
            1.0
        } else {
            ((self.elapsed - chapter.start) / span).clamp(0.0, 1.0)
        };
        IntroHudSnapshot {
            chapter_index: idx,
            chapter,
            chapter_progress,
            total_progress: (self.elapsed / INTRO_TOTAL_DURATION).clamp(0.0, 1.0),
            elapsed: self.elapsed,
            total_duration: INTRO_TOTAL_DURATION,
            finished: self.finished,
            paused: self.paused,
            muted: self.muted,
            active_style_id: self.style_id.clone(),
            live_chip: self.live_chip.clone(),
        }
    }

    pub fn replay(&mut self, screen_w: f32, screen_h: f32, now: Instant) {
        let muted = self.muted;
        *self = Self::new(screen_w, screen_h, muted, now);
    }

    /// Jumps cleanly to the beginning of `chapter_idx`, pre-populating any prior canvas
    /// artifacts that chapter builds upon (e.g., Chapter 4 Spotlight Stage highlights the
    /// Smart Circle, Highlighter, and Typewriter from Chapters 2 & 3).
    pub fn seek_to_chapter(
        &mut self,
        chapter_idx: usize,
        screen_w: f32,
        screen_h: f32,
        now: Instant,
    ) {
        let clamped = chapter_idx.min(INTRO_CHAPTERS.len() - 1);
        let muted = self.muted;
        *self = Self::new(screen_w, screen_h, muted, now);
        if clamped == 0 {
            return;
        }
        let target_t = INTRO_CHAPTERS[clamped].start;
        // Fast-forward cleanly in deterministic 25 ms steps with audio muted during catch-up
        // so the canvas, spotlight, and typewriter arrive in the exact authentic state.
        let prev_muted = self.muted;
        self.muted = true;
        let step_dt = 0.025_f32;
        while self.elapsed + 1e-4 < target_t {
            let dt = (target_t - self.elapsed).min(step_dt);
            let _ = self.step(dt, screen_w, screen_h, now);
        }
        self.muted = prev_muted;
        self.tap_ripples.clear();
        self.paused = false;
        self.finished = false;
    }

    fn stage_geometry(sw: f32, sh: f32) -> StageGeo {
        let min_dim = sw.min(sh);
        let circle_r = (min_dim * 0.095).clamp(52.0, 96.0);
        let smiley_r = (min_dim * 0.135).clamp(72.0, 124.0);
        StageGeo {
            sw,
            sh,
            // Anchor everything cleanly in the upper 72% so the bottom Cinema HUD never obscures it.
            tap1: (sw * 0.34, sh * 0.42),
            tap2: (sw * 0.50, sh * 0.34),
            tap3: (sw * 0.66, sh * 0.42),
            circle_center: (sw * 0.31, sh * 0.46),
            circle_r,
            hl_start: (sw * 0.52, sh * 0.38),
            hl_end: (sw * 0.74, sh * 0.38),
            arrow_start: (sw * 0.58, sh * 0.55),
            arrow_ctrl: (sw * 0.48, sh * 0.57),
            arrow_end: (sw * 0.31 + circle_r + 18.0, sh * 0.48),
            line1_y: sh * 0.25,
            line2_y: sh * 0.365,
            smiley_center: (sw * 0.5, sh * 0.33),
            smiley_r,
            finale_y: (sh * 0.33 + smiley_r + 48.0).min(sh * 0.62),
        }
    }

    fn emit_audio(&self, cues: &mut Vec<IntroAudioCue>, cue: IntroAudioCue) {
        if !self.muted {
            cues.push(cue);
        }
    }

    fn push_ripple(&mut self, x: f32, y: f32, color: [f32; 4], now: Instant) {
        self.tap_ripples.push(TapRipple::new(x, y, color, now));
        if self.tap_ripples.len() > 16 {
            self.tap_ripples.remove(0);
        }
    }

    fn pen_width(sh: f32) -> f32 {
        (sh * 0.0062).clamp(3.8, 7.5)
    }

    /// Advances the showcase by `dt` seconds and returns any audio cues triggered on this frame.
    pub fn step(
        &mut self,
        dt: f32,
        screen_w: f32,
        screen_h: f32,
        now: Instant,
    ) -> Vec<IntroAudioCue> {
        let mut cues = Vec::new();
        let dt = if dt.is_finite() {
            dt.clamp(0.0005, 0.05)
        } else {
            1.0 / 60.0
        };
        let sw = sanitize_dim(screen_w, 1440.0);
        let sh = sanitize_dim(screen_h, 900.0);
        let geo = Self::stage_geometry(sw, sh);

        // Keep font scale responsive to display width.
        let desired_font_scale = if sw < 1050.0 {
            0.80
        } else if sw < 1300.0 {
            0.92
        } else {
            1.0
        };
        if (self.typewriter.font_scale() - desired_font_scale).abs() > 0.02 {
            self.typewriter.set_font_scale(desired_font_scale);
        }

        self.tap_ripples.retain(|r| !r.is_expired(now));
        self.ink.prune(now);

        if self.paused {
            // Keep spotlight & typewriter animations visually crisp even while paused.
            self.spotlight_render = self.spotlight.step(self.cursor.0, self.cursor.1, 0.0001);
            return cues;
        }

        if self.finished {
            self.idle_time += dt;
            // Joyful wave right below the smiley & "MEET TAPPY" strip before auto-closing.
            let wave_y = (geo.finale_y + 68.0).min(sh * 0.72);
            let hover_x = sw * 0.5 + (self.idle_time * 5.2).sin() * (sw * 0.045);
            let hover_y = wave_y + (self.idle_time * 10.4).sin() * 8.0;
            self.cursor = (hover_x, hover_y);
            self.spotlight_render = self.spotlight.step(hover_x, hover_y, dt);
            let (tw_audio, _) = self.typewriter.update_frame(TypewriterFrame {
                now,
                dt,
                cursor_x: hover_x,
                cursor_y: hover_y,
                screen_w: sw,
                screen_h: sh,
                accent_color: COLOR_VIOLET,
            });
            for ev in tw_audio {
                self.emit_audio(&mut cues, IntroAudioCue::Typewriter(ev));
            }
            return cues;
        }

        self.elapsed = (self.elapsed + dt).min(INTRO_TOTAL_DURATION);
        let t = self.elapsed;

        // Fire all scheduled catchy musical soundtrack beats up to `t`.
        while self.melody_idx < INTRO_MELODY.len() && INTRO_MELODY[self.melody_idx].at <= t {
            let beat = INTRO_MELODY[self.melody_idx];
            self.emit_audio(&mut cues, beat.cue);
            self.melody_idx += 1;
        }

        // ── Chapter 1: Point & Tap (0.0s .. 2.0s) ────────────────────────────
        if t < 2.0 {
            self.step_chapter_1(t, &geo, now, &mut cues);
        }
        // ── Chapter 2: Draw, Highlight & Smart Shapes (2.0s .. 4.7s) ─────────
        else if t < 4.7 {
            self.finish_chapter_1_if_needed();
            self.step_chapter_2(t, &geo, now, &mut cues);
        }
        // ── Chapter 3: Live Mechanical Typewriter (4.7s .. 7.3s) ─────────────
        else if t < 7.3 {
            self.finish_chapter_2_if_needed();
            self.step_chapter_3(t, &geo, now, &mut cues);
        }
        // ── Chapter 4: Spotlight Stage & Focus Stops (7.3s .. 9.1s) ──────────
        else if t < 9.1 {
            self.finish_chapter_3_if_needed(now, &mut cues);
            self.step_chapter_4(t, &geo, now, &mut cues);
        }
        // ── Chapter 5: Style Parade + Laser Smiley Finale (9.1s .. 11.6s) ────
        else {
            self.step_chapter_5(t, &geo, now, &mut cues);
        }

        let (tw_audio, _) = self.typewriter.update_frame(TypewriterFrame {
            now,
            dt,
            cursor_x: self.cursor.0,
            cursor_y: self.cursor.1,
            screen_w: sw,
            screen_h: sh,
            accent_color: self.ink.color,
        });
        for ev in tw_audio {
            self.emit_audio(&mut cues, IntroAudioCue::Typewriter(ev));
        }

        self.spotlight_render = self.spotlight.step(self.cursor.0, self.cursor.1, dt);

        if self.elapsed >= INTRO_TOTAL_DURATION - 1e-4 {
            self.finish_finale_if_needed(now, &mut cues);
            self.finished = true;
            self.idle_time = 0.0;
        }

        cues
    }

    fn step_chapter_1(
        &mut self,
        t: f32,
        geo: &StageGeo,
        now: Instant,
        cues: &mut Vec<IntroAudioCue>,
    ) {
        self.style_id = "lavender".to_string();
        self.live_chip = "Lavender toy · Tap".to_string();
        self.spotlight.set_enabled(true);
        self.spotlight.set_shape(SpotlightShape::Circle);
        self.spotlight
            .set_target_radius((geo.sw.min(geo.sh) * 0.44).clamp(240.0, 400.0));
        self.spotlight.set_target_dim_opacity(0.36);
        self.spotlight.set_pinned(true, geo.sw * 0.5, geo.sh * 0.44);

        let entry = (geo.sw * 0.78, geo.sh * 0.76);
        if t < 0.55 {
            let u = ease_out_cubic(seg_t(t, 0.0, 0.55));
            self.cursor = quad_bezier(entry, (geo.sw * 0.58, geo.sh * 0.58), geo.tap1, u);
        } else if t < 0.98 {
            let u = ease_in_out_cubic(seg_t(t, 0.62, 0.98));
            self.cursor = quad_bezier(geo.tap1, (geo.sw * 0.42, geo.sh * 0.30), geo.tap2, u);
        } else if t < 1.42 {
            let u = ease_in_out_cubic(seg_t(t, 1.06, 1.42));
            self.cursor = quad_bezier(geo.tap2, (geo.sw * 0.58, geo.sh * 0.30), geo.tap3, u);
        } else {
            let circle_start = (geo.circle_center.0 + geo.circle_r, geo.circle_center.1);
            let u = ease_in_out_cubic(seg_t(t, 1.50, 2.0));
            self.cursor = quad_bezier(geo.tap3, (geo.sw * 0.52, geo.sh * 0.54), circle_start, u);
        }

        if t >= 0.55 && !self.tap1_fired {
            self.tap1_fired = true;
            self.physics.press();
            self.push_ripple(geo.tap1.0, geo.tap1.1, COLOR_VIOLET, now);
            self.emit_audio(cues, IntroAudioCue::Tap(TapSoundChoice::Thock));
        }
        if t >= 0.63 && !self.tap1_released {
            self.tap1_released = true;
            self.physics.release();
        }

        if t >= 0.99 && !self.tap2_fired {
            self.tap2_fired = true;
            self.physics.press();
            self.push_ripple(geo.tap2.0, geo.tap2.1, COLOR_CYAN, now);
            self.emit_audio(cues, IntroAudioCue::Tap(TapSoundChoice::Pop));
        }
        if t >= 1.07 && !self.tap2_released {
            self.tap2_released = true;
            self.physics.release();
        }

        if t >= 1.43 && !self.tap3_fired {
            self.tap3_fired = true;
            self.physics.press();
            self.push_ripple(geo.tap3.0, geo.tap3.1, COLOR_PINK, now);
            self.emit_audio(cues, IntroAudioCue::Tap(TapSoundChoice::Thock));
        }
        if t >= 1.51 && !self.tap3_released {
            self.tap3_released = true;
            self.physics.release();
        }
    }

    fn finish_chapter_1_if_needed(&mut self) {
        if !self.tap3_released {
            self.tap3_released = true;
            self.physics.release();
        }
    }

    fn step_chapter_2(
        &mut self,
        t: f32,
        geo: &StageGeo,
        now: Instant,
        cues: &mut Vec<IntroAudioCue>,
    ) {
        self.style_id = "coral".to_string();
        self.spotlight
            .set_target_radius((geo.sw.min(geo.sh) * 0.48).clamp(280.0, 420.0));
        self.spotlight.set_target_dim_opacity(0.30);
        let pen_w = Self::pen_width(geo.sh);

        // Phase 2A: Freehand circle (2.02s..2.74s) -> Smart Shape Snap at 2.82s!
        if t < 2.95 {
            if !self.circle_started && t >= 2.02 {
                self.circle_started = true;
                self.live_chip = "Coral · Freehand".to_string();
                self.ink.color = COLOR_CORAL;
                let p0 = self.wobbly_circle_point(geo, 0.0);
                self.cursor = p0;
                self.physics.press();
                self.ink.begin(Point::new(p0.0, p0.1), pen_w);
            }
            if self.circle_started && !self.circle_snapped {
                let u = ease_in_out_cubic(seg_t(t, 2.02, 2.74));
                let pt = self.wobbly_circle_point(geo, u);
                self.cursor = pt;
                self.ink.extend(Point::new(pt.0, pt.1));
            }
            if t >= 2.80 && !self.circle_snapped {
                self.circle_snapped = true;
                // Ensure enough points even on a huge dt spike so Smart Shape always snaps cleanly.
                if self.ink.strokes.last().is_some_and(|s| s.points.len() < 16) {
                    for step in 1..=24 {
                        let u = step as f32 / 24.0;
                        let pt = self.wobbly_circle_point(geo, u);
                        self.ink.extend(Point::new(pt.0, pt.1));
                    }
                }
                if self.ink.try_snap_active_smart_shape().is_some() {
                    self.live_chip = "Smart Shape · Circle".to_string();
                    self.physics.micro_tap();
                    self.push_ripple(geo.circle_center.0, geo.circle_center.1, COLOR_CORAL, now);
                    self.emit_audio(cues, IntroAudioCue::SnapChime);
                }
                self.ink.end(0.0);
                self.physics.release();
                self.circle_ended = true;
            }
            if self.circle_ended {
                let u = ease_in_out_cubic(seg_t(t, 2.82, 3.05));
                let p_last = self.wobbly_circle_point(geo, 1.0);
                self.cursor = lerp2(p_last, geo.hl_start, u);
            }
        }
        // Phase 2B: Golden Translucent Highlighter sweep (3.05s..3.68s)
        else if t < 3.82 {
            if !self.circle_ended {
                self.circle_ended = true;
                self.ink.end(0.0);
                self.physics.release();
            }
            if t < 3.05 {
                let u = ease_in_out_cubic(seg_t(t, 2.82, 3.05));
                let p_last = self.wobbly_circle_point(geo, 1.0);
                self.cursor = lerp2(p_last, geo.hl_start, u);
            } else {
                if !self.hl_started {
                    self.hl_started = true;
                    self.live_chip = "Highlighter".to_string();
                    self.ink.color = COLOR_GOLD;
                    self.cursor = geo.hl_start;
                    self.physics.press();
                    self.ink
                        .begin_highlighter(Point::new(geo.hl_start.0, geo.hl_start.1), pen_w * 1.15);
                    self.emit_audio(cues, IntroAudioCue::Tap(TapSoundChoice::Wood));
                }
                if !self.hl_ended {
                    let u = ease_in_out_cubic(seg_t(t, 3.05, 3.62));
                    let x = lerp(geo.hl_start.0, geo.hl_end.0, u);
                    let y = geo.hl_start.1 + (u * PI).sin() * 3.0;
                    self.cursor = (x, y);
                    self.ink.extend(Point::new(x, y));
                }
                if t >= 3.64 && !self.hl_ended {
                    self.hl_ended = true;
                    self.ink.end(0.0);
                    self.physics.release();
                }
                if self.hl_ended {
                    let u = ease_in_out_cubic(seg_t(t, 3.64, 3.84));
                    self.cursor = lerp2(geo.hl_end, geo.arrow_start, u);
                }
            }
        }
        // Phase 2C: Crisp Electric-Blue Callout Arrow pointing at Smart Circle (3.84s..4.55s)
        else {
            if !self.hl_ended {
                self.hl_ended = true;
                self.ink.end(0.0);
                self.physics.release();
            }
            if t < 3.84 {
                let u = ease_in_out_cubic(seg_t(t, 3.64, 3.84));
                self.cursor = lerp2(geo.hl_end, geo.arrow_start, u);
            } else {
                if !self.arrow_started {
                    self.arrow_started = true;
                    self.live_chip = "Callout Arrow".to_string();
                    self.ink.color = COLOR_BLUE;
                    self.cursor = geo.arrow_start;
                    self.physics.press();
                    self.ink
                        .begin(Point::new(geo.arrow_start.0, geo.arrow_start.1), pen_w * 1.05);
                    self.ink.set_arrow(true);
                }
                if !self.arrow_ended {
                    let u = ease_in_out_cubic(seg_t(t, 3.84, 4.46));
                    let pt = quad_bezier(geo.arrow_start, geo.arrow_ctrl, geo.arrow_end, u);
                    self.cursor = pt;
                    self.ink.extend(Point::new(pt.0, pt.1));
                }
                if t >= 4.48 && !self.arrow_ended {
                    self.arrow_ended = true;
                    self.ink.end(0.0);
                    self.physics.release();
                    self.push_ripple(geo.arrow_end.0, geo.arrow_end.1, COLOR_BLUE, now);
                    self.emit_audio(cues, IntroAudioCue::Tap(TapSoundChoice::Snap));
                }
            }
        }
    }

    fn wobbly_circle_point(&self, geo: &StageGeo, u: f32) -> (f32, f32) {
        // Full 375° loop with subtle organic wobble so it clearly looks hand-sketched before snap.
        let angle = -0.3 + u * (TAU * 1.04);
        let wobble = 1.0 + 0.048 * (angle * 3.0).sin() - 0.032 * (angle * 2.0).cos();
        let r = geo.circle_r * wobble;
        (
            geo.circle_center.0 + angle.cos() * r,
            geo.circle_center.1 + angle.sin() * r,
        )
    }

    fn finish_chapter_2_if_needed(&mut self) {
        if self.ink.is_drawing() {
            self.ink.end(0.0);
        }
        self.physics.release();
        self.circle_ended = true;
        self.hl_ended = true;
        self.arrow_ended = true;
    }

    fn step_chapter_3(
        &mut self,
        t: f32,
        geo: &StageGeo,
        now: Instant,
        cues: &mut Vec<IntroAudioCue>,
    ) {
        self.style_id = "robot".to_string();
        self.live_chip = "Robot · Typewriter".to_string();
        if !self.ch3_entered {
            self.ch3_entered = true;
            self.spotlight.set_target_dim_opacity(0.38);
            self.spotlight.set_pinned(true, geo.sw * 0.5, geo.sh * 0.36);
        }

        let font_scale = self.typewriter.font_scale();
        let l1_chars: Vec<char> = LINE1_TEXT.chars().collect();
        let l2_chars: Vec<char> = LINE2_TEXT.chars().collect();
        let l1_start_x = centered_typewriter_cursor_x(l1_chars.len(), geo.sw, font_scale);
        let l2_start_x = centered_typewriter_cursor_x(l2_chars.len(), geo.sw, font_scale);
        let adv = CELL_ADVANCE_PX * font_scale;

        // Line 1: "POINT. DRAW. TYPE." typed from 4.78s..5.72s
        if t < 5.95 {
            let frac = seg_t(t, 4.78, 5.72);
            let target_count = ((frac * l1_chars.len() as f32).ceil() as usize).min(l1_chars.len());
            while self.line1_chars_typed < target_count {
                let ch = l1_chars[self.line1_chars_typed];
                let evs = self.typewriter.type_char(
                    ch,
                    l1_start_x,
                    geo.line1_y,
                    geo.sw,
                    COLOR_MINT,
                    now,
                );
                for ev in evs {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
                self.physics.micro_tap();
                self.line1_chars_typed += 1;
            }
            // Hand rides smoothly just under the live typing caret!
            let caret_x = l1_start_x + self.line1_chars_typed as f32 * adv;
            let caret_y = geo.line1_y + 44.0 * font_scale;
            if t < 4.78 {
                let u = ease_out_cubic(seg_t(t, 4.70, 4.78));
                self.cursor = lerp2(self.cursor, (l1_start_x, caret_y), u);
            } else {
                self.cursor = (caret_x.min(geo.sw - 40.0), caret_y);
            }
            if t >= 5.78 && !self.line1_committed {
                self.line1_committed = true;
                if let Some(ev) = self.typewriter.pin_current(now) {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
            }
        }
        // Line 2: "LIVE ON ANY SCREEN" typed from 5.98s..6.95s
        else {
            if !self.line1_committed {
                self.line1_committed = true;
                if let Some(ev) = self.typewriter.pin_current(now) {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
            }
            let frac = seg_t(t, 5.98, 6.95);
            let target_count = ((frac * l2_chars.len() as f32).ceil() as usize).min(l2_chars.len());
            while self.line2_chars_typed < target_count {
                let ch = l2_chars[self.line2_chars_typed];
                let evs = self.typewriter.type_char(
                    ch,
                    l2_start_x,
                    geo.line2_y,
                    geo.sw,
                    COLOR_VIOLET,
                    now,
                );
                for ev in evs {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
                self.physics.micro_tap();
                self.line2_chars_typed += 1;
            }
            let caret_x = l2_start_x + self.line2_chars_typed as f32 * adv;
            let caret_y = geo.line2_y + 44.0 * font_scale;
            self.cursor = (caret_x.min(geo.sw - 40.0), caret_y);

            if t >= 7.02 && !self.line2_committed {
                self.line2_committed = true;
                if let Some(ev) = self.typewriter.pin_current(now) {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
            }
        }
    }

    fn finish_chapter_3_if_needed(&mut self, now: Instant, cues: &mut Vec<IntroAudioCue>) {
        if !self.line2_committed {
            self.line2_committed = true;
            if let Some(ev) = self.typewriter.pin_current(now) {
                self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
            }
        }
    }

    fn step_chapter_4(
        &mut self,
        t: f32,
        geo: &StageGeo,
        now: Instant,
        cues: &mut Vec<IntroAudioCue>,
    ) {
        self.style_id = "astro".to_string();

        // Stop #1: Circle locked onto the Coral Smart Circle (7.30s..8.00s)
        if !self.ch4_entered {
            self.ch4_entered = true;
            self.live_chip = "Spotlight · Circle #1".to_string();
            self.spotlight.clear_stops();
            self.spotlight.set_enabled(true);
            self.spotlight.set_shape(SpotlightShape::Circle);
            self.spotlight
                .set_target_radius((geo.circle_r * 1.48).clamp(115.0, 175.0));
            self.spotlight.set_target_dim_opacity(0.68);
            self.spotlight
                .add_stop(geo.circle_center.0, geo.circle_center.1, None);
            let _ = self.spotlight.jump_to_stop(0);
            self.physics.micro_tap();
            self.push_ripple(geo.circle_center.0, geo.circle_center.1, COLOR_CYAN, now);
            self.emit_audio(cues, IntroAudioCue::SnapChime);
        }

        // Stop #2: Rounded Box gliding onto the Golden Highlighter zone (7.90s..8.50s)
        if t >= 7.90 && !self.stop2_fired {
            self.stop2_fired = true;
            self.live_chip = "Spotlight · Box #2".to_string();
            let hl_mid = (
                (geo.hl_start.0 + geo.hl_end.0) * 0.5,
                geo.hl_start.1,
            );
            self.spotlight.set_shape(SpotlightShape::Rect);
            self.spotlight
                .pin_rect_cutout(geo.hl_start.0 - 44.0, geo.hl_start.1 - 54.0, geo.hl_end.0 + 44.0, geo.hl_end.1 + 54.0);
            self.spotlight.add_stop(hl_mid.0, hl_mid.1, None);
            let _ = self.spotlight.jump_to_stop(1);
            self.physics.micro_tap();
            self.push_ripple(hl_mid.0, hl_mid.1, COLOR_GOLD, now);
            self.emit_audio(cues, IntroAudioCue::SnapChime);
        }

        // Stop #3: Reading Slit sweeping across the Typewriter headlines (8.50s..9.10s)
        if t >= 8.50 && !self.stop3_fired {
            self.stop3_fired = true;
            self.live_chip = "Spotlight · Reading Slit".to_string();
            let slit_y = (geo.line1_y + geo.line2_y) * 0.5;
            self.spotlight.set_shape(SpotlightShape::Slit);
            self.spotlight.set_target_radius(195.0);
            self.spotlight.add_stop(geo.sw * 0.5, slit_y, None);
            let _ = self.spotlight.jump_to_stop(2);
            self.physics.micro_tap();
            self.emit_audio(cues, IntroAudioCue::SnapChime);
        }

        // Hand floats expressively beside each spotlight stop.
        let p1 = (geo.circle_center.0 + geo.circle_r * 0.55, geo.circle_center.1 + geo.circle_r * 0.55);
        let p2 = ((geo.hl_start.0 + geo.hl_end.0) * 0.5, geo.hl_start.1 + 36.0);
        let p3 = (geo.sw * 0.52, geo.line2_y + 42.0);
        if t < 7.90 {
            let u = ease_out_cubic(seg_t(t, 7.30, 7.72));
            self.cursor = lerp2(self.cursor, p1, u);
        } else if t < 8.50 {
            let u = ease_in_out_cubic(seg_t(t, 7.90, 8.32));
            self.cursor = lerp2(p1, p2, u);
        } else {
            let u = ease_in_out_cubic(seg_t(t, 8.50, 8.95));
            self.cursor = lerp2(p2, p3, u);
        }
    }

    fn step_chapter_5(
        &mut self,
        t: f32,
        geo: &StageGeo,
        now: Instant,
        cues: &mut Vec<IntroAudioCue>,
    ) {
        if !self.ch5_entered {
            self.ch5_entered = true;
            // Clear the stage dramatically with typewriter Zip + fading ink.
            self.spotlight.clear_stops();
            self.spotlight.set_shape(SpotlightShape::Circle);
            self.spotlight
                .set_target_radius((geo.sw.min(geo.sh) * 0.44).clamp(240.0, 390.0));
            self.spotlight.set_target_dim_opacity(0.34);
            self.spotlight.set_pinned(false, self.cursor.0, self.cursor.1);
            self.ink.unhold_and_fade(0.5);
            if self.typewriter.dismiss_all_active(now) {
                self.emit_audio(cues, IntroAudioCue::Typewriter(TypewriterAudioEvent::Zip));
            }
        }

        // Phase 5A: Rapid-fire Style Parade (9.12s..10.06s)
        let parade_u = seg_t(t, 9.12, 10.06);
        if t < 10.08 {
            // Sweeping figure-8 dance across center stage.
            let phase = parade_u * TAU;
            let cx = geo.sw * 0.5 + phase.sin() * (geo.sw * 0.19);
            let cy = geo.sh * 0.40 + (phase * 2.0).sin() * (geo.sh * 0.08);
            self.cursor = (cx, cy);

            let desired_idx = ((parade_u * PARADE_STYLES.len() as f32).floor() as usize)
                .min(PARADE_STYLES.len() - 1);
            if self.parade_index <= desired_idx {
                while self.parade_index <= desired_idx {
                    let (id, label, color, sound) = PARADE_STYLES[self.parade_index];
                    self.style_id = id.to_string();
                    self.live_chip = label.to_string();
                    self.ink.color = color;
                    self.physics.micro_tap();
                    self.push_ripple(cx, cy, color, now);
                    self.emit_audio(
                        cues,
                        IntroAudioCue::TapPitched {
                            choice: sound,
                            pitch: 1.0 + self.parade_index as f32 * 0.06,
                            volume: 0.72,
                        },
                    );
                    self.parade_index += 1;
                }
            }
        }
        // Phase 5B: Glowing Laser Smiley Face! (10.08s..11.36s)
        else if t < 11.38 {
            self.style_id = "laser".to_string();
            self.spotlight.set_pinned(true, geo.smiley_center.0, geo.smiley_center.1 + 14.0);
            self.spotlight
                .set_target_radius((geo.smiley_r * 2.15).clamp(210.0, 320.0));
            self.spotlight.set_target_dim_opacity(0.32);

            let (scx, scy) = geo.smiley_center;
            let r = geo.smiley_r;
            let pen_w = Self::pen_width(geo.sh) * 1.25;
            let left_eye = (scx - r * 0.34, scy - r * 0.20);
            let right_eye = (scx + r * 0.34, scy - r * 0.20);

            // 1. Draw glowing golden smiley face circle (10.10s..10.56s) -> snap crisp!
            if t < 10.64 {
                if !self.smiley_face_started && t >= 10.10 {
                    self.smiley_face_started = true;
                    self.live_chip = "Laser · Smiley!".to_string();
                    self.ink.clear();
                    self.ink.color = COLOR_GOLD;
                    let p0 = (scx + r, scy);
                    self.cursor = p0;
                    self.ink.begin(Point::new(p0.0, p0.1), pen_w);
                    self.emit_audio(
                        cues,
                        IntroAudioCue::TapPitched {
                            choice: TapSoundChoice::Pew,
                            pitch: 1.15,
                            volume: 0.68,
                        },
                    );
                }
                if self.smiley_face_started && !self.smiley_face_snapped {
                    let u = ease_in_out_cubic(seg_t(t, 10.10, 10.54));
                    let angle = u * (TAU * 1.03);
                    let pt = (scx + angle.cos() * r, scy + angle.sin() * r);
                    self.cursor = pt;
                    self.ink.extend(Point::new(pt.0, pt.1));
                }
                if t >= 10.56 && !self.smiley_face_snapped {
                    self.smiley_face_snapped = true;
                    if self.ink.strokes.last().is_some_and(|s| s.points.len() < 16) {
                        for step in 1..=28 {
                            let angle = (step as f32 / 28.0) * (TAU * 1.03);
                            self.ink.extend(Point::new(
                                scx + angle.cos() * r,
                                scy + angle.sin() * r,
                            ));
                        }
                    }
                    let _ = self.ink.try_snap_active_smart_shape();
                    self.ink.end(0.0);
                    self.push_ripple(scx, scy, COLOR_GOLD, now);
                }
                if self.smiley_face_snapped {
                    let u = ease_out_cubic(seg_t(t, 10.56, 10.64));
                    self.cursor = lerp2((scx + r, scy), left_eye, u);
                }
            }
            // 2. Left eye dot + boop! (10.64s..10.80s)
            else if t < 10.82 {
                if !self.smiley_face_snapped {
                    self.smiley_face_snapped = true;
                    let _ = self.ink.try_snap_active_smart_shape();
                    self.ink.end(0.0);
                }
                if !self.smiley_left_eye && t >= 10.66 {
                    self.smiley_left_eye = true;
                    self.cursor = left_eye;
                    self.ink.color = COLOR_GOLD;
                    let eye_r = (r * 0.085).clamp(5.5, 11.0);
                    self.ink.begin(Point::new(left_eye.0 + eye_r, left_eye.1), pen_w * 1.15);
                    for step in 1..=14 {
                        let a = (step as f32 / 14.0) * TAU;
                        self.ink.extend(Point::new(
                            left_eye.0 + a.cos() * eye_r,
                            left_eye.1 + a.sin() * eye_r,
                        ));
                    }
                    self.ink.end(0.0);
                    self.push_ripple(left_eye.0, left_eye.1, COLOR_CYAN, now);
                    self.emit_audio(
                        cues,
                        IntroAudioCue::TapPitched {
                            choice: TapSoundChoice::Boop,
                            pitch: 1.18,
                            volume: 0.78,
                        },
                    );
                }
                let u = ease_in_out_cubic(seg_t(t, 10.68, 10.82));
                self.cursor = lerp2(left_eye, right_eye, u);
            }
            // 3. Right eye cheeky happy wink + pop! (10.82s..10.95s)
            else if t < 10.95 {
                if !self.smiley_right_eye {
                    self.smiley_right_eye = true;
                    self.cursor = right_eye;
                    self.ink.color = COLOR_GOLD;
                    let wink_w = (r * 0.14).clamp(9.0, 18.0);
                    let wink_h = (r * 0.09).clamp(6.0, 12.0);
                    self.ink.begin(
                        Point::new(right_eye.0 - wink_w, right_eye.1 + wink_h * 0.35),
                        pen_w * 1.05,
                    );
                    for step in 1..=10 {
                        let u = step as f32 / 10.0;
                        let x = lerp(right_eye.0 - wink_w, right_eye.0 + wink_w, u);
                        let y = right_eye.1 + wink_h * 0.35 - (u * PI).sin() * wink_h;
                        self.ink.extend(Point::new(x, y));
                    }
                    self.ink.end(0.0);
                    self.push_ripple(right_eye.0, right_eye.1, COLOR_PINK, now);
                    self.emit_audio(
                        cues,
                        IntroAudioCue::TapPitched {
                            choice: TapSoundChoice::Pop,
                            pitch: 1.25,
                            volume: 0.80,
                        },
                    );
                }
                let smile_start = (scx - r * 0.45, scy + r * 0.12);
                let u = ease_in_out_cubic(seg_t(t, 10.84, 10.95));
                self.cursor = lerp2(right_eye, smile_start, u);
            }
            // 4. Big joyous U-smile sweep! (10.95s..11.36s)
            else {
                let smile_p0 = (scx - r * 0.45, scy + r * 0.12);
                let smile_ctrl = (scx, scy + r * 0.68);
                let smile_p2 = (scx + r * 0.45, scy + r * 0.12);
                if !self.smiley_mouth_started {
                    self.smiley_mouth_started = true;
                    self.live_chip = "Happy Tappy!".to_string();
                    self.ink.color = COLOR_CORAL;
                    self.cursor = smile_p0;
                    self.ink.begin(Point::new(smile_p0.0, smile_p0.1), pen_w * 1.18);
                }
                if !self.smiley_mouth_ended {
                    let u = ease_in_out_cubic(seg_t(t, 10.95, 11.32));
                    let pt = quad_bezier(smile_p0, smile_ctrl, smile_p2, u);
                    self.cursor = pt;
                    self.ink.extend(Point::new(pt.0, pt.1));
                }
                if t >= 11.33 && !self.smiley_mouth_ended {
                    self.smiley_mouth_ended = true;
                    self.ink.end(0.0);
                    self.push_ripple(smile_p2.0, smile_p2.1, COLOR_GOLD, now);
                    self.push_ripple(scx, scy, COLOR_CORAL, now);
                }
            }
        }
        // Phase 5C: Celebratory "MEET TAPPY" stamp under the smiley! (11.38s..11.60s)
        else {
            if !self.smiley_mouth_ended {
                self.smiley_mouth_ended = true;
                if self.ink.is_drawing() {
                    self.ink.end(0.0);
                }
            }
            self.style_id = "lavender".to_string();
            self.live_chip = "Happy & ready!".to_string();
            self.ink.color = COLOR_VIOLET;
            self.spotlight.set_pinned(true, geo.sw * 0.5, geo.sh * 0.44);
            self.spotlight
                .set_target_radius((geo.sw.min(geo.sh) * 0.46).clamp(260.0, 420.0));
            self.spotlight.set_target_dim_opacity(0.28);

            let font_scale = (self.typewriter.font_scale() * 1.10).clamp(0.85, 1.18);
            let chars: Vec<char> = FINALE_TEXT.chars().collect();
            let start_x = centered_typewriter_cursor_x(chars.len(), geo.sw, font_scale);
            let frac = seg_t(t, 11.38, 11.54);
            let target = ((frac * chars.len() as f32).ceil() as usize).min(chars.len());
            while self.finale_chars_typed < target {
                let ch = chars[self.finale_chars_typed];
                let evs = self.typewriter.type_char(
                    ch,
                    start_x,
                    geo.finale_y,
                    geo.sw,
                    COLOR_VIOLET,
                    now,
                );
                for ev in evs {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
                self.physics.micro_tap();
                self.finale_chars_typed += 1;
            }
            let target_cursor = (geo.sw * 0.5, (geo.finale_y + 68.0).min(geo.sh * 0.72));
            let u = ease_out_cubic(seg_t(t, 11.38, 11.58));
            self.cursor = lerp2(self.cursor, target_cursor, u);

            if t >= 11.54 && !self.finale_committed {
                self.finale_committed = true;
                if let Some(ev) = self.typewriter.pin_current(now) {
                    self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
                }
                self.push_ripple(geo.sw * 0.5, geo.finale_y, COLOR_VIOLET, now);
                self.push_ripple(geo.smiley_center.0, geo.smiley_center.1, COLOR_GOLD, now);
            }
        }
    }

    fn finish_finale_if_needed(&mut self, now: Instant, cues: &mut Vec<IntroAudioCue>) {
        if !self.finale_committed {
            self.finale_committed = true;
            if let Some(ev) = self.typewriter.pin_current(now) {
                self.emit_audio(cues, IntroAudioCue::Typewriter(ev));
            }
        }
    }
}

struct StageGeo {
    sw: f32,
    sh: f32,
    tap1: (f32, f32),
    tap2: (f32, f32),
    tap3: (f32, f32),
    circle_center: (f32, f32),
    circle_r: f32,
    hl_start: (f32, f32),
    hl_end: (f32, f32),
    arrow_start: (f32, f32),
    arrow_ctrl: (f32, f32),
    arrow_end: (f32, f32),
    line1_y: f32,
    line2_y: f32,
    smiley_center: (f32, f32),
    smiley_r: f32,
    finale_y: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn chapters_cover_full_timeline_contiguously() {
        assert_eq!(INTRO_CHAPTERS.len(), 5);
        assert_eq!(INTRO_CHAPTERS[0].start, 0.0);
        for (i, ch) in INTRO_CHAPTERS.iter().enumerate() {
            assert_eq!(ch.index, i);
            assert!(ch.end > ch.start);
            if i > 0 {
                assert!(
                    (ch.start - INTRO_CHAPTERS[i - 1].end).abs() < 1e-5,
                    "chapter {i} does not start where previous ended"
                );
            }
        }
        assert!((INTRO_CHAPTERS.last().unwrap().end - INTRO_TOTAL_DURATION).abs() < 1e-5);
    }

    #[test]
    fn full_playback_exercises_all_five_capabilities_cleanly() {
        let mut now = Instant::now();
        let mut intro = IntroShowcase::new(1440.0, 900.0, false, now);
        let mut saw_styles = std::collections::HashSet::new();
        let mut saw_smart_circle = false;
        let mut saw_highlighter = false;
        let mut saw_arrow = false;
        let mut saw_typewriter_lines = false;
        let mut saw_focus_stops = false;
        let mut saw_laser = false;
        let mut audio_count = 0usize;

        let dt = 1.0 / 60.0;
        for _ in 0..760 {
            now += Duration::from_secs_f32(dt);
            let cues = intro.step(dt, 1440.0, 900.0, now);
            audio_count += cues.len();
            assert!(intro.cursor.0.is_finite() && intro.cursor.1.is_finite());
            saw_styles.insert(intro.style_id.clone());
            if intro.style_id == "laser" {
                saw_laser = true;
            }
            if intro.live_chip.contains("Smart Shape") {
                saw_smart_circle = true;
            }
            if intro.ink.strokes.iter().any(|s| s.highlighter) {
                saw_highlighter = true;
            }
            if intro.ink.strokes.iter().any(|s| s.arrow) {
                saw_arrow = true;
            }
            if intro.typewriter.strips().len() >= 2 {
                saw_typewriter_lines = true;
            }
            if intro.spotlight.stops().len() >= 3 {
                saw_focus_stops = true;
            }
        }

        assert!(intro.is_finished(), "intro should finish within ~12s");
        assert!(saw_smart_circle, "Chapter 2 must trigger Smart Shape snap");
        assert!(saw_highlighter, "Chapter 2 must draw a highlighter stroke");
        assert!(saw_arrow, "Chapter 2 must draw a callout arrow");
        assert!(saw_typewriter_lines, "Chapter 3 must stamp both typewriter headlines");
        assert!(saw_focus_stops, "Chapter 4 must create 3 Spotlight Stage Focus Stops");
        assert!(saw_laser, "Chapter 5 must feature the laser pointer drawing the smiley");
        assert!(
            intro.ink.strokes.len() >= 4,
            "Chapter 5 finale must leave the 4-stroke laser smiley on screen (face, eyes, smile), got {}",
            intro.ink.strokes.len()
        );
        assert!(saw_styles.len() >= 7, "expected >= 7 styles in parade, got {saw_styles:?}");
        assert!(audio_count > 60, "expected catchy synchronized musical cues, got {audio_count}");

        // Auto-close triggers smoothly after `INTRO_AUTO_CLOSE_DELAY` once finished.
        assert!(!intro.should_auto_close());
        for _ in 0..100 {
            now += Duration::from_secs_f32(dt);
            let _ = intro.step(dt, 1440.0, 900.0, now);
        }
        assert!(intro.should_auto_close(), "intro must auto-close after finale hold");

        // Finale strip "MEET TAPPY" should be visible and pinned.
        let texts: Vec<String> = intro
            .typewriter
            .export_strips()
            .into_iter()
            .map(|s| s.text)
            .collect();
        assert!(
            texts.iter().any(|t| t == FINALE_TEXT),
            "expected finale strip '{FINALE_TEXT}', got {texts:?}"
        );
    }

    #[test]
    fn pause_mute_seek_and_replay_behave_deterministically() {
        let mut now = Instant::now();
        let mut intro = IntroShowcase::new(1920.0, 1080.0, false, now);

        intro.toggle_pause();
        assert!(intro.is_paused());
        let t_before = intro.elapsed();
        let cues = intro.step(0.05, 1920.0, 1080.0, now);
        assert!(cues.is_empty());
        assert_eq!(intro.elapsed(), t_before);

        intro.toggle_pause();
        intro.toggle_mute();
        assert!(intro.is_muted());
        now += Duration::from_millis(600);
        let cues = intro.step(0.05, 1920.0, 1080.0, now);
        assert!(cues.is_empty(), "muted intro must emit zero audio cues");

        // Seek directly to Chapter 4 (Spotlight Stage) and verify prior ink & strips exist.
        intro.seek_to_chapter(3, 1920.0, 1080.0, now);
        assert_eq!(intro.chapter_index(), 3);
        assert!(!intro.ink.strokes.is_empty());
        assert!(!intro.typewriter.strips().is_empty());

        // Replay resets cleanly to Chapter 1.
        intro.replay(1920.0, 1080.0, now);
        assert_eq!(intro.elapsed(), 0.0);
        assert_eq!(intro.chapter_index(), 0);
        assert!(intro.ink.strokes.is_empty());
        assert!(intro.typewriter.strips().is_empty());
    }

    #[test]
    fn handles_tiny_and_non_finite_screen_sizes_safely() {
        let now = Instant::now();
        let mut intro = IntroShowcase::new(f32::NAN, -100.0, true, now);
        for _ in 0..40 {
            let _ = intro.step(0.03, 640.0, 480.0, now);
            assert!(intro.cursor.0.is_finite() && intro.cursor.1.is_finite());
        }
    }
}
