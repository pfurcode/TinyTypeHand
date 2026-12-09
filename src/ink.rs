use std::time::{Duration, Instant};

const MAX_STROKES: usize = 2000;
const MAX_POINTS_PER_STROKE: usize = 8192;
const MAX_REDO_STACK: usize = 100;
const MAX_ARROW_HEAD_SIZE: f32 = 48.0;
const MAX_FADE_SECONDS: f64 = 3600.0;
const SIMPLIFY_EPSILON_PX: f32 = 0.6;
const SIMPLIFY_MIN_POINTS: usize = 9;

#[derive(Debug, Clone, Copy)]
pub struct TapRipple {
    pub x: f32,
    pub y: f32,
    pub color: [f32; 4],
    pub born_at: Instant,
    pub duration_secs: f32,
}

impl TapRipple {
    pub fn new(x: f32, y: f32, color: [f32; 4], now: Instant) -> Self {
        Self {
            x,
            y,
            color: sanitize_color(color),
            born_at: now,
            duration_secs: 0.42,
        }
    }

    /// Progress in `0.0..=1.0`.
    pub fn progress(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.born_at).as_secs_f32()
            / self.duration_secs.max(0.05))
        .clamp(0.0, 1.0)
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.born_at).as_secs_f32() >= self.duration_secs
    }
}

/// Snaps `end` relative to `start` when within 6° of horizontal, vertical, or 45° diagonals.
pub fn snap_straight_endpoint(start: Point, end: Point) -> Point {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = dx.hypot(dy);
    if !len.is_finite() || len < 1.0 {
        return end;
    }
    let angle = dy.atan2(dx);
    let step = std::f32::consts::FRAC_PI_4; // 45°
    let nearest = (angle / step).round() * step;
    let snap_thresh = 6.0_f32.to_radians();
    if (angle - nearest).abs() <= snap_thresh {
        Point::new(start.x + nearest.cos() * len, start.y + nearest.sin() * len)
    } else {
        end
    }
}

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
    (o1 > 0.0 && o2 < 0.0 || o1 < 0.0 && o2 > 0.0)
        && (o3 > 0.0 && o4 < 0.0 || o3 < 0.0 && o4 > 0.0)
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

/// Iterative Douglas-Peucker polyline simplification (preserves first & last point).
fn simplify_polyline(points: &[Point], epsilon: f32) -> Vec<Point> {
    let n = points.len();
    if n <= 2 || !epsilon.is_finite() || epsilon <= 0.0 {
        return points.to_vec();
    }
    let eps_sq = epsilon * epsilon;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;

    let mut stack = vec![(0usize, n - 1)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = points[start];
        let b = points[end];
        let mut max_d2 = -1.0_f32;
        let mut max_idx = start;
        for (idx, &p) in points.iter().enumerate().take(end).skip(start + 1) {
            if !p.is_finite() {
                continue;
            }
            let d2 = point_to_segment_distance_sq(p, a, b);
            if d2 > max_d2 {
                max_d2 = d2;
                max_idx = idx;
            }
        }
        if max_d2 > eps_sq && max_idx > start && max_idx < end {
            keep[max_idx] = true;
            stack.push((start, max_idx));
            stack.push((max_idx, end));
        }
    }

    let mut out = Vec::with_capacity(n);
    for (idx, &p) in points.iter().enumerate() {
        if keep[idx] {
            out.push(p);
        }
    }
    out
}

fn compute_bounds(points: &[Point]) -> Option<(f32, f32, f32, f32)> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &p in points {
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

fn compute_smoothed_points_into(points: &[Point], is_rect: bool, out: &mut Vec<Point>) {
    out.clear();
    let n = points.len();
    if n == 0 {
        return;
    }
    if n <= 2 || is_rect {
        for &p in points {
            if p.is_finite() && out.last().is_none_or(|&lp| lp.dist(p) > 1e-4) {
                out.push(p);
            }
        }
        return;
    }

    // Detect smooth closed loops (e.g. snapped circles/ovals or closed freehand rings) and apply
    // periodic quadratic B-spline smoothing so the start/end seam has exact C1 tangent continuity
    // instead of a corner kink at `points[0]`.
    if n >= 4 {
        let mut ring: Vec<Point> = Vec::with_capacity(n);
        for &p in points {
            if p.is_finite() && ring.last().is_none_or(|&lp| lp.dist(p) > 1e-4) {
                ring.push(p);
            }
        }
        if ring.len() >= 4 && ring.first().unwrap().dist(*ring.last().unwrap()) <= 1e-2 {
            ring.pop();
            let k = ring.len();
            if k >= 3 {
                out.reserve(k * 4 + 2);
                let first_mid = Point::new(
                    (ring[k - 1].x + ring[0].x) * 0.5,
                    (ring[k - 1].y + ring[0].y) * 0.5,
                );
                out.push(first_mid);
                for i in 0..k {
                    let prev_pt = ring[(i + k - 1) % k];
                    let ctrl = ring[i];
                    let next_pt = ring[(i + 1) % k];
                    let start = Point::new((prev_pt.x + ctrl.x) * 0.5, (prev_pt.y + ctrl.y) * 0.5);
                    let end = Point::new((ctrl.x + next_pt.x) * 0.5, (ctrl.y + next_pt.y) * 0.5);
                    let seg_len = start.dist(ctrl) + ctrl.dist(end);
                    if seg_len <= 1e-4 {
                        continue;
                    }
                    let steps = ((seg_len / 5.0).ceil() as usize).clamp(2, 8);
                    for s in 1..=steps {
                        let t = s as f32 / steps as f32;
                        let inv = 1.0 - t;
                        let x = inv * inv * start.x + 2.0 * inv * t * ctrl.x + t * t * end.x;
                        let y = inv * inv * start.y + 2.0 * inv * t * ctrl.y + t * t * end.y;
                        let pt = Point::new(x, y);
                        if out.last().is_none_or(|&lp| lp.dist(pt) > 1e-4) {
                            out.push(pt);
                        }
                    }
                }
                if out.last().is_none_or(|&lp| lp.dist(first_mid) > 1e-4) {
                    out.push(first_mid);
                }
                return;
            }
        }
    }

    let Some(first) = points.iter().copied().find(|p| p.is_finite()) else {
        return;
    };
    out.reserve(n * 5);
    out.push(first);
    let mut cur = first;
    let mut prev = first;
    let mut last_finite = first;
    let mut saw_second = false;
    for &p in points.iter().skip(1) {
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

/// Cached per-stroke AABB and Bezier-smoothed polyline for O(1) hit-test pre-rejection
/// and zero-allocation 120 Hz rendering & eraser queries.
#[derive(Debug, Clone, Default)]
struct StrokeGeomCache {
    bounds_valid: bool,
    smoothed_valid: bool,
    point_len: usize,
    first: Option<Point>,
    mid: Option<Point>,
    last: Option<Point>,
    bounds: Option<(f32, f32, f32, f32)>,
    smoothed: Vec<Point>,
}

impl StrokeGeomCache {
    #[inline]
    fn matches(&self, points: &[Point]) -> bool {
        self.point_len == points.len()
            && self.first == points.first().copied()
            && self.last == points.last().copied()
            && self.mid == points.get(points.len() / 2).copied()
    }

    fn set_signature(&mut self, points: &[Point]) {
        self.point_len = points.len();
        self.first = points.first().copied();
        self.mid = points.get(points.len() / 2).copied();
        self.last = points.last().copied();
    }

    fn invalidate(&mut self) {
        self.bounds_valid = false;
        self.smoothed_valid = false;
        self.smoothed.clear();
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
    cache: StrokeGeomCache,
}

impl InkStroke {
    const FADE_DURATION: f32 = 0.6;

    /// Constructs a new `InkStroke` with warmed geometry cache.
    pub fn from_parts(
        points: Vec<Point>,
        color: [f32; 4],
        width: f32,
        arrow: bool,
        highlighter: bool,
        finished_at: Option<Instant>,
        fade_delay: Option<Duration>,
    ) -> Self {
        let clean_points: Vec<Point> = points.into_iter().filter(|p| p.is_finite()).collect();
        let mut stroke = Self {
            points: clean_points,
            color: sanitize_color(color),
            width: sanitize_width(width),
            arrow,
            highlighter,
            finished_at,
            fade_delay,
            cache: StrokeGeomCache::default(),
        };
        stroke.refresh_cache();
        stroke
    }

    /// Recomputes cached AABB and smoothed polyline (call if `points` was mutated directly).
    pub fn refresh_cache(&mut self) {
        self.cache.bounds = compute_bounds(&self.points);
        self.cache.bounds_valid = true;
        let is_rect = self.is_axis_aligned_rect();
        if self.points.len() >= 3 && !is_rect {
            compute_smoothed_points_into(&self.points, false, &mut self.cache.smoothed);
            self.cache.smoothed_valid = true;
        } else {
            self.cache.smoothed.clear();
            self.cache.smoothed_valid = false;
        }
        self.cache.set_signature(&self.points);
    }

    /// O(1) incremental bounds update when a single finite point is appended during live drawing.
    fn update_cache_for_pushed_point(&mut self, p: Point) {
        if self.cache.bounds_valid && self.cache.point_len + 1 == self.points.len() {
            self.cache.bounds = Some(match self.cache.bounds {
                Some((min_x, max_x, min_y, max_y)) => {
                    (min_x.min(p.x), max_x.max(p.x), min_y.min(p.y), max_y.max(p.y))
                }
                None => (p.x, p.x, p.y, p.y),
            });
            self.cache.smoothed_valid = false;
            self.cache.set_signature(&self.points);
        } else {
            self.cache.bounds = compute_bounds(&self.points);
            self.cache.bounds_valid = true;
            self.cache.smoothed_valid = false;
            self.cache.set_signature(&self.points);
        }
    }

    /// Creates a straight-line stroke between `start` and `end`.
    pub fn straight_line(
        start: Point,
        end: Point,
        color: [f32; 4],
        width: f32,
        arrow: bool,
        highlighter: bool,
    ) -> Self {
        Self::from_parts(
            vec![start, end],
            color,
            width,
            arrow,
            highlighter,
            Some(Instant::now()),
            None,
        )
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
        Self::from_parts(
            vec![p0, p1, p2, p3, p0],
            color,
            width,
            false,
            highlighter,
            Some(Instant::now()),
            None,
        )
    }

    /// Builds a smooth closed ellipse (or circle when `rx == ry`) polyline.
    pub fn ellipse_points(cx: f32, cy: f32, rx: f32, ry: f32, segments: usize) -> Vec<Point> {
        let cx = if cx.is_finite() { cx } else { 0.0 };
        let cy = if cy.is_finite() { cy } else { 0.0 };
        let rx = if rx.is_finite() { rx.abs().max(0.5) } else { 10.0 };
        let ry = if ry.is_finite() { ry.abs().max(0.5) } else { 10.0 };
        let n = segments.clamp(16, 72);
        let mut pts = Vec::with_capacity(n + 1);
        for i in 0..=n {
            let theta = (i as f32 / n as f32) * std::f32::consts::TAU;
            pts.push(Point::new(cx + rx * theta.cos(), cy + ry * theta.sin()));
        }
        pts
    }

    /// Analyzes a freehand polyline and returns snapped clean geometry `(shape_name, new_points)`
    /// if it closely resembles a straight line, circle/oval, or axis-aligned rectangle.
    pub fn recognize_smart_shape(points: &[Point]) -> Option<(&'static str, Vec<Point>)> {
        if points.len() < 8 {
            return None;
        }
        let first = *points.first()?;
        let last = *points.last()?;
        if !first.is_finite() || !last.is_finite() {
            return None;
        }
        let mut path_len = 0.0_f32;
        for w in points.windows(2) {
            if w[0].is_finite() && w[1].is_finite() {
                path_len += w[0].dist(w[1]);
            }
        }
        if path_len < 42.0 {
            return None;
        }

        // 1. Straight line detection
        let chord = first.dist(last);
        if chord >= 36.0 && chord / path_len >= 0.87 {
            let mut max_err_sq = 0.0_f32;
            for &p in points {
                if p.is_finite() {
                    max_err_sq = max_err_sq.max(point_to_segment_distance_sq(p, first, last));
                }
            }
            let max_err = max_err_sq.sqrt();
            if max_err <= (chord * 0.085).clamp(8.0, 26.0) {
                let snapped_end = snap_straight_endpoint(first, last);
                return Some(("Line", vec![first, snapped_end]));
            }
        }

        // 2. Closed shapes (circle/oval or rectangle)
        let (min_x, max_x, min_y, max_y) = compute_bounds(points)?;
        let w = max_x - min_x;
        let h = max_y - min_y;
        if w < 26.0 || h < 26.0 {
            return None;
        }
        let close_gap = first.dist(last);
        if close_gap > (path_len * 0.26).clamp(32.0, 140.0) {
            return None;
        }

        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let rx = (w * 0.5).max(1.0);
        let ry = (h * 0.5).max(1.0);

        // Compute normalized ellipse fit error vs bounding-box edge fit error.
        let mut ellipse_sq_sum = 0.0_f32;
        let mut ellipse_max_err = 0.0_f32;
        let mut rect_dist_sum = 0.0_f32;
        let mut rect_max_err = 0.0_f32;
        let mut count = 0usize;
        for &p in points {
            if !p.is_finite() {
                continue;
            }
            count += 1;
            let nx = (p.x - cx) / rx;
            let ny = (p.y - cy) / ry;
            let r_err = (nx.hypot(ny) - 1.0).abs();
            ellipse_sq_sum += r_err * r_err;
            ellipse_max_err = ellipse_max_err.max(r_err);

            let d_edge = (p.x - min_x)
                .abs()
                .min((max_x - p.x).abs())
                .min((p.y - min_y).abs())
                .min((max_y - p.y).abs());
            rect_dist_sum += d_edge;
            rect_max_err = rect_max_err.max(d_edge);
        }
        if count == 0 {
            return None;
        }
        let ellipse_rms = (ellipse_sq_sum / count as f32).sqrt();
        let rect_mean_norm = (rect_dist_sum / count as f32) / w.min(h).max(1.0);
        let rect_max_norm = rect_max_err / w.min(h).max(1.0);

        // Check corner presence (a circle's closest point to a corner is 0.207 * D away,
        // whereas a true box passes within ~0.13 * min(w, h) of its corners).
        let corner_tol = w.min(h) * 0.14;
        let corners = [
            Point::new(min_x, min_y),
            Point::new(max_x, min_y),
            Point::new(max_x, max_y),
            Point::new(min_x, max_y),
        ];
        let corners_hit = corners
            .iter()
            .filter(|&&c| points.iter().any(|&p| p.is_finite() && p.dist(c) <= corner_tol))
            .count();

        let is_box_candidate =
            corners_hit >= 3 && rect_mean_norm <= 0.11 && rect_max_norm <= 0.24;
        let is_ellipse_candidate = ellipse_rms <= 0.18 && ellipse_max_err <= 0.40;

        if is_box_candidate && (!is_ellipse_candidate || rect_mean_norm < ellipse_rms) {
            let p0 = Point::new(min_x, min_y);
            let p1 = Point::new(max_x, min_y);
            let p2 = Point::new(max_x, max_y);
            let p3 = Point::new(min_x, max_y);
            return Some(("Box", vec![p0, p1, p2, p3, p0]));
        }

        if is_ellipse_candidate {
            let aspect = rx / ry;
            if (0.78..=1.28).contains(&aspect) {
                let r = (rx + ry) * 0.5;
                return Some(("Circle", Self::ellipse_points(cx, cy, r, r, 48)));
            } else {
                return Some(("Oval", Self::ellipse_points(cx, cy, rx, ry, 48)));
            }
        }

        None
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
        if self.cache.bounds_valid && self.cache.matches(&self.points) {
            return self.cache.bounds;
        }
        compute_bounds(&self.points)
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
        } else if self.cache.smoothed_valid && self.cache.matches(&self.points) {
            let smoothed = &self.cache.smoothed;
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
        } else if self.cache.smoothed_valid && self.cache.matches(&self.points) {
            let smoothed = &self.cache.smoothed;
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
        // Fast O(1) cached AABB pre-rejection using the convex-hull property of quadratic Bezier curves.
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

    /// Writes a smoothed polyline into a reusable buffer using cached Bezier subdivision when available.
    pub fn smoothed_points_into(&self, out: &mut Vec<Point>) {
        if self.cache.smoothed_valid && self.cache.matches(&self.points) {
            out.clear();
            out.extend_from_slice(&self.cache.smoothed);
            return;
        }
        compute_smoothed_points_into(&self.points, self.is_axis_aligned_rect(), out);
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
    active_snapped: bool,
    pub color: [f32; 4],
    pub hold_mode: bool,
    redo_stack: Vec<InkStroke>,
    version: u64,
}

impl InkCanvas {
    pub fn new(color: [f32; 4]) -> Self {
        Self {
            strokes: Vec::new(),
            active: None,
            active_snapped: false,
            color,
            hold_mode: false,
            redo_stack: Vec::new(),
            version: 0,
        }
    }

    /// Monotonic counter incremented on every stroke mutation (useful for static-ink caching).
    pub fn version(&self) -> u64 {
        self.version
    }

    #[inline]
    fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    pub fn is_drawing(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_fading_strokes(&self) -> bool {
        self.strokes.iter().any(|s| s.fade_delay.is_some())
    }

    /// Returns true only when at least one stroke has passed its pre-fade hold delay and its
    /// opacity is actively decreasing right now.
    pub fn is_actively_fading(&self, now: Instant) -> bool {
        self.strokes.iter().any(|s| {
            if let (Some(done), Some(delay)) = (s.finished_at, s.fade_delay) {
                now.saturating_duration_since(done) >= delay
            } else {
                false
            }
        })
    }

    /// Returns the earliest instant at which a held-but-fading stroke will begin fading.
    pub fn next_fade_deadline(&self, now: Instant) -> Option<Instant> {
        self.strokes
            .iter()
            .filter_map(|s| {
                let (Some(done), Some(delay)) = (s.finished_at, s.fade_delay) else {
                    return None;
                };
                let start = done.checked_add(delay)?;
                if start > now {
                    Some(start)
                } else {
                    None
                }
            })
            .min()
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
        let changed_mode = self.hold_mode != hold;
        self.hold_mode = hold;
        let mut unfaded = false;
        if hold {
            for stroke in &mut self.strokes {
                if stroke.fade_delay.is_some() {
                    stroke.fade_delay = None;
                    unfaded = true;
                }
            }
        }
        if changed_mode || unfaded {
            self.bump_version();
        }
    }

    /// Turns off Hold mode and optionally starts fading all currently finished strokes.
    pub fn unhold_and_fade(&mut self, fade_seconds: f64) {
        let mut changed = self.hold_mode;
        self.hold_mode = false;
        if let Some(delay) = sanitize_fade_delay(fade_seconds) {
            let now = Instant::now();
            for (idx, stroke) in self.strokes.iter_mut().enumerate() {
                if self.active != Some(idx) {
                    stroke.finished_at = Some(now);
                    stroke.fade_delay = Some(delay);
                    changed = true;
                }
            }
        }
        if changed {
            self.bump_version();
        }
    }

    fn finalize_orphaned_active(&mut self) {
        self.active_snapped = false;
        if let Some(prev_idx) = self.active.take() {
            if let Some(prev) = self.strokes.get_mut(prev_idx) {
                prev.finished_at.get_or_insert_with(Instant::now);
                prev.refresh_cache();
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
        let stroke = InkStroke::from_parts(
            vec![point],
            sanitize_color(self.color),
            sanitize_width(width),
            false,
            false,
            None,
            None,
        );
        self.strokes.push(stroke);
        self.active = Some(self.strokes.len() - 1);
        self.active_snapped = false;
        self.bump_version();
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
        let stroke = InkStroke::from_parts(
            vec![point],
            hl_color,
            hl_width,
            false,
            true,
            None,
            None,
        );
        self.strokes.push(stroke);
        self.active = Some(self.strokes.len() - 1);
        self.active_snapped = false;
        self.bump_version();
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
        let mut decimated_points = false;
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
            stroke.cache.invalidate();
            decimated_points = true;
        }
        stroke.points.push(point);
        if decimated_points {
            stroke.cache.bounds = compute_bounds(&stroke.points);
            stroke.cache.bounds_valid = true;
            stroke.cache.set_signature(&stroke.points);
        } else {
            stroke.update_cache_for_pushed_point(point);
        }
        self.bump_version();
    }

    /// Replaces the active stroke geometry with a straight line from its origin to `end`.
    pub fn extend_straight_line(&mut self, end: Point) {
        if !end.is_finite() {
            return;
        }
        let Some(idx) = self.active else { return };
        let Some(stroke) = self.strokes.get_mut(idx) else { return };
        if let Some(&start) = stroke.points.first() {
            if stroke.points.len() == 2 && stroke.points[1] == end {
                return;
            }
            stroke.points.clear();
            stroke.points.push(start);
            stroke.points.push(end);
            stroke.refresh_cache();
            self.active_snapped = false;
            self.bump_version();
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
            if stroke.points.len() == 5
                && !stroke.arrow
                && stroke.points[1] == p1
                && stroke.points[2] == end
                && stroke.points[3] == p3
                && stroke.points[4] == start
            {
                return;
            }
            stroke.points.clear();
            stroke.points.extend_from_slice(&[start, p1, end, p3, start]);
            stroke.arrow = false;
            stroke.refresh_cache();
            self.active_snapped = false;
            self.bump_version();
        }
    }

    /// Attempts to recognize and snap the active freehand stroke into a clean Line, Circle, Oval, or Box.
    pub fn try_snap_active_smart_shape(&mut self) -> Option<&'static str> {
        let idx = self.active?;
        let stroke = self.strokes.get_mut(idx)?;
        if stroke.points.len() < 8 || stroke.is_axis_aligned_rect() {
            return None;
        }
        let (kind, snapped) = InkStroke::recognize_smart_shape(&stroke.points)?;
        stroke.points = snapped;
        if kind != "Line" {
            stroke.arrow = false;
        }
        stroke.refresh_cache();
        self.active_snapped = true;
        self.bump_version();
        Some(kind)
    }

    pub fn set_arrow(&mut self, arrow: bool) {
        if let Some(idx) = self.active {
            if let Some(stroke) = self.strokes.get_mut(idx) {
                if stroke.arrow != arrow {
                    stroke.arrow = arrow;
                    self.bump_version();
                }
            }
        }
    }

    pub fn set_highlighter(&mut self, highlighter: bool) {
        if let Some(idx) = self.active {
            if let Some(stroke) = self.strokes.get_mut(idx) {
                if stroke.highlighter != highlighter {
                    stroke.highlighter = highlighter;
                    self.bump_version();
                }
            }
        }
    }

    pub fn end(&mut self, fade_seconds: f64) {
        let _ = self.end_and_clone(fade_seconds);
    }

    /// Finishes the active stroke (applying gentle Douglas-Peucker simplification for dense
    /// freehand strokes and warming its geometry cache) and returns a clone for `UndoHistory`.
    pub fn end_and_clone(&mut self, fade_seconds: f64) -> Option<InkStroke> {
        let idx = self.active.take()?;
        let was_snapped = self.active_snapped;
        self.active_snapped = false;
        let stroke = self.strokes.get_mut(idx)?;
        // Preserve full segment resolution for smart-snapped circles/ovals/lines/boxes so
        // Douglas-Peucker simplification never coarsens small snapped ellipses into polygons.
        if !was_snapped
            && !stroke.arrow
            && !stroke.is_axis_aligned_rect()
            && stroke.points.len() >= SIMPLIFY_MIN_POINTS
        {
            stroke.points = simplify_polyline(&stroke.points, SIMPLIFY_EPSILON_PX);
        }
        stroke.finished_at = Some(Instant::now());
        if self.hold_mode {
            stroke.fade_delay = None;
        } else {
            stroke.fade_delay = sanitize_fade_delay(fade_seconds);
        }
        stroke.refresh_cache();
        let cloned = stroke.clone();
        self.bump_version();
        Some(cloned)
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
                self.active_snapped = false;
            } else if active_idx > index {
                self.active = Some(active_idx - 1);
            }
        }
        let removed = self.strokes.remove(index);
        self.bump_version();
        Some(removed)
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
    pub fn push_stroke(&mut self, mut stroke: InkStroke) {
        self.redo_stack.clear();
        self.enforce_stroke_cap();
        stroke.refresh_cache();
        self.strokes.push(stroke);
        self.bump_version();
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
    pub fn insert_stroke(&mut self, index: usize, mut stroke: InkStroke) {
        let clamped = index.min(self.strokes.len());
        if let Some(active_idx) = self.active {
            if clamped <= active_idx {
                self.active = Some(active_idx + 1);
            }
        }
        stroke.refresh_cache();
        self.strokes.insert(clamped, stroke);
        self.bump_version();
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
        stroke.refresh_cache();
        self.enforce_stroke_cap();
        self.strokes.push(stroke);
        self.bump_version();
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.strokes.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn prune(&mut self, now: Instant) {
        let orig_len = self.strokes.len();
        let mut new_active = self.active;
        let mut write = 0;
        for read in 0..orig_len {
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
        if write != orig_len {
            self.bump_version();
        }
    }

    pub fn clear(&mut self) {
        let had_content = !self.strokes.is_empty() || self.active.is_some();
        self.active = None;
        self.active_snapped = false;
        self.strokes.clear();
        self.redo_stack.clear();
        if had_content {
            self.bump_version();
        }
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
        let loop_stroke = InkStroke::from_parts(
            vec![
                Point::new(100.0, 100.0),
                Point::new(110.0, 100.0),
                Point::new(110.0, 110.0),
                Point::new(100.0, 100.0),
            ],
            [1.0, 0.0, 0.0, 1.0],
            5.0,
            true,
            false,
            Some(Instant::now()),
            None,
        );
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
        canvas.push_stroke(InkStroke::from_parts(
            vec![Point::new(0.0, 0.0), Point::new(20.0, 0.0)],
            [1.0, 0.0, 0.0, 1.0],
            4.0,
            false,
            false,
            Some(t0),
            Some(Duration::from_secs(1)),
        ));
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

    #[test]
    fn canvas_version_bumps_on_mutations_and_not_on_noop_prune() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        let v0 = canvas.version();
        canvas.prune(Instant::now());
        assert_eq!(canvas.version(), v0, "noop prune must not bump version");

        canvas.begin(Point::new(0.0, 0.0), 4.0);
        let v1 = canvas.version();
        assert!(v1 > v0);

        canvas.extend(Point::new(20.0, 0.0));
        let v2 = canvas.version();
        assert!(v2 > v1);

        canvas.set_arrow(true);
        let v3 = canvas.version();
        assert!(v3 > v2);
        canvas.set_arrow(true); // noop
        assert_eq!(canvas.version(), v3);

        canvas.end(1.0);
        let v4 = canvas.version();
        assert!(v4 > v3);

        // Prune before expiration -> no version bump.
        canvas.prune(Instant::now());
        assert_eq!(canvas.version(), v4);

        // Prune after expiration -> bumps version.
        canvas.prune(Instant::now() + Duration::from_secs(10));
        assert!(canvas.version() > v4);
    }

    #[test]
    fn stroke_cache_serves_smoothed_points_and_detects_direct_mutation() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        canvas.begin(Point::new(0.0, 0.0), 4.0);
        canvas.extend(Point::new(30.0, 20.0));
        canvas.extend(Point::new(60.0, 0.0));
        canvas.end(0.0);

        let stroke = &mut canvas.strokes[0];
        assert!(stroke.cache.bounds_valid);
        assert!(stroke.cache.smoothed_valid);
        let cached_smoothed = stroke.smoothed_points();
        assert!(stroke.hit_test(Point::new(30.0, 10.0), 4.0));
        assert!(!stroke.hit_test(Point::new(500.0, 500.0), 4.0));

        // Direct mutation of `points` must NOT return stale cache data.
        stroke.points.push(Point::new(200.0, 200.0));
        assert!(stroke.hit_test(Point::new(200.0, 200.0), 4.0));
        let updated_smoothed = stroke.smoothed_points();
        assert_ne!(updated_smoothed.len(), cached_smoothed.len());
    }

    #[test]
    fn douglas_peucker_simplifies_jittery_freehand_while_preserving_curves_and_rects() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        // Nearly straight line with 40 points and ±0.2px micro-jitter.
        canvas.begin(Point::new(0.0, 100.0), 4.0);
        for i in 1..=40 {
            let jitter = if i % 2 == 0 { 0.2 } else { -0.2 };
            canvas.extend(Point::new(i as f32 * 5.0, 100.0 + jitter));
        }
        let simplified = canvas.end_and_clone(0.0).unwrap();
        assert!(
            simplified.points.len() <= 4,
            "expected jittery line to simplify sharply, got {} points",
            simplified.points.len()
        );
        assert_eq!(simplified.points[0], Point::new(0.0, 100.0));
        assert_eq!(*simplified.points.last().unwrap(), Point::new(200.0, 100.2));

        // Smooth curved arc retains enough points to preserve shape within 0.6px.
        canvas.begin(Point::new(100.0, 0.0), 4.0);
        for i in 1..=30 {
            let a = (i as f32 / 30.0) * std::f32::consts::PI;
            canvas.extend(Point::new(a.cos() * 100.0, a.sin() * 100.0));
        }
        let arc = canvas.end_and_clone(0.0).unwrap();
        assert!(arc.points.len() >= 10, "arc should preserve curvature");
        assert!(arc.distance_to_point(Point::new(0.0, 100.0)) < 1.5);
    }

    #[test]
    fn smart_shapes_recognize_line_circle_and_box() {
        // 1. Nearly horizontal freehand line snaps to crisp 2-point horizontal line.
        let line_pts: Vec<Point> = (0..16)
            .map(|i| Point::new(100.0 + i as f32 * 14.0, 200.0 + (i as f32 * 0.25)))
            .collect();
        let (kind, snapped) = InkStroke::recognize_smart_shape(&line_pts).expect("line");
        assert_eq!(kind, "Line");
        assert_eq!(snapped.len(), 2);
        assert!((snapped[1].y - snapped[0].y).abs() < 1e-3);

        // 2. Hand-drawn circle snaps to Circle.
        let circle_pts: Vec<Point> = (0..=36)
            .map(|i| {
                let a = (i as f32 / 36.0) * std::f32::consts::TAU;
                let wobble = if i % 2 == 0 { 2.0 } else { -2.0 };
                Point::new(300.0 + (80.0 + wobble) * a.cos(), 300.0 + (80.0 - wobble) * a.sin())
            })
            .collect();
        let (kind, snapped) = InkStroke::recognize_smart_shape(&circle_pts).expect("circle");
        assert_eq!(kind, "Circle");
        assert!(snapped.len() >= 32);

        // 3. Hand-drawn rectangle snaps to crisp 5-point Box.
        let mut rect_pts = Vec::new();
        for i in 0..8 {
            rect_pts.push(Point::new(100.0 + i as f32 * 25.0, 100.0));
        }
        for i in 0..8 {
            rect_pts.push(Point::new(275.0, 100.0 + i as f32 * 20.0));
        }
        for i in 0..8 {
            rect_pts.push(Point::new(275.0 - i as f32 * 25.0, 240.0));
        }
        for i in 0..=8 {
            rect_pts.push(Point::new(100.0, 240.0 - i as f32 * 17.5));
        }
        let (kind, snapped) = InkStroke::recognize_smart_shape(&rect_pts).expect("box");
        assert_eq!(kind, "Box");
        assert_eq!(snapped.len(), 5);
    }

    #[test]
    fn tap_ripple_progress_and_expiration() {
        let t0 = Instant::now();
        let r = TapRipple::new(50.0, 60.0, [1.0, 0.2, 0.2, 1.0], t0);
        assert!((r.progress(t0) - 0.0).abs() < 1e-4);
        assert!(!r.is_expired(t0 + Duration::from_millis(100)));
        assert!(r.is_expired(t0 + Duration::from_millis(500)));
    }

    #[test]
    fn stationary_line_and_rect_extensions_do_not_churn_version_and_dedup_degenerate_points() {
        let mut canvas = InkCanvas::new([1.0, 0.0, 0.0, 1.0]);
        canvas.begin(Point::new(10.0, 10.0), 4.0);
        canvas.extend_straight_line(Point::new(100.0, 10.0));
        let v_line = canvas.version();
        canvas.extend_straight_line(Point::new(100.0, 10.0));
        assert_eq!(canvas.version(), v_line, "identical straight line must not bump version");

        canvas.extend_rectangle(Point::new(120.0, 80.0));
        let v_rect = canvas.version();
        canvas.extend_rectangle(Point::new(120.0, 80.0));
        assert_eq!(canvas.version(), v_rect, "identical rectangle must not bump version");

        // Collapsed zero-size rectangle & duplicate endpoints never yield consecutive zero-length segments.
        let collapsed = InkStroke::rectangle(
            Point::new(50.0, 50.0),
            Point::new(50.0, 50.0),
            [1.0, f32::NAN, 0.0, 1.0],
            f32::NAN,
            false,
        );
        assert!(collapsed.width.is_finite() && collapsed.width >= 1.0);
        assert!(collapsed.color.iter().all(|c| c.is_finite()));
        let smoothed = collapsed.smoothed_points();
        assert_eq!(smoothed, vec![Point::new(50.0, 50.0)]);

        // Non-finite ellipse parameters produce finite points.
        let ell = InkStroke::ellipse_points(f32::NAN, 10.0, -5.0, f32::INFINITY, 24);
        assert!(ell.iter().all(|p| p.is_finite()));
    }

    #[test]
    fn snapped_small_circle_preserves_roundness_and_c1_closed_seam() {
        let mut canvas = InkCanvas::new([1.0, 0.2, 0.2, 1.0]);
        let (cx, cy, r) = (200.0_f32, 200.0_f32, 22.0_f32);
        canvas.begin(Point::new(cx + r, cy), 4.0);
        for i in 1..=36 {
            let a = (i as f32 / 36.0) * std::f32::consts::TAU;
            canvas.extend(Point::new(cx + r * a.cos(), cy + r * a.sin()));
        }
        assert_eq!(canvas.try_snap_active_smart_shape(), Some("Circle"));
        let finished = canvas.end_and_clone(0.0).expect("finished snapped circle");
        // Small snapped circle must retain full 49-point resolution instead of coarsening to a ~12-gon.
        assert_eq!(finished.points.len(), 49);

        let smoothed = finished.smoothed_points();
        assert!(smoothed.len() >= 90);
        // Closed-loop smoothing must start and end at the exact same seam point with matching tangents (C1).
        let first = smoothed[0];
        let last = *smoothed.last().unwrap();
        assert!(
            first.dist(last) < 1e-3,
            "closed smoothed circle seam must meet cleanly: first={first:?}, last={last:?}"
        );
        let d_out = (smoothed[1].x - smoothed[0].x, smoothed[1].y - smoothed[0].y);
        let d_in = (
            smoothed[smoothed.len() - 1].x - smoothed[smoothed.len() - 2].x,
            smoothed[smoothed.len() - 1].y - smoothed[smoothed.len() - 2].y,
        );
        let len_out = d_out.0.hypot(d_out.1).max(1e-6);
        let len_in = d_in.0.hypot(d_in.1).max(1e-6);
        let cos_seam = (d_out.0 * d_in.0 + d_out.1 * d_in.1) / (len_out * len_in);
        assert!(
            cos_seam > 0.98,
            "expected smooth C1 tangent across closed circle seam, got cos={cos_seam}"
        );
        // Every smoothed point should lie tightly on the circle radius.
        for &p in &smoothed {
            let dr = (p.dist(Point::new(cx, cy)) - r).abs();
            assert!(dr < 1.0, "circle point drifted {dr}px from radius {r}");
        }
    }
}
