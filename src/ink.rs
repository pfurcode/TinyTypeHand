use std::time::{Duration, Instant};

const MAX_STROKES: usize = 2000;
const MAX_POINTS_PER_STROKE: usize = 8192;
const MAX_REDO_STACK: usize = 100;
const MAX_ARROW_HEAD_SIZE: f32 = 48.0;
const MAX_FADE_SECONDS: f64 = 3600.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn dist(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    #[inline]
    fn dist_sq(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }
}

#[inline]
fn point_to_segment_distance_sq(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-6 {
        return p.dist_sq(a);
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len_sq).clamp(0.0, 1.0);
    let proj = Point::new(a.x + t * dx, a.y + t * dy);
    p.dist_sq(proj)
}

#[inline]
fn orient_2d(a: Point, b: Point, c: Point) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn segments_intersect(a1: Point, a2: Point, b1: Point, b2: Point) -> bool {
    let o1 = orient_2d(a1, a2, b1);
    let o2 = orient_2d(a1, a2, b2);
    let o3 = orient_2d(b1, b2, a1);
    let o4 = orient_2d(b1, b2, a2);
    if (o1 > 0.0 && o2 < 0.0 || o1 < 0.0 && o2 > 0.0)
        && (o3 > 0.0 && o4 < 0.0 || o3 < 0.0 && o4 > 0.0)
    {
        return true;
    }
    false
}

fn segment_to_segment_distance_sq(a1: Point, a2: Point, b1: Point, b2: Point) -> f32 {
    if segments_intersect(a1, a2, b1, b2) {
        return 0.0;
    }
    point_to_segment_distance_sq(a1, b1, b2)
        .min(point_to_segment_distance_sq(a2, b1, b2))
        .min(point_to_segment_distance_sq(b1, a1, a2))
        .min(point_to_segment_distance_sq(b2, a1, a2))
}

#[inline]
fn sanitize_color(color: [f32; 4]) -> [f32; 4] {
    [
        if color[0].is_finite() { color[0].clamp(0.0, 1.0) } else { 1.0 },
        if color[1].is_finite() { color[1].clamp(0.0, 1.0) } else { 1.0 },
        if color[2].is_finite() { color[2].clamp(0.0, 1.0) } else { 1.0 },
        if color[3].is_finite() { color[3].clamp(0.0, 1.0) } else { 1.0 },
    ]
}

#[inline]
fn sanitize_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(1.0, 200.0)
    } else {
        4.0
    }
}

#[inline]
fn sanitize_fade_delay(fade_seconds: f64) -> Option<Duration> {
    if fade_seconds.is_finite() && fade_seconds > 0.0 {
        Some(Duration::from_secs_f64(fade_seconds.clamp(0.5, MAX_FADE_SECONDS)))
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct InkStroke {
    pub points: Vec<Point>,
    pub color: [f32; 4],
    pub width: f32,
    pub arrow: bool,
    pub highlighter: bool,
    pub finished_at: Option<Instant>,
    pub fade_delay: Option<Duration>,
}

impl InkStroke {
    const FADE_DURATION: f32 = 0.6;

    /// Creates a straight-line stroke between `start` and `end`.
    pub fn straight_line(
        start: Point,
        end: Point,
        color: [f32; 4],
        width: f32,
        arrow: bool,
        highlighter: bool,
    ) -> Self {
        Self {
            points: vec![start, end],
            color,
            width,
            arrow,
            highlighter,
            finished_at: Some(Instant::now()),
            fade_delay: None,
        }
    }

    /// Creates a closed 5-point axis-aligned rectangle polyline from `start` to `end`.
    pub fn rectangle(
        start: Point,
        end: Point,
        color: [f32; 4],
        width: f32,
        highlighter: bool,
    ) -> Self {
        let p0 = start;
        let p1 = Point::new(end.x, start.y);
        let p2 = end;
        let p3 = Point::new(start.x, end.y);
        Self {
            points: vec![p0, p1, p2, p3, p0],
            color,
            width,
            arrow: false,
            highlighter,
            finished_at: Some(Instant::now()),
            fade_delay: None,
        }
    }

    /// Returns `true` when this stroke is a 5-point closed axis-aligned rectangle polyline.
    /// Such shapes should preserve crisp 90° corners instead of quadratic Bezier rounding.
    pub fn is_axis_aligned_rect(&self) -> bool {
        if self.points.len() != 5 {
            return false;
        }
        let [p0, p1, p2, p3, p4] = [
            self.points[0],
            self.points[1],
            self.points[2],
            self.points[3],
            self.points[4],
        ];
        if p0.dist(p4) > 1e-3 {
            return false;
        }
        let horiz_first = (p0.y - p1.y).abs() <= 1e-3
            && (p1.x - p2.x).abs() <= 1e-3
            && (p2.y - p3.y).abs() <= 1e-3
            && (p3.x - p4.x).abs() <= 1e-3;
        let vert_first = (p0.x - p1.x).abs() <= 1e-3
            && (p1.y - p2.y).abs() <= 1e-3
            && (p2.x - p3.x).abs() <= 1e-3
            && (p3.y - p4.y).abs() <= 1e-3;
        horiz_first || vert_first
    }

    /// Compares stroke geometry and style (ignoring fade timing metadata) for reliable undo/redo matching.
    pub(crate) fn matches_geometry(&self, other: &Self) -> bool {
        self.arrow == other.arrow
            && self.highlighter == other.highlighter
            && (self.width - other.width).abs() < 1e-3
            && self.color == other.color
            && self.points == other.points
    }

    fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &p in &self.points {
            if p.is_finite() {
                min_x = min_x.min(p.x);
                max_x = max_x.max(p.x);
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
        }
        if min_x.is_finite() {
            Some((min_x, max_x, min_y, max_y))
        } else {
            None
        }
    }

    /// Minimum Euclidean distance from `point` to the rendered stroke (including smoothed curve & arrowhead wings).
    pub fn distance_to_point(&self, point: Point) -> f32 {
        if !point.is_finite() {
            return f32::INFINITY;
        }
        match self.points.len() {
            0 => return f32::INFINITY,
            1 => {
                let p0 = self.points[0];
                return if p0.is_finite() {
                    point.dist(p0)
                } else {
                    f32::INFINITY
                };
            }
            _ => {}
        }

        let mut min_dist_sq = f32::INFINITY;
        if self.points.len() <= 2 || self.is_axis_aligned_rect() {
            for pair in self.points.windows(2) {
                if pair[0].is_finite() && pair[1].is_finite() {
                    let d2 = point_to_segment_distance_sq(point, pair[0], pair[1]);
                    if d2 < min_dist_sq {
                        min_dist_sq = d2;
                    }
                }
            }
        } else {
            let smoothed = self.smoothed_points();
            if smoothed.len() == 1 {
                min_dist_sq = point.dist_sq(smoothed[0]);
            } else {
                for pair in smoothed.windows(2) {
                    let d2 = point_to_segment_distance_sq(point, pair[0], pair[1]);
                    if d2 < min_dist_sq {
                        min_dist_sq = d2;
                    }
                }
            }
        }

        if let Some(wings) = self.arrowhead_segments() {
            for (a, b) in wings {
                let d2 = point_to_segment_distance_sq(point, a, b);
                if d2 < min_dist_sq {
                    min_dist_sq = d2;
                }
            }
        }
        if min_dist_sq.is_finite() {
            min_dist_sq.sqrt()
        } else {
            f32::INFINITY
        }
    }

    /// Minimum Euclidean distance from segment `(a, b)` to this stroke (for continuous drag erasing).
    pub fn distance_to_segment(&self, a: Point, b: Point) -> f32 {
        if !a.is_finite() || !b.is_finite() {
            return f32::INFINITY;
        }
        if a.dist_sq(b) <= 1e-6 {
            return self.distance_to_point(a);
        }
        match self.points.len() {
            0 => return f32::INFINITY,
            1 => {
                let p0 = self.points[0];
                return if p0.is_finite() {
                    point_to_segment_distance_sq(p0, a, b).sqrt()
                } else {
                    f32::INFINITY
                };
            }
            _ => {}
        }

        let mut min_dist_sq = f32::INFINITY;
        if self.points.len() <= 2 || self.is_axis_aligned_rect() {
            for pair in self.points.windows(2) {
                if pair[0].is_finite() && pair[1].is_finite() {
                    let d2 = segment_to_segment_distance_sq(a, b, pair[0], pair[1]);
                    if d2 < min_dist_sq {
                        min_dist_sq = d2;
                    }
                }
            }
        } else {
            let smoothed = self.smoothed_points();
            if smoothed.len() == 1 {
                min_dist_sq = point_to_segment_distance_sq(smoothed[0], a, b);
            } else {
                for pair in smoothed.windows(2) {
                    let d2 = segment_to_segment_distance_sq(a, b, pair[0], pair[1]);
                    if d2 < min_dist_sq {
                        min_dist_sq = d2;
                    }
                }
            }
        }

        if let Some(wings) = self.arrowhead_segments() {
            for (wa, wb) in wings {
                let d2 = segment_to_segment_distance_sq(a, b, wa, wb);
                if d2 < min_dist_sq {
                    min_dist_sq = d2;
                }
            }
        }
        if min_dist_sq.is_finite() {
            min_dist_sq.sqrt()
        } else {
            f32::INFINITY
        }
    }

    /// Returns `true` if `point` lies within `radius` (plus half stroke width) of this stroke.
    pub fn hit_test(&self, point: Point, radius: f32) -> bool {
        if !point.is_finite() || !radius.is_finite() || self.points.is_empty() {
            return false;
        }
        let thresh = radius.max(0.0) + sanitize_width(self.width) * 0.5;
        // Fast AABB pre-rejection using the convex-hull property of quadratic Bezier curves.
        let Some((min_x, max_x, min_y, max_y)) = self.bounds() else {
            return false;
        };
        let arrow_pad = if self.arrow { MAX_ARROW_HEAD_SIZE } else { 0.0 };
        let pad = thresh + arrow_pad;
        if point.x < min_x - pad
            || point.x > max_x + pad
            || point.y < min_y - pad
            || point.y > max_y + pad
        {
            return false;
        }
        self.distance_to_point(point) <= thresh
    }

    /// Returns `true` if segment `(a, b)` passes within `radius` (plus half stroke width) of this stroke.
    pub fn hit_test_segment(&self, a: Point, b: Point, radius: f32) -> bool {
        if !a.is_finite() || !b.is_finite() || !radius.is_finite() || self.points.is_empty() {
            return false;
        }
        let thresh = radius.max(0.0) + sanitize_width(self.width) * 0.5;
        let Some((min_x, max_x, min_y, max_y)) = self.bounds() else {
            return false;
        };
        let arrow_pad = if self.arrow { MAX_ARROW_HEAD_SIZE } else { 0.0 };
        let pad = thresh + arrow_pad;
        let seg_min_x = a.x.min(b.x);
        let seg_max_x = a.x.max(b.x);
        let seg_min_y = a.y.min(b.y);
        let seg_max_y = a.y.max(b.y);
        if seg_max_x < min_x - pad
            || seg_min_x > max_x + pad
            || seg_max_y < min_y - pad
            || seg_min_y > max_y + pad
        {
            return false;
        }
        self.distance_to_segment(a, b) <= thresh
    }

    pub fn opacity(&self, now: Instant) -> f32 {
        let (Some(done), Some(delay)) = (self.finished_at, self.fade_delay) else {
            return 1.0;
        };
        let elapsed = now.saturating_duration_since(done);
        if elapsed <= delay {
            return 1.0;
        }
        let t = ((elapsed - delay).as_secs_f32() / Self::FADE_DURATION).clamp(0.0, 1.0);
        // Ease-in fade matching CoreAnimation's .easeIn
        1.0 - t * t
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        let (Some(done), Some(delay)) = (self.finished_at, self.fade_delay) else {
            return false;
        };
        now.saturating_duration_since(done) >= delay + Duration::from_secs_f32(Self::FADE_DURATION)
    }

    /// Produces a smoothed polyline using adaptive quadratic Bezier midpoint subdivision.
    pub fn smoothed_points(&self) -> Vec<Point> {
        let mut out = Vec::new();
        self.smoothed_points_into(&mut out);
        out
    }

    /// Writes a smoothed polyline into a reusable buffer using adaptive quadratic Bezier subdivision.
    pub fn smoothed_points_into(&self, out: &mut Vec<Point>) {
        out.clear();
        let n = self.points.len();
        if n == 0 {
            return;
        }
        if n <= 2 || self.is_axis_aligned_rect() {
            for &p in &self.points {
                if p.is_finite() {
                    out.push(p);
                }
            }
            return;
        }
        let first = match self.points.iter().copied().find(|p| p.is_finite()) {
            Some(p) => p,
            None => return,
        };
        out.reserve(n * 5);
        out.push(first);
        let mut cur = first;
        let mut prev = first;
        let mut last_finite = first;
        let mut saw_second = false;
        for &p in self.points.iter().skip(1) {
            if !p.is_finite() {
                continue;
            }
            last_finite = p;
            let mid = Point::new((prev.x + p.x) * 0.5, (prev.y + p.y) * 0.5);
            if !saw_second {
                // First segment has cur == prev: straight to midpoint without degenerate quadratic bunching.
                saw_second = true;
                if cur.dist(mid) > 1e-4 {
                    out.push(mid);
                }
                cur = mid;
                prev = p;
                continue;
            }
            // Adaptive subdivision: smooth long curves without over-subdividing tiny micro-steps.
            let seg_len = cur.dist(prev) + prev.dist(mid);
            if seg_len <= 1e-4 {
                prev = p;
                continue;
            }
            let steps = ((seg_len / 5.0).ceil() as usize).clamp(2, 8);
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let inv = 1.0 - t;
                let x = inv * inv * cur.x + 2.0 * inv * t * prev.x + t * t * mid.x;
                let y = inv * inv * cur.y + 2.0 * inv * t * prev.y + t * t * mid.y;
                let pt = Point::new(x, y);
                if out.last().is_none_or(|&lp| lp.dist(pt) > 1e-4) {
                    out.push(pt);
                }
            }
            cur = mid;
            prev = p;
        }
        if out.last().is_none_or(|&lp| lp.dist(last_finite) > 1e-4) {
            out.push(last_finite);
        }
    }

    /// Returns the two arrowhead wing segments `(end, wing_tip)` when `arrow` is true.
    pub fn arrowhead_segments(&self) -> Option<[(Point, Point); 2]> {
        if !self.arrow || self.points.len() < 2 {
            return None;
        }
        let end = self.points.iter().rev().copied().find(|p| p.is_finite())?;
        let width = sanitize_width(self.width);
        let size = (width * 3.2).clamp(14.0, MAX_ARROW_HEAD_SIZE);
        let back = self
            .points
            .iter()
            .rev()
            .copied()
            .find(|p| p.is_finite() && end.dist(*p) >= size * 1.2)
            .or_else(|| {
                // On short strokes or small self-loops where points[0] may coincide with `end`,
                // fall back to the furthest finite point from `end` (preferring earlier approach tangent).
                self.points
                    .iter()
                    .rev()
                    .copied()
                    .filter(|p| p.is_finite() && end.dist(*p) > 1.0)
                    .max_by(|a, b| {
                        end.dist_sq(*a)
                            .partial_cmp(&end.dist_sq(*b))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
            })?;
        let length = end.dist(back);
        if !length.is_finite() || length <= 1.0 {
            return None;
        }
        let head = size.min(length * 0.8);
        let angle = (end.y - back.y).atan2(end.x - back.x);
        let spread = std::f32::consts::PI / 7.0;
        let a1 = angle + std::f32::consts::PI - spread;
        let a2 = angle + std::f32::consts::PI + spread;
        Some([
            (end, Point::new(end.x + a1.cos() * head, end.y + a1.sin() * head)),
            (end, Point::new(end.x + a2.cos() * head, end.y + a2.sin() * head)),
        ])
    }
}

#[derive(Debug, Default)]
pub struct InkCanvas {
    pub strokes: Vec<InkStroke>,
    active: Option<usize>,
    pub color: [f32; 4],
    pub hold_mode: bool,
    redo_stack: Vec<InkStroke>,
}

impl InkCanvas {
    pub fn new(color: [f32; 4]) -> Self {
        Self {
            strokes: Vec::new(),
            active: None,
            color,
            hold_mode: false,
            redo_stack: Vec::new(),
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_fading_strokes(&self) -> bool {
        self.strokes.iter().any(|s| s.fade_delay.is_some())
    }

    pub fn hold_mode(&self) -> bool {
        self.hold_mode
    }

    /// Enables or disables Hold / Pin mode.
    /// When turning `hold` on, freezes all existing strokes by clearing their `fade_delay`
    /// so nothing currently on screen disappears.
    /// When turning `hold` off, existing strokes stay visible until cleared or deleted,
    /// while newly finished strokes respect normal `fade_seconds`.
    pub fn set_hold_mode(&mut self, hold: bool) {
        self.hold_mode = hold;
        if hold {
            for stroke in &mut self.strokes {
                stroke.fade_delay = None;
            }
        }
    }

    /// Turns off Hold mode and optionally starts fading all currently finished strokes.
    pub fn unhold_and_fade(&mut self, fade_seconds: f64) {
        self.hold_mode = false;
        if let Some(delay) = sanitize_fade_delay(fade_seconds) {
            let now = Instant::now();
            for (idx, stroke) in self.strokes.iter_mut().enumerate() {
                if self.active != Some(idx) {
                    stroke.finished_at = Some(now);
                    stroke.fade_delay = Some(delay);
                }
            }
        }
    }

    fn finalize_orphaned_active(&mut self) {
        if let Some(prev_idx) = self.active.take() {
            if let Some(prev) = self.strokes.get_mut(prev_idx) {
                prev.finished_at.get_or_insert_with(Instant::now);
            }
        }
    }

    fn enforce_stroke_cap(&mut self) {
        while self.strokes.len() >= MAX_STROKES {
            // Evict oldest non-active stroke.
            let evict_idx = if self.active == Some(0) { 1 } else { 0 };
            if evict_idx < self.strokes.len() {
                let _ = self.remove_stroke(evict_idx);
            } else {
                break;
            }
        }
    }

    pub fn begin(&mut self, point: Point, width: f32) {
        if !point.is_finite() {
            return;
        }
        self.finalize_orphaned_active();
        self.redo_stack.clear();
        self.enforce_stroke_cap();
        let stroke = InkStroke {
            points: vec![point],
            color: sanitize_color(self.color),
            width: sanitize_width(width),
            arrow: false,
            highlighter: false,
            finished_at: None,
            fade_delay: None,
        };
        self.strokes.push(stroke);
        self.active = Some(self.strokes.len() - 1);
    }

    /// Begins a wide, semi-transparent highlighter stroke.
    pub fn begin_highlighter(&mut self, point: Point, width: f32) {
        if !point.is_finite() {
            return;
        }
        self.finalize_orphaned_active();
        self.redo_stack.clear();
        self.enforce_stroke_cap();
        let base = sanitize_color(self.color);
        let hl_color = [base[0], base[1], base[2], (base[3] * 0.38).clamp(0.0, 0.42)];
        let hl_width = (sanitize_width(width) * 3.0).clamp(18.0, 48.0);
        let stroke = InkStroke {
            points: vec![point],
            color: hl_color,
            width: hl_width,
            arrow: false,
            highlighter: true,
            finished_at: None,
            fade_delay: None,
        };
        self.strokes.push(stroke);
        self.active = Some(self.strokes.len() - 1);
    }

    pub fn extend(&mut self, point: Point) {
        if !point.is_finite() {
            return;
        }
        let Some(idx) = self.active else { return };
        let Some(stroke) = self.strokes.get_mut(idx) else { return };
        if let Some(&last) = stroke.points.last() {
            if last.dist(point) < 3.0 {
                return;
            }
        }
        if stroke.points.len() >= MAX_POINTS_PER_STROKE {
            // Smoothly decimate alternating interior points (preserving endpoints) so unbounded
            // drags never cause runaway memory or GPU vertex growth.
            let last_pt = *stroke.points.last().unwrap();
            let mut decimated = Vec::with_capacity(stroke.points.len() / 2 + 2);
            for (i, &p) in stroke.points.iter().enumerate() {
                if i == 0 || i % 2 == 0 {
                    decimated.push(p);
                }
            }
            if decimated.last().copied() != Some(last_pt) {
                decimated.push(last_pt);
            }
            stroke.points = decimated;
        }
        stroke.points.push(point);
    }

    /// Replaces the active stroke geometry with a straight line from its origin to `end`.
    pub fn extend_straight_line(&mut self, end: Point) {
        if !end.is_finite() {
            return;
        }
        let Some(idx) = self.active else { return };
        let Some(stroke) = self.strokes.get_mut(idx) else { return };
        if let Some(&start) = stroke.points.first() {
            stroke.points.clear();
            stroke.points.push(start);
            stroke.points.push(end);
        }
    }

    /// Replaces the active stroke geometry with a closed rectangle from its origin to `end`.
    pub fn extend_rectangle(&mut self, end: Point) {
        if !end.is_finite() {
            return;
        }
        let Some(idx) = self.active else { return };
        let Some(stroke) = self.strokes.get_mut(idx) else { return };
        if let Some(&start) = stroke.points.first() {
            let p1 = Point::new(end.x, start.y);
            let p3 = Point::new(start.x, end.y);
            stroke.points.clear();
            stroke.points.extend_from_slice(&[start, p1, end, p3, start]);
        }
    }

    pub fn set_arrow(&mut self, arrow: bool) {
        if let Some(idx) = self.active {
            if let Some(stroke) = self.strokes.get_mut(idx) {
                stroke.arrow = arrow;
            }
        }
    }

    pub fn set_highlighter(&mut self, highlighter: bool) {
        if let Some(idx) = self.active {
            if let Some(stroke) = self.strokes.get_mut(idx) {
                stroke.highlighter = highlighter;
            }
        }
    }

    pub fn end(&mut self, fade_seconds: f64) {
        let _ = self.end_and_clone(fade_seconds);
    }

    /// Finishes the active stroke and returns a clone of it (useful for recording in `UndoHistory`).
    pub fn end_and_clone(&mut self, fade_seconds: f64) -> Option<InkStroke> {
        let idx = self.active.take()?;
        let stroke = self.strokes.get_mut(idx)?;
        stroke.finished_at = Some(Instant::now());
        if self.hold_mode {
            stroke.fade_delay = None;
        } else {
            stroke.fade_delay = sanitize_fade_delay(fade_seconds);
        }
        Some(stroke.clone())
    }

    /// Returns the index of the topmost (latest) stroke within `radius` of `point`.
    pub fn hit_test(&self, point: Point, radius: f32) -> Option<usize> {
        if !point.is_finite() || !radius.is_finite() {
            return None;
        }
        for (idx, stroke) in self.strokes.iter().enumerate().rev() {
            if stroke.hit_test(point, radius) {
                return Some(idx);
            }
        }
        None
    }

    /// Removes and returns the stroke at `index`, safely updating active stroke tracking.
    pub fn remove_stroke(&mut self, index: usize) -> Option<InkStroke> {
        if index >= self.strokes.len() {
            return None;
        }
        if let Some(active_idx) = self.active {
            if active_idx == index {
                self.active = None;
            } else if active_idx > index {
                self.active = Some(active_idx - 1);
            }
        }
        Some(self.strokes.remove(index))
    }

    /// Erases all non-active strokes within `radius` of `point` and returns them.
    pub fn erase_near(&mut self, point: Point, radius: f32) -> Vec<InkStroke> {
        self.erase_near_indexed(point, radius)
            .into_iter()
            .map(|(_, s)| s)
            .collect()
    }

    /// Erases all non-active strokes within `radius` of `point`, returning `(original_index, stroke)`
    /// pairs in ascending index order (convenient for undo history).
    pub fn erase_near_indexed(&mut self, point: Point, radius: f32) -> Vec<(usize, InkStroke)> {
        let hit_indices: Vec<usize> = self
            .strokes
            .iter()
            .enumerate()
            .filter(|(idx, s)| self.active != Some(*idx) && s.hit_test(point, radius))
            .map(|(idx, _)| idx)
            .collect();
        self.remove_indices_ascending(hit_indices)
    }

    /// Erases all non-active strokes intersected by the swept eraser segment `(from, to)`,
    /// preventing fast eraser drags from skipping over thin strokes.
    pub fn erase_along_segment_indexed(
        &mut self,
        from: Point,
        to: Point,
        radius: f32,
    ) -> Vec<(usize, InkStroke)> {
        let hit_indices: Vec<usize> = self
            .strokes
            .iter()
            .enumerate()
            .filter(|(idx, s)| self.active != Some(*idx) && s.hit_test_segment(from, to, radius))
            .map(|(idx, _)| idx)
            .collect();
        self.remove_indices_ascending(hit_indices)
    }

    fn remove_indices_ascending(&mut self, hit_indices: Vec<usize>) -> Vec<(usize, InkStroke)> {
        if hit_indices.is_empty() {
            return Vec::new();
        }
        let mut removed = Vec::with_capacity(hit_indices.len());
        // Remove in reverse order so earlier indices remain valid during removal.
        for &idx in hit_indices.iter().rev() {
            if let Some(stroke) = self.remove_stroke(idx) {
                removed.push((idx, stroke));
            }
        }
        removed.reverse();
        removed
    }

    /// Pushes a stroke onto the canvas (clears per-canvas redo stack).
    pub fn push_stroke(&mut self, stroke: InkStroke) {
        self.redo_stack.clear();
        self.enforce_stroke_cap();
        self.strokes.push(stroke);
    }

    /// Pops the most recently added stroke from the canvas.
    pub fn pop_stroke(&mut self) -> Option<InkStroke> {
        if self.strokes.is_empty() {
            return None;
        }
        let last_idx = self.strokes.len() - 1;
        self.remove_stroke(last_idx)
    }

    /// Inserts a stroke at `index` (clamped to `strokes.len()`), adjusting active index if needed.
    pub fn insert_stroke(&mut self, index: usize, stroke: InkStroke) {
        let clamped = index.min(self.strokes.len());
        if let Some(active_idx) = self.active {
            if clamped <= active_idx {
                self.active = Some(active_idx + 1);
            }
        }
        self.strokes.insert(clamped, stroke);
    }

    /// Per-canvas undo: removes the last stroke and saves it on the redo stack.
    pub fn undo_last(&mut self) -> Option<InkStroke> {
        let mut stroke = self.pop_stroke()?;
        stroke.finished_at.get_or_insert_with(Instant::now);
        if self.redo_stack.len() >= MAX_REDO_STACK {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(stroke.clone());
        Some(stroke)
    }

    /// Per-canvas redo: restores the last undone stroke onto the canvas.
    pub fn redo_last(&mut self) -> bool {
        let Some(mut stroke) = self.redo_stack.pop() else {
            return false;
        };
        stroke.finished_at = Some(Instant::now());
        if self.hold_mode {
            stroke.fade_delay = None;
        }
        self.enforce_stroke_cap();
        self.strokes.push(stroke);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn prune(&mut self, now: Instant) {
        let mut new_active = self.active;
        let mut write = 0;
        for read in 0..self.strokes.len() {
            let is_active = self.active == Some(read);
            let keep = is_active || !self.strokes[read].is_expired(now);
            if keep {
                if is_active {
                    new_active = Some(write);
                }
                if write != read {
                    self.strokes.swap(write, read);
                }
                write += 1;
            }
        }
        self.strokes.truncate(write);
        self.active = new_active;
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.strokes.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_stroke_smoothing_and_arrow() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        canvas.begin(Point::new(10.0, 10.0), 5.0);
        canvas.extend(Point::new(30.0, 10.0));
        canvas.extend(Point::new(60.0, 20.0));
        canvas.set_arrow(true);
        let stroke = &canvas.strokes[0];
        assert!(stroke.smoothed_points().len() > 3);
        let wings = stroke.arrowhead_segments().expect("should have arrow wings");
        assert!((wings[0].0.x - 60.0).abs() < 1e-4);
    }

    #[test]
    fn hold_mode_freezes_existing_and_new_strokes() {
        let mut canvas = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        canvas.begin(Point::new(0.0, 0.0), 4.0);
        canvas.extend(Point::new(50.0, 0.0));
        canvas.end(2.0);
        assert!(canvas.strokes[0].fade_delay.is_some());
        assert!(canvas.has_fading_strokes());

        // Enabling hold mode freezes existing strokes.
        canvas.set_hold_mode(true);
        assert!(canvas.hold_mode());
        assert!(canvas.strokes[0].fade_delay.is_none());
        assert!(!canvas.has_fading_strokes());

        // New strokes finished while hold_mode is true never fade.
        canvas.begin(Point::new(0.0, 20.0), 4.0);
        canvas.extend(Point::new(50.0, 20.0));
        canvas.end(2.0);
        assert!(canvas.strokes[1].fade_delay.is_none());

        // Turning hold off keeps existing strokes pinned, while new strokes fade.
        canvas.set_hold_mode(false);
        assert!(canvas.strokes[0].fade_delay.is_none());
        assert!(canvas.strokes[1].fade_delay.is_none());
        canvas.begin(Point::new(0.0, 40.0), 4.0);
        canvas.extend(Point::new(50.0, 40.0));
        canvas.end(2.0);
        assert!(canvas.strokes[2].fade_delay.is_some());

        // unhold_and_fade starts fading all finished strokes.
        canvas.set_hold_mode(true);
        canvas.unhold_and_fade(1.5);
        assert!(!canvas.hold_mode());
        assert!(canvas.strokes.iter().all(|s| s.fade_delay.is_some()));
    }

    #[test]
    fn highlighter_and_shape_helpers() {
        let mut canvas = InkCanvas::new([1.0, 0.9, 0.0, 1.0]);
        canvas.begin_highlighter(Point::new(10.0, 10.0), 6.0);
        canvas.extend_straight_line(Point::new(110.0, 10.0));
        canvas.end(0.0);

        let hl = &canvas.strokes[0];
        assert!(hl.highlighter);
        assert!(hl.width >= 18.0);
        assert!(hl.color[3] <= 0.42);
        assert_eq!(hl.points.len(), 2);

        let rect = InkStroke::rectangle(
            Point::new(0.0, 0.0),
            Point::new(40.0, 20.0),
            [0.0, 1.0, 0.0, 1.0],
            4.0,
            false,
        );
        assert_eq!(rect.points.len(), 5);
        assert_eq!(rect.points[0], rect.points[4]);
    }

    #[test]
    fn hit_test_and_erase_near() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        // Stroke 0: horizontal line y=10, x in [0, 100]
        canvas.push_stroke(InkStroke::straight_line(
            Point::new(0.0, 10.0),
            Point::new(100.0, 10.0),
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
        ));
        // Stroke 1: overlapping horizontal line y=12, x in [40, 100]
        canvas.push_stroke(InkStroke::straight_line(
            Point::new(40.0, 12.0),
            Point::new(100.0, 12.0),
            [0.0, 0.0, 1.0, 1.0],
            4.0,
            false,
            false,
        ));
        // Stroke 2: far away at y=200
        canvas.push_stroke(InkStroke::straight_line(
            Point::new(0.0, 200.0),
            Point::new(100.0, 200.0),
            [0.0, 1.0, 0.0, 1.0],
            4.0,
            false,
            false,
        ));

        // Topmost matching stroke should win.
        assert_eq!(canvas.hit_test(Point::new(50.0, 11.0), 6.0), Some(1));
        assert_eq!(canvas.hit_test(Point::new(10.0, 11.0), 6.0), Some(0));
        assert_eq!(canvas.hit_test(Point::new(50.0, 100.0), 6.0), None);

        // erase_near removes both overlapping strokes, keeping stroke 2.
        let erased = canvas.erase_near(Point::new(50.0, 11.0), 6.0);
        assert_eq!(erased.len(), 2);
        assert_eq!(canvas.strokes.len(), 1);
        assert!((canvas.strokes[0].points[0].y - 200.0).abs() < 1e-4);
    }

    #[test]
    fn undo_redo_and_insert_stroke() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        assert!(!canvas.can_undo());
        assert!(!canvas.can_redo());

        canvas.begin(Point::new(0.0, 0.0), 4.0);
        canvas.extend(Point::new(20.0, 0.0));
        canvas.end(0.0);
        canvas.begin(Point::new(0.0, 10.0), 4.0);
        canvas.extend(Point::new(20.0, 10.0));
        canvas.end(0.0);

        assert_eq!(canvas.strokes.len(), 2);
        let undone = canvas.undo_last().expect("undo should return stroke");
        assert!((undone.points[0].y - 10.0).abs() < 1e-4);
        assert_eq!(canvas.strokes.len(), 1);
        assert!(canvas.can_redo());

        assert!(canvas.redo_last());
        assert_eq!(canvas.strokes.len(), 2);
        assert!(!canvas.can_redo());

        // Remove index 0 and re-insert at index 0.
        let removed = canvas.remove_stroke(0).unwrap();
        assert_eq!(canvas.strokes.len(), 1);
        canvas.insert_stroke(0, removed);
        assert_eq!(canvas.strokes.len(), 2);
        assert!((canvas.strokes[0].points[0].y - 0.0).abs() < 1e-4);
    }

    #[test]
    fn rectangle_smoothing_preserves_crisp_corners() {
        let rect = InkStroke::rectangle(
            Point::new(10.0, 20.0),
            Point::new(110.0, 80.0),
            [0.0, 1.0, 0.0, 1.0],
            4.0,
            false,
        );
        assert!(rect.is_axis_aligned_rect());
        let smoothed = rect.smoothed_points();
        assert_eq!(smoothed, rect.points);
    }

    #[test]
    fn degenerate_and_non_finite_inputs_do_not_panic_or_corrupt() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        // Non-finite begin is ignored.
        canvas.begin(Point::new(f32::NAN, 10.0), 4.0);
        assert!(!canvas.is_drawing());
        assert!(canvas.strokes.is_empty());

        // Single-point dot stroke works cleanly with smoothing, arrow, and hit_test.
        canvas.begin(Point::new(50.0, 50.0), 6.0);
        canvas.extend(Point::new(f32::INFINITY, 50.0)); // ignored
        canvas.set_arrow(true);
        let cloned = canvas.end_and_clone(f64::INFINITY).expect("should finish");
        assert_eq!(cloned.points.len(), 1);
        assert!(cloned.fade_delay.is_none());
        assert_eq!(cloned.smoothed_points(), vec![Point::new(50.0, 50.0)]);
        assert!(cloned.arrowhead_segments().is_none());
        assert!(cloned.hit_test(Point::new(52.0, 50.0), 4.0));
        assert!(!cloned.hit_test(Point::new(f32::NAN, 50.0), 4.0));

        // Non-finite fade_seconds on unhold_and_fade must not panic.
        canvas.unhold_and_fade(f64::NAN);
        canvas.unhold_and_fade(f64::INFINITY);
    }

    #[test]
    fn arrowhead_handles_small_loop_and_wide_highlighter_cap() {
        // Small U-turn loop that returns right back to its starting point.
        let loop_stroke = InkStroke {
            points: vec![
                Point::new(100.0, 100.0),
                Point::new(110.0, 100.0),
                Point::new(110.0, 110.0),
                Point::new(100.0, 100.0),
            ],
            color: [1.0, 0.0, 0.0, 1.0],
            width: 5.0,
            arrow: true,
            highlighter: false,
            finished_at: Some(Instant::now()),
            fade_delay: None,
        };
        let wings = loop_stroke
            .arrowhead_segments()
            .expect("small loop should still produce valid arrowhead");
        assert!(wings[0].1.is_finite() && wings[1].1.is_finite());

        // Huge width arrowhead is capped cleanly to MAX_ARROW_HEAD_SIZE.
        let wide_arrow = InkStroke::straight_line(
            Point::new(0.0, 0.0),
            Point::new(300.0, 0.0),
            [1.0, 1.0, 0.0, 0.4],
            60.0,
            true,
            true,
        );
        let wings = wide_arrow.arrowhead_segments().expect("wide arrow wings");
        let wing_len = wings[0].0.dist(wings[0].1);
        assert!(wing_len <= MAX_ARROW_HEAD_SIZE + 0.01);
    }

    #[test]
    fn swept_segment_eraser_catches_thin_stroke_without_skipping() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        // Vertical line at x=100, y in [0, 200]
        canvas.push_stroke(InkStroke::straight_line(
            Point::new(100.0, 0.0),
            Point::new(100.0, 200.0),
            [1.0, 0.0, 0.0, 1.0],
            3.0,
            false,
            false,
        ));
        // Neither endpoint (40, 100) nor (160, 100) is within radius 8 of x=100,
        // but the swept segment crosses straight through it!
        assert!(canvas.hit_test(Point::new(40.0, 100.0), 8.0).is_none());
        assert!(canvas.hit_test(Point::new(160.0, 100.0), 8.0).is_none());
        let erased = canvas.erase_along_segment_indexed(
            Point::new(40.0, 100.0),
            Point::new(160.0, 100.0),
            8.0,
        );
        assert_eq!(erased.len(), 1);
        assert!(canvas.strokes.is_empty());
    }

    #[test]
    fn prune_works_safely_while_drawing_active_stroke() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let t0 = Instant::now();
        // Push an already-fading stroke at index 0.
        canvas.push_stroke(InkStroke {
            points: vec![Point::new(0.0, 0.0), Point::new(20.0, 0.0)],
            color: [1.0, 0.0, 0.0, 1.0],
            width: 4.0,
            arrow: false,
            highlighter: false,
            finished_at: Some(t0),
            fade_delay: Some(Duration::from_secs(1)),
        });
        // Start drawing a new active stroke at index 1.
        canvas.begin(Point::new(50.0, 50.0), 4.0);
        assert!(canvas.is_drawing());

        // Prune after index 0 expires: index 0 removed, active stroke shifts to index 0!
        canvas.prune(t0 + Duration::from_secs(5));
        assert_eq!(canvas.strokes.len(), 1);
        assert!(canvas.is_drawing());
        canvas.extend(Point::new(80.0, 50.0));
        assert_eq!(canvas.strokes[0].points.len(), 2);
    }

    #[test]
    fn point_decimation_caps_unbounded_stroke_growth() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        canvas.begin(Point::new(0.0, 0.0), 4.0);
        for i in 1..=(MAX_POINTS_PER_STROKE + 500) {
            canvas.extend(Point::new(i as f32 * 4.0, (i % 7) as f32 * 5.0));
        }
        let stroke = canvas.end_and_clone(0.0).unwrap();
        assert!(stroke.points.len() <= MAX_POINTS_PER_STROKE);
        assert_eq!(stroke.points[0], Point::new(0.0, 0.0));
        let last_x = (MAX_POINTS_PER_STROKE + 500) as f32 * 4.0;
        assert!((stroke.points.last().unwrap().x - last_x).abs() < 1e-3);
    }
}
