use serde::{Deserialize, Serialize};

pub const SPOTLIGHT_RADIUS_MIN: f32 = 80.0;
pub const SPOTLIGHT_RADIUS_MAX: f32 = 420.0;
pub const SPOTLIGHT_DIM_MIN: f32 = 0.15;
pub const SPOTLIGHT_DIM_MAX: f32 = 0.85;
pub const SPOTLIGHT_RECT_HALF_W_MIN: f32 = 40.0;
pub const SPOTLIGHT_RECT_HALF_W_MAX: f32 = 960.0;
pub const SPOTLIGHT_RECT_HALF_H_MIN: f32 = 28.0;
pub const SPOTLIGHT_RECT_HALF_H_MAX: f32 = 600.0;
const SPOTLIGHT_COORD_LIMIT: f32 = 16_384.0;
pub const MAX_FOCUS_STOPS: usize = 24;

/// Geometric mask shape for Cursor Spotlight / Spotlight Stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpotlightShape {
    #[default]
    Circle,
    Slit,
    Rect,
}

impl SpotlightShape {
    pub const ALL: &'static [SpotlightShape] = &[
        SpotlightShape::Circle,
        SpotlightShape::Slit,
        SpotlightShape::Rect,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Slit => "slit",
            Self::Rect => "rect",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Circle => "Circle",
            Self::Slit => "Reading Slit",
            Self::Rect => "Box",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Circle => Self::Slit,
            Self::Slit => Self::Rect,
            Self::Rect => Self::Circle,
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "circle" | "round" | "dot" => Some(Self::Circle),
            "slit" | "band" | "bar" | "reading" | "line" => Some(Self::Slit),
            "rect" | "box" | "rectangle" | "window" => Some(Self::Rect),
            _ => None,
        }
    }

    pub fn shader_mode(self) -> f32 {
        match self {
            Self::Circle => 0.0,
            Self::Slit => 1.0,
            Self::Rect => 2.0,
        }
    }
}

fn default_stop_radius() -> f32 {
    180.0
}

fn default_stop_half_w() -> f32 {
    240.0
}

fn default_stop_half_h() -> f32 {
    140.0
}

/// A saved numbered focus beacon for Spotlight Stage guided presentations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FocusStop {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub shape: SpotlightShape,
    #[serde(default = "default_stop_radius")]
    pub radius: f32,
    #[serde(default = "default_stop_half_w")]
    pub half_w: f32,
    #[serde(default = "default_stop_half_h")]
    pub half_h: f32,
    #[serde(default)]
    pub caption: Option<String>,
}

impl FocusStop {
    pub fn sanitized(&self) -> Self {
        let caption = self
            .caption
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(96).collect());
        Self {
            x: sanitize_coord(self.x, 400.0),
            y: sanitize_coord(self.y, 300.0),
            shape: self.shape,
            radius: if self.radius.is_finite() {
                self.radius.clamp(SPOTLIGHT_RADIUS_MIN, SPOTLIGHT_RADIUS_MAX)
            } else {
                default_stop_radius()
            },
            half_w: if self.half_w.is_finite() {
                self.half_w
                    .clamp(SPOTLIGHT_RECT_HALF_W_MIN, SPOTLIGHT_RECT_HALF_W_MAX)
            } else {
                default_stop_half_w()
            },
            half_h: if self.half_h.is_finite() {
                self.half_h
                    .clamp(SPOTLIGHT_RECT_HALF_H_MIN, SPOTLIGHT_RECT_HALF_H_MAX)
            } else {
                default_stop_half_h()
            },
            caption,
        }
    }
}

/// Rendered frame snapshot for the Spotlight shader & Focus Stop overlay beacons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpotlightRenderState {
    pub visible: bool,
    pub shape: SpotlightShape,
    pub center: [f32; 2],
    pub radius: f32,
    pub half_size: [f32; 2],
    pub dim_opacity: f32,
    pub feather: f32,
    pub rim_opacity: f32,
    pub pinned: bool,
}

impl Default for SpotlightRenderState {
    fn default() -> Self {
        Self {
            visible: false,
            shape: SpotlightShape::Circle,
            center: [0.0, 0.0],
            radius: 180.0,
            half_size: [240.0, 140.0],
            dim_opacity: 0.0,
            feather: 40.0,
            rim_opacity: 0.0,
            pinned: false,
        }
    }
}

/// Frame-rate-independent spring controller for Spotlight animations, pinning, and Focus Stops.
#[derive(Debug, Clone)]
pub struct SpotlightController {
    pub enabled: bool,
    pub shape: SpotlightShape,
    pub target_radius: f32,
    pub target_dim_opacity: f32,
    pub pinned: bool,
    pinned_center: [f32; 2],
    target_half_size: [f32; 2],

    // Animated current values
    current_alpha: f32,
    current_center: [f32; 2],
    center_initialized: bool,
    unpin_settling: bool,
    current_radius: f32,
    current_half_size: [f32; 2],
    current_dim_opacity: f32,

    // Spotlight Stage guided tour stops
    stops: Vec<FocusStop>,
    active_stop: Option<usize>,
}

impl Default for SpotlightController {
    fn default() -> Self {
        Self::new(false, SpotlightShape::Circle, 180.0, 0.55)
    }
}

impl SpotlightController {
    const LAMBDA_ALPHA: f32 = 15.0;
    const LAMBDA_POS: f32 = 16.0;
    const LAMBDA_SIZE: f32 = 16.0;

    pub fn new(enabled: bool, shape: SpotlightShape, radius: f32, dim_opacity: f32) -> Self {
        let r = sanitize_radius(radius);
        let d = sanitize_dim(dim_opacity);
        Self {
            enabled,
            shape,
            target_radius: r,
            target_dim_opacity: d,
            pinned: false,
            pinned_center: [0.0, 0.0],
            target_half_size: default_half_size_for_radius(r),
            current_alpha: if enabled { 1.0 } else { 0.0 },
            current_center: [0.0, 0.0],
            center_initialized: false,
            unpin_settling: false,
            current_radius: r,
            current_half_size: default_half_size_for_radius(r),
            current_dim_opacity: d,
            stops: Vec::new(),
            active_stop: None,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.active_stop = None;
        }
    }

    pub fn set_shape(&mut self, shape: SpotlightShape) {
        self.shape = shape;
        if shape == SpotlightShape::Rect {
            // Keep rect box generously proportioned to current radius if unpinned.
            if !self.pinned {
                self.target_half_size = default_half_size_for_radius(self.target_radius);
            }
        }
    }

    pub fn cycle_shape(&mut self) -> SpotlightShape {
        let next = self.shape.next();
        self.set_shape(next);
        next
    }

    pub fn set_target_radius(&mut self, radius: f32) {
        self.target_radius = sanitize_radius(radius);
        if self.shape == SpotlightShape::Rect && !self.pinned {
            self.target_half_size = default_half_size_for_radius(self.target_radius);
        }
    }

    pub fn set_target_dim_opacity(&mut self, dim: f32) {
        self.target_dim_opacity = sanitize_dim(dim);
    }

    /// Adjusts spotlight size (or box dimensions) via scroll delta.
    pub fn adjust_radius_by(&mut self, delta_px: f32) -> f32 {
        if !delta_px.is_finite() {
            return self.target_radius;
        }
        let prev_radius = self.target_radius.max(1.0);
        self.target_radius = sanitize_radius(self.target_radius + delta_px);
        if self.shape == SpotlightShape::Rect {
            if self.pinned {
                // Preserve custom pinned cutout aspect ratio while resizing via scroll wheel.
                let ratio = (self.target_radius / prev_radius).clamp(0.5, 2.0);
                self.target_half_size = [
                    (self.target_half_size[0] * ratio)
                        .clamp(SPOTLIGHT_RECT_HALF_W_MIN, SPOTLIGHT_RECT_HALF_W_MAX),
                    (self.target_half_size[1] * ratio)
                        .clamp(SPOTLIGHT_RECT_HALF_H_MIN, SPOTLIGHT_RECT_HALF_H_MAX),
                ];
            } else {
                let scale = (self.target_radius / 180.0).clamp(0.45, 2.5);
                self.target_half_size = [
                    (240.0 * scale).clamp(SPOTLIGHT_RECT_HALF_W_MIN, SPOTLIGHT_RECT_HALF_W_MAX),
                    (140.0 * scale).clamp(SPOTLIGHT_RECT_HALF_H_MIN, SPOTLIGHT_RECT_HALF_H_MAX),
                ];
            }
        }
        self.target_radius
    }

    /// Adjusts dim opacity via Shift+scroll delta.
    pub fn adjust_dim_by(&mut self, delta: f32) -> f32 {
        if !delta.is_finite() {
            return self.target_dim_opacity;
        }
        self.target_dim_opacity = sanitize_dim(self.target_dim_opacity + delta);
        self.target_dim_opacity
    }

    /// Pins the spotlight at `(x, y)` (or unpins back to following the live cursor).
    pub fn set_pinned(&mut self, pinned: bool, cursor_x: f32, cursor_y: f32) {
        let was_pinned = self.pinned;
        self.pinned = pinned;
        if pinned {
            if cursor_x.is_finite() && cursor_y.is_finite() {
                self.pinned_center = [
                    sanitize_coord(cursor_x, 0.0),
                    sanitize_coord(cursor_y, 0.0),
                ];
            } else if self.center_initialized {
                self.pinned_center = self.current_center;
            }
            self.unpin_settling = false;
            self.enabled = true;
        } else {
            self.active_stop = None;
            if was_pinned && self.enabled && self.center_initialized {
                self.unpin_settling = true;
            }
        }
    }

    /// Pins a custom rectangular cutout defined by two corners `(x0, y0)` and `(x1, y1)`.
    pub fn pin_rect_cutout(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return;
        }
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        if !cx.is_finite() || !cy.is_finite() || !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let hw = (dx * 0.5).clamp(SPOTLIGHT_RECT_HALF_W_MIN, SPOTLIGHT_RECT_HALF_W_MAX);
        let hh = (dy * 0.5).clamp(SPOTLIGHT_RECT_HALF_H_MIN, SPOTLIGHT_RECT_HALF_H_MAX);
        self.shape = SpotlightShape::Rect;
        self.pinned = true;
        self.unpin_settling = false;
        self.pinned_center = [sanitize_coord(cx, 0.0), sanitize_coord(cy, 0.0)];
        self.target_half_size = [hw, hh];
        self.enabled = true;
        self.active_stop = None;
    }

    pub fn stops(&self) -> &[FocusStop] {
        &self.stops
    }

    pub fn active_stop_index(&self) -> Option<usize> {
        self.active_stop
    }

    pub fn set_stops(&mut self, stops: Vec<FocusStop>) {
        self.stops = stops
            .into_iter()
            .take(MAX_FOCUS_STOPS)
            .map(|s| s.sanitized())
            .collect();
        // Always clear active_stop when replacing the stop list (e.g. switching boards)
        // so the previous board's index never points into the new board's stops.
        self.active_stop = None;
    }

    /// Drops a new numbered Focus Stop at `(x, y)` using current spotlight geometry.
    pub fn add_stop(&mut self, x: f32, y: f32, caption: Option<String>) -> Option<usize> {
        if self.stops.len() >= MAX_FOCUS_STOPS {
            return None;
        }
        let stop = FocusStop {
            x,
            y,
            shape: self.shape,
            radius: self.target_radius,
            half_w: self.target_half_size[0],
            half_h: self.target_half_size[1],
            caption,
        }
        .sanitized();
        self.stops.push(stop);
        let idx = self.stops.len() - 1;
        Some(idx)
    }

    pub fn remove_stop(&mut self, index: usize) -> Option<FocusStop> {
        if index >= self.stops.len() {
            return None;
        }
        let removed = self.stops.remove(index);
        match self.active_stop {
            Some(cur) if cur == index => {
                self.active_stop = None;
                if self.pinned && self.enabled && self.center_initialized {
                    self.unpin_settling = true;
                }
                self.pinned = false;
            }
            Some(cur) if cur > index => {
                self.active_stop = Some(cur - 1);
            }
            _ => {}
        }
        Some(removed)
    }

    pub fn clear_stops(&mut self) {
        self.stops.clear();
        if self.active_stop.take().is_some() {
            if self.pinned && self.enabled && self.center_initialized {
                self.unpin_settling = true;
            }
            self.pinned = false;
        }
    }

    /// Activates a specific Focus Stop, enabling and smoothly gliding Spotlight to it.
    pub fn jump_to_stop(&mut self, index: usize) -> Option<&FocusStop> {
        let stop = self.stops.get(index)?.clone();
        self.active_stop = Some(index);
        self.enabled = true;
        self.pinned = true;
        self.shape = stop.shape;
        self.pinned_center = [stop.x, stop.y];
        self.target_radius = stop.radius;
        self.target_half_size = [stop.half_w, stop.half_h];
        self.stops.get(index)
    }

    /// Advances to the next Focus Stop (wrapping around from last -> first).
    pub fn next_stop(&mut self) -> Option<(usize, &FocusStop)> {
        if self.stops.is_empty() {
            return None;
        }
        let next = match self.active_stop {
            Some(cur) => (cur + 1) % self.stops.len(),
            None => 0,
        };
        self.jump_to_stop(next).map(|s| (next, s))
    }

    /// Steps backward to the previous Focus Stop (wrapping around from first -> last).
    pub fn prev_stop(&mut self) -> Option<(usize, &FocusStop)> {
        if self.stops.is_empty() {
            return None;
        }
        let prev = match self.active_stop {
            Some(0) | None => self.stops.len() - 1,
            Some(cur) => cur - 1,
        };
        self.jump_to_stop(prev).map(|s| (prev, s))
    }

    pub fn notify_screen_changed(&mut self) {
        self.center_initialized = false;
        self.unpin_settling = false;
    }

    /// Returns `true` while any Spotlight spring is still settling.
    pub fn is_animating(&self) -> bool {
        let target_a = if self.enabled { 1.0 } else { 0.0 };
        if (self.current_alpha - target_a).abs() > 0.002 {
            return true;
        }
        if !self.enabled && self.current_alpha <= 0.002 {
            return false;
        }
        if (self.current_radius - self.target_radius).abs() > 0.2 {
            return true;
        }
        if (self.current_dim_opacity - self.target_dim_opacity).abs() > 0.002 {
            return true;
        }
        if (self.current_half_size[0] - self.target_half_size[0]).abs() > 0.2
            || (self.current_half_size[1] - self.target_half_size[1]).abs() > 0.2
        {
            return true;
        }
        if self.pinned {
            let dx = self.pinned_center[0] - self.current_center[0];
            let dy = self.pinned_center[1] - self.current_center[1];
            if dx.hypot(dy) > 0.3 {
                return true;
            }
        } else if self.unpin_settling {
            return true;
        }
        false
    }

    /// Advances smooth spotlight springs for one frame and returns GPU-ready render state.
    pub fn step(&mut self, cursor_x: f32, cursor_y: f32, dt_secs: f32) -> SpotlightRenderState {
        let dt = if dt_secs.is_finite() {
            dt_secs.clamp(0.0005, 0.05)
        } else {
            1.0 / 120.0
        };
        let fallback_cx = if self.center_initialized && self.current_center[0].is_finite() {
            self.current_center[0]
        } else {
            0.0
        };
        let fallback_cy = if self.center_initialized && self.current_center[1].is_finite() {
            self.current_center[1]
        } else {
            0.0
        };
        let cx = sanitize_coord(cursor_x, fallback_cx);
        let cy = sanitize_coord(cursor_y, fallback_cy);

        if !self.current_alpha.is_finite() {
            self.current_alpha = if self.enabled { 1.0 } else { 0.0 };
        }
        if !self.current_radius.is_finite() {
            self.current_radius = self.target_radius;
        }
        if !self.current_dim_opacity.is_finite() {
            self.current_dim_opacity = self.target_dim_opacity;
        }
        for i in 0..2 {
            if !self.current_half_size[i].is_finite() {
                self.current_half_size[i] = self.target_half_size[i];
            }
        }

        let target_alpha = if self.enabled { 1.0 } else { 0.0 };
        let k_alpha = 1.0 - (-Self::LAMBDA_ALPHA * dt).exp();
        self.current_alpha += (target_alpha - self.current_alpha) * k_alpha;
        if (target_alpha - self.current_alpha).abs() < 0.001 {
            self.current_alpha = target_alpha;
        }
        self.current_alpha = self.current_alpha.clamp(0.0, 1.0);

        let target_center = if self.pinned {
            [
                sanitize_coord(self.pinned_center[0], cx),
                sanitize_coord(self.pinned_center[1], cy),
            ]
        } else {
            [cx, cy]
        };

        if !self.center_initialized
            || !self.current_center[0].is_finite()
            || !self.current_center[1].is_finite()
        {
            self.current_center = target_center;
            self.center_initialized = true;
            self.unpin_settling = false;
        } else if self.pinned {
            self.unpin_settling = false;
            // Smooth cinematic glide when moving between Focus Stops or pinning.
            let k_pos = 1.0 - (-Self::LAMBDA_POS * dt).exp();
            self.current_center[0] += (target_center[0] - self.current_center[0]) * k_pos;
            self.current_center[1] += (target_center[1] - self.current_center[1]) * k_pos;
            if (target_center[0] - self.current_center[0]).abs() < 0.05 {
                self.current_center[0] = target_center[0];
            }
            if (target_center[1] - self.current_center[1]).abs() < 0.05 {
                self.current_center[1] = target_center[1];
            }
        } else {
            // Zero-lag cursor tracking when unpinned (except smooth settle after unpinning / fast flick).
            let dx = target_center[0] - self.current_center[0];
            let dy = target_center[1] - self.current_center[1];
            if dx.hypot(dy) > 2.0 {
                let k_pos = 1.0 - (-26.0 * dt).exp();
                self.current_center[0] += dx * k_pos;
                self.current_center[1] += dy * k_pos;
                self.unpin_settling = true;
            } else {
                self.current_center = target_center;
                self.unpin_settling = false;
            }
        }

        let k_size = 1.0 - (-Self::LAMBDA_SIZE * dt).exp();
        self.current_radius += (self.target_radius - self.current_radius) * k_size;
        if (self.target_radius - self.current_radius).abs() < 0.05 {
            self.current_radius = self.target_radius;
        }

        self.current_dim_opacity += (self.target_dim_opacity - self.current_dim_opacity) * k_size;
        if (self.target_dim_opacity - self.current_dim_opacity).abs() < 0.001 {
            self.current_dim_opacity = self.target_dim_opacity;
        }

        for i in 0..2 {
            self.current_half_size[i] +=
                (self.target_half_size[i] - self.current_half_size[i]) * k_size;
            if (self.target_half_size[i] - self.current_half_size[i]).abs() < 0.05 {
                self.current_half_size[i] = self.target_half_size[i];
            }
        }

        // Iris-expand effect during fade-in/out so opening Spotlight feels theatrical.
        let iris = 0.86 + 0.14 * self.current_alpha;
        let effective_dim = self.current_dim_opacity * self.current_alpha;
        let visible = self.current_alpha > 0.002 && effective_dim > 0.001;

        SpotlightRenderState {
            visible,
            shape: self.shape,
            center: self.current_center,
            radius: (self.current_radius * iris).max(1.0),
            half_size: [
                (self.current_half_size[0] * iris).max(1.0),
                (self.current_half_size[1] * iris).max(1.0),
            ],
            dim_opacity: effective_dim,
            feather: match self.shape {
                SpotlightShape::Circle => 40.0,
                SpotlightShape::Slit => 28.0,
                SpotlightShape::Rect => 24.0,
            },
            rim_opacity: self.current_alpha * if self.pinned { 0.42 } else { 0.24 },
            pinned: self.pinned,
        }
    }
}

fn sanitize_coord(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-SPOTLIGHT_COORD_LIMIT, SPOTLIGHT_COORD_LIMIT)
    } else {
        fallback.clamp(-SPOTLIGHT_COORD_LIMIT, SPOTLIGHT_COORD_LIMIT)
    }
}

fn sanitize_radius(r: f32) -> f32 {
    if r.is_finite() {
        r.clamp(SPOTLIGHT_RADIUS_MIN, SPOTLIGHT_RADIUS_MAX)
    } else {
        180.0
    }
}

fn sanitize_dim(d: f32) -> f32 {
    if d.is_finite() {
        d.clamp(SPOTLIGHT_DIM_MIN, SPOTLIGHT_DIM_MAX)
    } else {
        0.55
    }
}

fn default_half_size_for_radius(radius: f32) -> [f32; 2] {
    let r = sanitize_radius(radius);
    [(r * 1.35).clamp(60.0, 960.0), (r * 0.78).clamp(36.0, 600.0)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_cycling_and_parsing() {
        assert_eq!(SpotlightShape::Circle.next(), SpotlightShape::Slit);
        assert_eq!(SpotlightShape::Slit.next(), SpotlightShape::Rect);
        assert_eq!(SpotlightShape::Rect.next(), SpotlightShape::Circle);
        assert_eq!(SpotlightShape::from_str_loose("slit"), Some(SpotlightShape::Slit));
        assert_eq!(SpotlightShape::from_str_loose("BOX"), Some(SpotlightShape::Rect));
        assert_eq!(SpotlightShape::from_str_loose("circle"), Some(SpotlightShape::Circle));
        assert_eq!(SpotlightShape::from_str_loose("unknown"), None);
    }

    #[test]
    fn spotlight_fades_smoothly_and_settles() {
        let mut ctrl = SpotlightController::new(false, SpotlightShape::Circle, 180.0, 0.6);
        let s0 = ctrl.step(500.0, 400.0, 1.0 / 120.0);
        assert!(!s0.visible);
        assert!(!ctrl.is_animating());

        ctrl.set_enabled(true);
        assert!(ctrl.is_animating());
        let s1 = ctrl.step(500.0, 400.0, 1.0 / 60.0);
        assert!(s1.visible);
        assert!(s1.dim_opacity > 0.0 && s1.dim_opacity < 0.6);

        let mut last = s1;
        for _ in 0..80 {
            last = ctrl.step(500.0, 400.0, 1.0 / 60.0);
        }
        assert!((last.dim_opacity - 0.6).abs() < 0.01);
        assert!(!ctrl.is_animating());
    }

    #[test]
    fn focus_stops_tour_glides_and_wraps() {
        let mut ctrl = SpotlightController::new(false, SpotlightShape::Circle, 180.0, 0.55);
        assert_eq!(ctrl.add_stop(200.0, 200.0, Some("Step 1".into())), Some(0));
        ctrl.set_shape(SpotlightShape::Slit);
        assert_eq!(ctrl.add_stop(800.0, 500.0, Some("Step 2".into())), Some(1));
        assert_eq!(ctrl.stops().len(), 2);

        // Next -> stop 0
        let (idx, stop) = ctrl.next_stop().unwrap();
        assert_eq!(idx, 0);
        assert_eq!(stop.caption.as_deref(), Some("Step 1"));
        assert!(ctrl.enabled);
        assert!(ctrl.pinned);
        assert_eq!(ctrl.shape, SpotlightShape::Circle);

        // Seed position at stop 0
        let _ = ctrl.step(200.0, 200.0, 1.0 / 60.0);

        // Next -> stop 1 (glides smoothly toward 800, 500)
        let (idx2, _) = ctrl.next_stop().unwrap();
        assert_eq!(idx2, 1);
        assert_eq!(ctrl.shape, SpotlightShape::Slit);
        let mid = ctrl.step(100.0, 100.0, 1.0 / 60.0);
        assert!(mid.center[0] > 200.0 && mid.center[0] < 800.0);

        for _ in 0..90 {
            let _ = ctrl.step(100.0, 100.0, 1.0 / 60.0);
        }
        let settled = ctrl.step(100.0, 100.0, 1.0 / 60.0);
        assert!((settled.center[0] - 800.0).abs() < 1.0);
        assert!((settled.center[1] - 500.0).abs() < 1.0);

        // Wrap around next -> stop 0, prev -> stop 1
        assert_eq!(ctrl.next_stop().unwrap().0, 0);
        assert_eq!(ctrl.prev_stop().unwrap().0, 1);
    }

    #[test]
    fn scroll_adjusts_radius_and_dim_within_bounds() {
        let mut ctrl = SpotlightController::new(true, SpotlightShape::Circle, 180.0, 0.55);
        assert_eq!(ctrl.adjust_radius_by(5000.0), SPOTLIGHT_RADIUS_MAX);
        assert_eq!(ctrl.adjust_radius_by(-5000.0), SPOTLIGHT_RADIUS_MIN);
        assert_eq!(ctrl.adjust_dim_by(5.0), SPOTLIGHT_DIM_MAX);
        assert_eq!(ctrl.adjust_dim_by(-5.0), SPOTLIGHT_DIM_MIN);
    }

    #[test]
    fn unpin_reports_animating_until_center_settles_to_cursor() {
        let mut ctrl = SpotlightController::new(true, SpotlightShape::Circle, 180.0, 0.55);
        ctrl.set_pinned(true, 200.0, 200.0);
        let _ = ctrl.step(200.0, 200.0, 1.0 / 60.0);
        assert!(!ctrl.is_animating());

        // Unpin while cursor is far away: must stay animating until it reaches (900, 600).
        ctrl.set_pinned(false, 900.0, 600.0);
        assert!(ctrl.is_animating());
        let mid = ctrl.step(900.0, 600.0, 1.0 / 60.0);
        assert!(mid.center[0] > 200.0 && mid.center[0] < 900.0);
        assert!(ctrl.is_animating(), "unpinned glide must stay animating mid-flight");

        for _ in 0..80 {
            let _ = ctrl.step(900.0, 600.0, 1.0 / 60.0);
        }
        let settled = ctrl.step(900.0, 600.0, 1.0 / 60.0);
        assert!((settled.center[0] - 900.0).abs() < 0.01);
        assert!((settled.center[1] - 600.0).abs() < 0.01);
        assert!(!ctrl.is_animating());
    }

    #[test]
    fn non_finite_inputs_and_pinned_rect_aspect_ratio_are_handled_safely() {
        let mut ctrl = SpotlightController::new(true, SpotlightShape::Rect, 180.0, 0.55);
        let s0 = ctrl.step(400.0, 300.0, 1.0 / 60.0);
        assert_eq!(s0.center, [400.0, 300.0]);

        // NaN cursor preserves previous center instead of snapping to (0, 0).
        let s_nan = ctrl.step(f32::NAN, f32::INFINITY, f32::NAN);
        assert_eq!(s_nan.center, [400.0, 300.0]);
        assert!(s_nan.radius.is_finite() && s_nan.dim_opacity.is_finite());

        // Extreme coordinates in FocusStop::sanitized and pin_rect_cutout stay bounded & finite.
        let bad_stop = FocusStop {
            x: 1e30,
            y: f32::NEG_INFINITY,
            shape: SpotlightShape::Rect,
            radius: f32::NAN,
            half_w: 5.0,
            half_h: 9999.0,
            caption: Some("   ".into()),
        }
        .sanitized();
        assert_eq!(bad_stop.x, SPOTLIGHT_COORD_LIMIT);
        assert_eq!(bad_stop.y, 300.0);
        assert_eq!(bad_stop.half_w, SPOTLIGHT_RECT_HALF_W_MIN);
        assert_eq!(bad_stop.half_h, SPOTLIGHT_RECT_HALF_H_MAX);
        assert!(bad_stop.caption.is_none());

        // Overflowing rect difference (f32::MAX - (-f32::MAX) == Inf) is ignored safely.
        ctrl.pin_rect_cutout(-f32::MAX, 0.0, f32::MAX, 100.0);
        assert!(!ctrl.pinned);

        // Valid custom pinned tall cutout preserves aspect ratio when scrolling radius.
        ctrl.pin_rect_cutout(100.0, 100.0, 220.0, 500.0); // hw=60, hh=200 (ratio 0.3)
        let before = ctrl.target_half_size;
        ctrl.adjust_radius_by(36.0); // 180 -> 216 (1.2x)
        let after = ctrl.target_half_size;
        let ratio_before = before[0] / before[1];
        let ratio_after = after[0] / after[1];
        assert!((ratio_before - ratio_after).abs() < 1e-3);
        assert!(after[0] > before[0] && after[1] > before[1]);
    }

    #[test]
    fn set_stops_resets_active_stop_even_when_new_list_is_longer() {
        let mut ctrl = SpotlightController::new(false, SpotlightShape::Circle, 180.0, 0.55);
        assert_eq!(ctrl.add_stop(100.0, 100.0, Some("A1".into())), Some(0));
        assert_eq!(ctrl.add_stop(200.0, 200.0, Some("A2".into())), Some(1));
        ctrl.jump_to_stop(1).unwrap();
        assert_eq!(ctrl.active_stop_index(), Some(1));

        // Replace with a longer board stop list (>= active_stop + 1 entries):
        // active_stop must reset to None instead of pointing at the new board's index 1.
        let new_stops = vec![
            FocusStop {
                x: 300.0,
                y: 300.0,
                shape: SpotlightShape::Circle,
                radius: 180.0,
                half_w: 240.0,
                half_h: 140.0,
                caption: Some("B1".into()),
            },
            FocusStop {
                x: 500.0,
                y: 400.0,
                shape: SpotlightShape::Slit,
                radius: 160.0,
                half_w: 240.0,
                half_h: 140.0,
                caption: Some("B2".into()),
            },
            FocusStop {
                x: 700.0,
                y: 500.0,
                shape: SpotlightShape::Rect,
                radius: 200.0,
                half_w: 220.0,
                half_h: 120.0,
                caption: Some("B3".into()),
            },
        ];
        ctrl.set_stops(new_stops);
        assert_eq!(ctrl.stops().len(), 3);
        assert_eq!(ctrl.active_stop_index(), None);
    }
}
