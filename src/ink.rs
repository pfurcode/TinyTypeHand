use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn dist(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

#[derive(Debug, Clone)]
pub struct InkStroke {
    pub points: Vec<Point>,
    pub color: [f32; 4],
    pub width: f32,
    pub arrow: bool,
    pub finished_at: Option<Instant>,
    pub fade_delay: Option<Duration>,
}

impl InkStroke {
    const FADE_DURATION: f32 = 0.6;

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

    /// Produces a smoothed polyline using quadratic Bezier midpoint subdivision.
    pub fn smoothed_points(&self) -> Vec<Point> {
        let n = self.points.len();
        if n <= 2 {
            return self.points.clone();
        }
        let mut out = Vec::with_capacity(n * 4);
        out.push(self.points[0]);
        let mut cur = self.points[0];
        for i in 1..n {
            let prev = self.points[i - 1];
            let p = self.points[i];
            let mid = Point::new((prev.x + p.x) * 0.5, (prev.y + p.y) * 0.5);
            // Subdivide quadratic curve from `cur` through `prev` to `mid`
            let steps = 8;
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                let inv = 1.0 - t;
                let x = inv * inv * cur.x + 2.0 * inv * t * prev.x + t * t * mid.x;
                let y = inv * inv * cur.y + 2.0 * inv * t * prev.y + t * t * mid.y;
                out.push(Point::new(x, y));
            }
            cur = mid;
        }
        out.push(*self.points.last().unwrap());
        out
    }

    /// Returns the two arrowhead wing segments `(end, wing_tip)` when `arrow` is true.
    pub fn arrowhead_segments(&self) -> Option<[(Point, Point); 2]> {
        if !self.arrow || self.points.len() < 2 {
            return None;
        }
        let end = *self.points.last()?;
        let size = (self.width * 3.2).max(14.0);
        let back = self
            .points
            .iter()
            .rev()
            .find(|p| end.dist(**p) >= size * 1.2)
            .copied()
            .unwrap_or(self.points[0]);
        let length = end.dist(back);
        if length <= 1.0 {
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
}

impl InkCanvas {
    pub fn new(color: [f32; 4]) -> Self {
        Self {
            strokes: Vec::new(),
            active: None,
            color,
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.active.is_some()
    }

    pub fn has_fading_strokes(&self) -> bool {
        self.strokes.iter().any(|s| s.fade_delay.is_some())
    }

    pub fn begin(&mut self, point: Point, width: f32) {
        let stroke = InkStroke {
            points: vec![point],
            color: self.color,
            width,
            arrow: false,
            finished_at: None,
            fade_delay: None,
        };
        self.strokes.push(stroke);
        self.active = Some(self.strokes.len() - 1);
    }

    pub fn extend(&mut self, point: Point) {
        let Some(idx) = self.active else { return };
        let Some(stroke) = self.strokes.get_mut(idx) else { return };
        if let Some(&last) = stroke.points.last() {
            if last.dist(point) < 3.0 {
                return;
            }
        }
        stroke.points.push(point);
    }

    pub fn set_arrow(&mut self, arrow: bool) {
        if let Some(idx) = self.active {
            if let Some(stroke) = self.strokes.get_mut(idx) {
                stroke.arrow = arrow;
            }
        }
    }

    pub fn end(&mut self, fade_seconds: f64) {
        let Some(idx) = self.active.take() else { return };
        if let Some(stroke) = self.strokes.get_mut(idx) {
            stroke.finished_at = Some(Instant::now());
            if fade_seconds > 0.0 {
                stroke.fade_delay = Some(Duration::from_secs_f64(fade_seconds.max(0.5)));
            }
        }
    }

    pub fn prune(&mut self, now: Instant) {
        if self.active.is_none() {
            self.strokes.retain(|s| !s.is_expired(now));
        }
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.strokes.clear();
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
}
