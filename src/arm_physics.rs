use crate::pointer_style::HandMetrics;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const MIN_ROD_FRAC: f32 = 0.05;
const GRIP_LEAN_FRAC: f32 = 0.30;
const GRIP_DEPTH_FRAC: f32 = 0.12;
const LIFT_FRAC: f32 = 0.06;

/// Exponential follow rates (1/s) — frame-rate independent across 60/120/240/360 Hz.
const LAMBDA_GRIP_X: f32 = 10.0;
const LAMBDA_RADIUS: f32 = 12.0;
const LAMBDA_PRESS: f32 = 23.8;
/// Critically-damped angular spring frequency (rad/s) for silky opposite-side stick sweeps.
const FLIP_SPRING_OMEGA: f32 = 13.5;

/// Hysteresis thresholds (fraction of screen height) for flipping the stick to the top edge.
const FLIP_DOWN_THRESHOLD: f32 = 0.60;
const FLIP_UP_THRESHOLD: f32 = 0.44;

const DEFAULT_DT: f32 = 1.0 / 120.0;

#[inline]
fn wrap_pi(a: f32) -> f32 {
    if !a.is_finite() {
        return 0.0;
    }
    (a + PI).rem_euclid(TAU) - PI
}

#[inline]
fn sanitize_dt(dt_secs: f32) -> f32 {
    if dt_secs.is_nan() {
        DEFAULT_DT
    } else if dt_secs.is_infinite() {
        if dt_secs.is_sign_positive() {
            0.05
        } else {
            0.0005
        }
    } else {
        dt_secs.clamp(0.0005, 0.05)
    }
}

#[inline]
fn sanitize_dim(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v.max(1.0)
    } else {
        fallback
    }
}

#[inline]
fn sanitize_coord(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

#[inline]
fn sanitize_hand_frac(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.02, 1.0)
    } else {
        0.13
    }
}

#[inline]
fn sanitize_unit_metric(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

#[inline]
fn sanitize_aspect(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v.clamp(0.05, 10.0)
    } else {
        0.4
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HandPose {
    /// Grip anchor in top-left screen coordinates (points/pixels).
    pub grip_x: f32,
    pub grip_y: f32,
    /// Rotation angle in radians (counter-clockwise in standard math / bottom-left space).
    /// A local point `(lx, ly_up)` from grip maps to screen:
    /// `sx = grip_x + lx * cos(rot) - ly_up * sin(rot)`
    /// `sy = grip_y - (lx * sin(rot) + ly_up * cos(rot))`
    pub rotation: f32,
    pub width: f32,
    pub rod_len: f32,
    pub hand_len: f32,
    /// Normalized anchor X along `width` (`metrics.rod_x`).
    pub anchor_x_frac: f32,
    /// Shadow offset in top-left screen coordinates.
    pub shadow_offset_x: f32,
    pub shadow_offset_y: f32,
    pub shadow_radius: f32,
    pub shadow_opacity: f32,
    pub press_amount: f32,
}

impl HandPose {
    /// Transforms a local point `(lx, ly_up)` relative to the grip anchor into top-left screen coordinates.
    pub fn local_to_screen(&self, lx: f32, ly_up: f32) -> (f32, f32) {
        let (sin_r, cos_r) = self.rotation.sin_cos();
        let sx = self.grip_x + lx * cos_r - ly_up * sin_r;
        let sy = self.grip_y - (lx * sin_r + ly_up * cos_r);
        (sx, sy)
    }

    /// Returns the 4 screen-space corners `[top_left, top_right, bottom_right, bottom_left]`
    /// for a vertical band `[y_bottom_up..y_top_up]` of the pointer quad.
    pub fn quad_corners(&self, y_bottom_up: f32, y_top_up: f32) -> [(f32, f32); 4] {
        let x_left = -self.anchor_x_frac * self.width;
        let x_right = (1.0 - self.anchor_x_frac) * self.width;
        [
            self.local_to_screen(x_left, y_top_up),
            self.local_to_screen(x_right, y_top_up),
            self.local_to_screen(x_right, y_bottom_up),
            self.local_to_screen(x_left, y_bottom_up),
        ]
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LaserPose {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub core_radius: f32,
    pub glow_radius: f32,
}

#[derive(Debug, Default)]
pub struct ArmPhysics {
    pub held: bool,
    press_amount: f32,
    /// Standard mode smooth horizontal grip position.
    grip_x: Option<f32>,
    grip_target: Option<f32>,
    /// Opposite-side stick mode state (polar coordinates around cursor for singularity-free arcs).
    flipped: bool,
    grip_angle: Option<f32>,
    grip_angle_vel: f32,
    grip_angle_target: Option<f32>,
    grip_radius: Option<f32>,
    grip_radius_target: Option<f32>,
    /// Last observed logical screen dimensions, used to avoid cross-monitor whips on screen resize/switch.
    last_screen: Option<(f32, f32)>,
}

impl ArmPhysics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn press(&mut self) {
        self.press_amount = 1.0;
        self.held = true;
    }

    /// Brief unheld tap impulse (used when striking a typewriter key).
    pub fn micro_tap(&mut self) {
        if !self.held {
            let cur = if self.press_amount.is_finite() {
                self.press_amount
            } else {
                0.0
            };
            self.press_amount = cur.max(0.62);
        }
    }

    pub fn release(&mut self) {
        self.held = false;
    }

    /// Clears spatial grip tracking when switching monitors while preserving press state
    /// and opposite-side-stick hysteresis orientation.
    pub fn notify_screen_changed(&mut self) {
        self.grip_x = None;
        self.grip_target = None;
        self.grip_angle = None;
        self.grip_angle_vel = 0.0;
        self.grip_angle_target = None;
        self.grip_radius = None;
        self.grip_radius_target = None;
        self.last_screen = None;
    }

    pub fn reset(&mut self) {
        self.held = false;
        self.press_amount = 0.0;
        self.flipped = false;
        self.notify_screen_changed();
    }

    fn clear_polar_state(&mut self) {
        self.flipped = false;
        self.grip_angle = None;
        self.grip_angle_vel = 0.0;
        self.grip_angle_target = None;
        self.grip_radius = None;
        self.grip_radius_target = None;
    }

    fn check_screen_change(&mut self, screen_w: f32, screen_h: f32) {
        if let Some((pw, ph)) = self.last_screen {
            if (screen_w - pw).abs() > 1.0 || (screen_h - ph).abs() > 1.0 {
                self.notify_screen_changed();
            }
        }
        self.last_screen = Some((screen_w, screen_h));
    }

    pub fn is_settling(&self) -> bool {
        let press_target = if self.held { 1.0 } else { 0.0 };
        if (self.press_amount - press_target).abs() > 0.002 {
            return true;
        }
        if let (Some(gx), Some(target)) = (self.grip_x, self.grip_target) {
            if (target - gx).abs() > 0.15 {
                return true;
            }
        }
        if let (Some(ang), Some(t_ang)) = (self.grip_angle, self.grip_angle_target) {
            if wrap_pi(ang - t_ang).abs() > 0.0015 || self.grip_angle_vel.abs() > 0.01 {
                return true;
            }
        }
        if let (Some(r), Some(t_r)) = (self.grip_radius, self.grip_radius_target) {
            if (t_r - r).abs() > 0.15 {
                return true;
            }
        }
        false
    }

    fn step_press(&mut self, dt_secs: f32) {
        if !self.press_amount.is_finite() {
            self.press_amount = if self.held { 1.0 } else { 0.0 };
        }
        if !self.held {
            let decay = 1.0 - (-LAMBDA_PRESS * dt_secs).exp();
            self.press_amount += (0.0 - self.press_amount) * decay;
            if self.press_amount < 0.0005 {
                self.press_amount = 0.0;
            }
        } else {
            self.press_amount = self.press_amount.clamp(0.0, 1.0);
        }
    }

    /// Advances smooth grip follow and press decay for one frame (frame-rate independent).
    pub fn step_state(&mut self, cursor_x: f32, screen_w: f32, dt_secs: f32) -> f32 {
        let dt = sanitize_dt(dt_secs);
        let screen_w = sanitize_dim(screen_w, 1440.0);
        let cursor_x = sanitize_coord(cursor_x, screen_w * 0.5);
        // Clear any leftover opposite-side-stick polar state so is_settling stays accurate.
        self.clear_polar_state();
        if let Some((pw, ph)) = self.last_screen {
            if (screen_w - pw).abs() > 1.0 {
                self.grip_x = None;
                self.grip_target = None;
                self.last_screen = Some((screen_w, ph));
            }
        }

        let target_x = (cursor_x + GRIP_LEAN_FRAC * screen_w)
            .clamp(screen_w * 0.15, screen_w * 1.05);
        let follow = 1.0 - (-LAMBDA_GRIP_X * dt).exp();
        let mut gx = match self.grip_x.filter(|v| v.is_finite()) {
            Some(prev) => prev + (target_x - prev) * follow,
            None => target_x,
        };
        if (target_x - gx).abs() < 0.01 {
            gx = target_x;
        }
        self.grip_x = Some(gx);
        self.grip_target = Some(target_x);
        self.step_press(dt);
        gx
    }

    #[allow(clippy::too_many_arguments)]
    pub fn compute_hand_pose(
        &mut self,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        screen_h: f32,
        hand_len_frac: f32,
        show_shadow: bool,
        opposite_side_stick: bool,
        metrics: &HandMetrics,
        dt_secs: f32,
    ) -> HandPose {
        let dt = sanitize_dt(dt_secs);
        let screen_w = sanitize_dim(screen_w, 1440.0);
        let screen_h = sanitize_dim(screen_h, 900.0);
        let cursor_x = sanitize_coord(cursor_x, screen_w * 0.5);
        let cursor_y = sanitize_coord(cursor_y, screen_h * 0.5);
        let hand_len_frac = sanitize_hand_frac(hand_len_frac);

        self.check_screen_change(screen_w, screen_h);
        self.step_press(dt);

        let m_aspect = sanitize_aspect(metrics.aspect);
        let m_hand_top = sanitize_unit_metric(metrics.hand_top, 0.02);
        let m_wrist = sanitize_unit_metric(metrics.wrist, 0.32);
        let m_tip = sanitize_unit_metric(metrics.tip, m_hand_top);
        let m_tip_x = sanitize_unit_metric(metrics.tip_x, 0.5);
        let m_rod_x = sanitize_unit_metric(metrics.rod_x, 0.5);

        let hand_pts = hand_len_frac * screen_h * (1.0 - 0.06 * self.press_amount);
        let denom = (m_wrist - m_hand_top).max(0.01);
        let s = hand_pts / denom;
        let width_pts = (s * m_aspect).max(1.0);
        let hand_tip_pts = (m_wrist - m_tip).max(0.0) * s;
        let tip_off_x = (m_tip_x - m_rod_x) * width_pts;
        let min_rod_pts = MIN_ROD_FRAC * screen_h;
        let min_reach = (hand_tip_pts + min_rod_pts).hypot(tip_off_x);

        let (gx, gy, swing_lift) = if opposite_side_stick {
            // If transitioning smoothly from standard cartesian mode, seed polar coords from prev grip.
            if self.grip_angle.is_none() {
                if let Some(prev_gx) = self.grip_x.filter(|v| v.is_finite()) {
                    let prev_gy = screen_h + GRIP_DEPTH_FRAC * screen_h;
                    let seed_dx = prev_gx - cursor_x;
                    let seed_dy = prev_gy - cursor_y;
                    let seed_r = seed_dx.hypot(seed_dy);
                    if seed_r > 1e-3 {
                        self.grip_angle = Some(seed_dy.atan2(seed_dx));
                        self.grip_radius = Some(seed_r.max(min_reach));
                        self.grip_angle_vel = 0.0;
                    }
                }
            }
            // Clear standard cartesian tracking so is_settling reflects polar state cleanly.
            self.grip_x = None;
            self.grip_target = None;

            // Hysteresis prevents chattering when hovering near mid-screen.
            if !self.flipped && cursor_y > screen_h * FLIP_DOWN_THRESHOLD {
                self.flipped = true;
            } else if self.flipped && cursor_y < screen_h * FLIP_UP_THRESHOLD {
                self.flipped = false;
            }

            let (target_gx, target_gy) = if self.flipped {
                // Stick extends from the TOP edge across the screen down to the hand.
                let across_x = screen_w * 0.5
                    + (screen_w * 0.5 - cursor_x) * 0.55
                    + screen_w * 0.12;
                (
                    across_x.clamp(screen_w * 0.05, screen_w * 0.95),
                    -GRIP_DEPTH_FRAC * screen_h,
                )
            } else {
                (
                    (cursor_x + GRIP_LEAN_FRAC * screen_w)
                        .clamp(screen_w * 0.15, screen_w * 1.05),
                    screen_h + GRIP_DEPTH_FRAC * screen_h,
                )
            };

            let t_dx = target_gx - cursor_x;
            let t_dy = target_gy - cursor_y;
            let raw_dist = t_dx.hypot(t_dy);
            let target_angle = if raw_dist > 1e-4 {
                t_dy.atan2(t_dx)
            } else if self.flipped {
                -FRAC_PI_2
            } else {
                FRAC_PI_2
            };
            let target_radius = raw_dist.max(min_reach);

            let (angle, vel) = match self.grip_angle.filter(|v| v.is_finite()) {
                Some(prev_angle) => {
                    let prev_vel = if self.grip_angle_vel.is_finite() {
                        self.grip_angle_vel
                    } else {
                        0.0
                    };
                    let delta = wrap_pi(prev_angle - target_angle);
                    let exp = (-FLIP_SPRING_OMEGA * dt).exp();
                    let temp = (prev_vel + FLIP_SPRING_OMEGA * delta) * dt;
                    let mut next_vel = (prev_vel - FLIP_SPRING_OMEGA * temp) * exp;
                    let mut next_angle = wrap_pi(target_angle + (delta + temp) * exp);
                    if wrap_pi(next_angle - target_angle).abs() < 1e-4 && next_vel.abs() < 1e-3 {
                        next_angle = target_angle;
                        next_vel = 0.0;
                    }
                    (next_angle, next_vel)
                }
                None => (target_angle, 0.0),
            };
            self.grip_angle = Some(angle);
            self.grip_angle_vel = vel;
            self.grip_angle_target = Some(target_angle);

            let r_follow = 1.0 - (-LAMBDA_RADIUS * dt).exp();
            let mut radius = match self.grip_radius.filter(|v| v.is_finite()) {
                Some(prev_r) => (prev_r + (target_radius - prev_r) * r_follow).max(min_reach),
                None => target_radius,
            };
            if (target_radius - radius).abs() < 0.01 {
                radius = target_radius;
            }
            self.grip_radius = Some(radius);
            self.grip_radius_target = Some(target_radius);

            let (sin_a, cos_a) = angle.sin_cos();
            let gx = cursor_x + radius * cos_a;
            let gy = cursor_y + radius * sin_a;
            let swing_lift = (vel.abs() / FLIP_SPRING_OMEGA).min(1.0) * 0.35;
            (gx, gy, swing_lift)
        } else {
            // Seed standard grip_x from previous polar grip if user just turned off opposite-side stick.
            if self.grip_x.is_none() {
                if let (Some(ang), Some(rad)) = (
                    self.grip_angle.filter(|v| v.is_finite()),
                    self.grip_radius.filter(|v| v.is_finite()),
                ) {
                    let prev_gx = (cursor_x + rad * ang.cos())
                        .clamp(screen_w * 0.15, screen_w * 1.05);
                    self.grip_x = Some(prev_gx);
                }
            }
            // Reset polar state if user turned off the option.
            self.clear_polar_state();

            let target_x = (cursor_x + GRIP_LEAN_FRAC * screen_w)
                .clamp(screen_w * 0.15, screen_w * 1.05);
            let follow = 1.0 - (-LAMBDA_GRIP_X * dt).exp();
            let mut gx = match self.grip_x.filter(|v| v.is_finite()) {
                Some(prev) => prev + (target_x - prev) * follow,
                None => target_x,
            };
            if (target_x - gx).abs() < 0.01 {
                gx = target_x;
            }
            self.grip_x = Some(gx);
            self.grip_target = Some(target_x);

            // Guarantee reach >= min_reach even in the extreme bottom-right corner or with
            // oversized pointers by deepening the off-screen grip anchor below the bottom edge.
            let base_gy = screen_h + GRIP_DEPTH_FRAC * screen_h;
            let dx_cur = cursor_x - gx;
            let min_dy = (min_reach * min_reach - dx_cur * dx_cur).max(0.0).sqrt();
            let gy = base_gy.max(cursor_y + min_dy.max(1.0));
            (gx, gy, 0.0)
        };

        let dx = cursor_x - gx;
        let dy_up = gy - cursor_y;
        let reach = dx.hypot(dy_up);
        let aim_angle = if reach > 1e-4 {
            dy_up.atan2(dx)
        } else {
            FRAC_PI_2
        };

        let along = (reach * reach - tip_off_x * tip_off_x).max(0.0).sqrt();
        let rod_len = (along - hand_tip_pts).max(min_rod_pts);
        let tip_angle = (rod_len + hand_tip_pts).atan2(tip_off_x);
        let rotation = aim_angle - tip_angle;

        let lift = LIFT_FRAC * screen_h * (1.0 - 0.8 * self.press_amount) * (1.0 + swing_lift);
        // In screen space (y down), shadow falls right (+0.6 * lift) and down (+lift).
        let shadow_offset_x = lift * 0.6;
        let shadow_offset_y = lift;
        let shadow_radius = (lift * 0.35).max(1.0) + 5.0 * self.press_amount;
        let shadow_opacity = if show_shadow {
            0.26 + 0.02 * self.press_amount
        } else {
            0.0
        };

        HandPose {
            grip_x: gx,
            grip_y: gy,
            rotation,
            width: width_pts,
            rod_len,
            hand_len: hand_pts,
            anchor_x_frac: m_rod_x,
            shadow_offset_x,
            shadow_offset_y,
            shadow_radius,
            shadow_opacity,
            press_amount: self.press_amount,
        }
    }

    pub fn compute_laser_pose(
        &mut self,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        screen_h: f32,
        hand_len_frac: f32,
        dt_secs: f32,
    ) -> LaserPose {
        let screen_w = sanitize_dim(screen_w, 1440.0);
        let screen_h = sanitize_dim(screen_h, 900.0);
        let cursor_x = sanitize_coord(cursor_x, screen_w * 0.5);
        let cursor_y = sanitize_coord(cursor_y, screen_h * 0.5);
        let hand_len_frac = sanitize_hand_frac(hand_len_frac);

        let dt = sanitize_dt(dt_secs);
        self.check_screen_change(screen_w, screen_h);
        // Laser mode renders directly at `(cursor_x, cursor_y)` without a trailing arm grip.
        // Snap `grip_x` to target and clear polar state so moving the laser pointer never triggers
        // phantom 120 Hz settling frames after the cursor stops, while keeping `grip_x` warm if
        // the user switches back to a hand pointer.
        self.clear_polar_state();
        let target_x = (cursor_x + GRIP_LEAN_FRAC * screen_w)
            .clamp(screen_w * 0.15, screen_w * 1.05);
        self.grip_x = Some(target_x);
        self.grip_target = Some(target_x);
        self.step_press(dt);
        let press = self.press_amount;
        let r = (screen_h * 0.0038 * hand_len_frac / 0.13).max(4.0) * (1.0 + 0.2 * press);
        LaserPose {
            x: cursor_x,
            y: cursor_y,
            radius: r,
            core_radius: r * 0.45,
            glow_radius: r * (2.2 + 1.0 * press),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_metrics() -> HandMetrics {
        HandMetrics {
            aspect: 0.4,
            hand_top: 0.02,
            tip: 0.024,
            wrist: 0.32,
            rod_end: 0.90,
            tip_x: 0.46,
            rod_x: 0.50,
            hand_min_x: 0.1,
            hand_max_x: 0.9,
        }
    }

    fn assert_tip_on_cursor(pose: &HandPose, metrics: &HandMetrics, cx: f32, cy: f32) {
        let denom = metrics.wrist - metrics.hand_top;
        let s = pose.hand_len / denom;
        let tip_off_x = (metrics.tip_x - metrics.rod_x) * pose.width;
        let hand_tip_pts = (metrics.wrist - metrics.tip) * s;
        let (tx, ty) = pose.local_to_screen(tip_off_x, pose.rod_len + hand_tip_pts);
        assert!((tx - cx).abs() < 0.1, "tip x {tx} != cursor x {cx}");
        assert!((ty - cy).abs() < 0.1, "tip y {ty} != cursor y {cy}");
    }

    #[test]
    fn hand_tip_lands_on_cursor() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        let (cx, cy) = (720.0, 380.0);
        let pose = phys.compute_hand_pose(
            cx,
            cy,
            1440.0,
            900.0,
            0.13,
            true,
            false,
            &metrics,
            1.0 / 120.0,
        );
        assert_tip_on_cursor(&pose, &metrics, cx, cy);
    }

    #[test]
    fn opposite_side_stick_flips_to_top_when_pointing_down() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        let (cx, cy) = (1100.0, 780.0);
        let pose = phys.compute_hand_pose(
            cx,
            cy,
            1440.0,
            900.0,
            0.13,
            true,
            true,
            &metrics,
            1.0 / 120.0,
        );
        // Grip should be above the top edge so the stick reaches across the screen from the top.
        assert!(pose.grip_y < 0.0, "expected top grip_y < 0, got {}", pose.grip_y);
        assert!(pose.rod_len > 400.0, "expected long across-screen rod, got {}", pose.rod_len);
        assert_tip_on_cursor(&pose, &metrics, cx, cy);
    }

    #[test]
    fn opposite_side_stick_smooth_sweep_never_drops_tip() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        // Start in upper half (bottom grip), then move to lower half (top grip) and step 120Hz frames.
        let _ = phys.compute_hand_pose(400.0, 220.0, 1440.0, 900.0, 0.13, true, true, &metrics, 1.0 / 120.0);
        let (cx, cy) = (400.0, 760.0);
        let mut last_pose = None;
        for _ in 0..90 {
            let pose = phys.compute_hand_pose(
                cx,
                cy,
                1440.0,
                900.0,
                0.13,
                true,
                true,
                &metrics,
                1.0 / 120.0,
            );
            assert!(pose.rod_len >= MIN_ROD_FRAC * 900.0 - 0.01);
            assert_tip_on_cursor(&pose, &metrics, cx, cy);
            last_pose = Some(pose);
        }
        let final_pose = last_pose.unwrap();
        assert!(
            final_pose.grip_y < 0.0,
            "expected settled top grip_y < 0, got {}",
            final_pose.grip_y
        );
    }

    #[test]
    fn sanitizes_nan_inf_and_invalid_dimensions_without_panicking() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();

        let pose = phys.compute_hand_pose(
            f32::NAN,
            f32::INFINITY,
            -100.0,
            0.0,
            f32::NAN,
            true,
            true,
            &metrics,
            f32::NAN,
        );
        assert!(pose.grip_x.is_finite());
        assert!(pose.grip_y.is_finite());
        assert!(pose.rotation.is_finite());
        assert!(pose.rod_len.is_finite() && pose.rod_len > 0.0);
        assert!(pose.width.is_finite() && pose.width > 0.0);

        // Subsequent valid frame must recover cleanly with zero NaN contamination.
        let valid = phys.compute_hand_pose(
            600.0,
            400.0,
            1440.0,
            900.0,
            0.13,
            true,
            false,
            &metrics,
            f32::INFINITY,
        );
        assert!(valid.rotation.is_finite());
        assert_tip_on_cursor(&valid, &metrics, 600.0, 400.0);

        let laser = phys.compute_laser_pose(f32::NAN, f32::NEG_INFINITY, 0.0, -50.0, f32::NAN, -1.0);
        assert!(laser.x.is_finite() && laser.y.is_finite() && laser.radius.is_finite());
    }

    #[test]
    fn bottom_right_corner_and_oversized_hand_keep_tip_on_cursor() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        // Extreme bottom-right corner with default size AND oversized hand_len_frac.
        for &(cx, cy, frac) in &[
            (1440.0, 895.0, 0.13),
            (1440.0, 900.0, 0.28),
            (1440.0, 1008.0, 0.18), // right on nominal grip_y!
        ] {
            let pose = phys.compute_hand_pose(
                cx,
                cy,
                1440.0,
                900.0,
                frac,
                true,
                false,
                &metrics,
                1.0 / 120.0,
            );
            assert!(pose.rotation.is_finite());
            assert_tip_on_cursor(&pose, &metrics, cx, cy);
        }
    }

    #[test]
    fn screen_switch_snaps_grip_without_whip_and_preserves_hold() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        phys.press();
        let _ = phys.compute_hand_pose(
            2400.0,
            1200.0,
            2560.0,
            1440.0,
            0.13,
            true,
            false,
            &metrics,
            1.0 / 120.0,
        );
        // Move to a smaller secondary display at the left edge.
        let pose = phys.compute_hand_pose(
            40.0,
            300.0,
            1440.0,
            900.0,
            0.13,
            true,
            false,
            &metrics,
            1.0 / 120.0,
        );
        // Grip should snap directly to the new screen's target instead of whipping from x≈2600.
        let expected_target = (40.0 + GRIP_LEAN_FRAC * 1440.0).clamp(1440.0 * 0.15, 1440.0 * 1.05);
        assert!(
            (pose.grip_x - expected_target).abs() < 0.5,
            "expected snapped grip_x ~{expected_target}, got {}",
            pose.grip_x
        );
        assert!(phys.held);
        assert!((pose.press_amount - 1.0).abs() < 1e-4);
        assert_tip_on_cursor(&pose, &metrics, 40.0, 300.0);
    }

    #[test]
    fn settling_stops_when_held_stationary_and_when_switching_to_laser() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        phys.press();
        let _ = phys.compute_hand_pose(
            500.0,
            400.0,
            1440.0,
            900.0,
            0.13,
            true,
            false,
            &metrics,
            1.0 / 120.0,
        );
        // Held at target position: not settling.
        assert!(!phys.is_settling());
        phys.release();
        // Now decaying press_amount -> settling.
        assert!(phys.is_settling());
        for _ in 0..120 {
            let _ = phys.compute_hand_pose(
                500.0,
                400.0,
                1440.0,
                900.0,
                0.13,
                true,
                false,
                &metrics,
                1.0 / 60.0,
            );
        }
        assert!(!phys.is_settling());

        // Start an opposite-side flip mid-sweep, then switch to laser: polar state must clear.
        let _ = phys.compute_hand_pose(400.0, 200.0, 1440.0, 900.0, 0.13, true, true, &metrics, 1.0 / 120.0);
        let _ = phys.compute_hand_pose(400.0, 800.0, 1440.0, 900.0, 0.13, true, true, &metrics, 1.0 / 120.0);
        assert!(phys.is_settling());
        let _ = phys.compute_laser_pose(400.0, 800.0, 1440.0, 900.0, 0.13, 1.0 / 120.0);
        assert!(!phys.is_settling());
    }

    #[test]
    fn frame_rate_invariance_across_60_120_240_hz_standard_and_opposite_side() {
        let metrics = test_metrics();
        let rates = [60usize, 120usize, 240usize];

        // 1. Standard mode: horizontal grip follow + press release decay over 0.5s.
        let mut standard_final = Vec::new();
        for hz in rates {
            let mut phys = ArmPhysics::new();
            let dt = 1.0 / hz as f32;
            // Initialize at left side and press, then jump right and release.
            phys.press();
            let _ = phys.compute_hand_pose(200.0, 400.0, 1440.0, 900.0, 0.13, true, false, &metrics, dt);
            phys.release();
            let mut pose = None;
            let steps = hz / 2; // 0.5 seconds
            for _ in 0..steps {
                pose = Some(phys.compute_hand_pose(
                    1100.0, 400.0, 1440.0, 900.0, 0.13, true, false, &metrics, dt,
                ));
            }
            standard_final.push(pose.unwrap());
        }
        for p in &standard_final[1..] {
            assert!(
                (p.grip_x - standard_final[0].grip_x).abs() < 0.05,
                "standard grip_x diverged across Hz: {} vs {}",
                p.grip_x,
                standard_final[0].grip_x
            );
            assert!(
                (p.press_amount - standard_final[0].press_amount).abs() < 1e-4,
                "press_amount diverged across Hz: {} vs {}",
                p.press_amount,
                standard_final[0].press_amount
            );
            assert!((p.rotation - standard_final[0].rotation).abs() < 1e-3);
        }

        // 2. Opposite-side stick flip sweep (angular critically-damped spring + radius follow) over 0.5s.
        let mut polar_final = Vec::new();
        for hz in rates {
            let mut phys = ArmPhysics::new();
            let dt = 1.0 / hz as f32;
            let _ = phys.compute_hand_pose(400.0, 200.0, 1440.0, 900.0, 0.13, true, true, &metrics, dt);
            let mut pose = None;
            let steps = hz / 2; // 0.5 seconds
            for _ in 0..steps {
                pose = Some(phys.compute_hand_pose(
                    400.0, 760.0, 1440.0, 900.0, 0.13, true, true, &metrics, dt,
                ));
            }
            polar_final.push(pose.unwrap());
        }
        for p in &polar_final[1..] {
            assert!(
                (p.grip_x - polar_final[0].grip_x).abs() < 0.5,
                "polar grip_x diverged across Hz: {} vs {}",
                p.grip_x,
                polar_final[0].grip_x
            );
            assert!(
                (p.grip_y - polar_final[0].grip_y).abs() < 0.5,
                "polar grip_y diverged across Hz: {} vs {}",
                p.grip_y,
                polar_final[0].grip_y
            );
            assert!(
                (p.rotation - polar_final[0].rotation).abs() < 0.002,
                "polar rotation diverged across Hz: {} vs {}",
                p.rotation,
                polar_final[0].rotation
            );
        }
    }

    #[test]
    fn monitor_switch_preserves_opposite_side_flip_in_hysteresis_band() {
        let metrics = test_metrics();
        let mut phys = ArmPhysics::new();
        // Start flipped on large monitor (bottom area).
        let _ = phys.compute_hand_pose(2000.0, 1200.0, 2560.0, 1440.0, 0.13, true, true, &metrics, 1.0 / 120.0);
        // Move to smaller monitor right inside hysteresis band (y = 450 / 900 = 0.50).
        let pose = phys.compute_hand_pose(300.0, 450.0, 1440.0, 900.0, 0.13, true, true, &metrics, 1.0 / 120.0);
        assert!(pose.grip_y < 0.0, "expected preserved top-edge flip inside hysteresis band");
        assert_tip_on_cursor(&pose, &metrics, 300.0, 450.0);
    }

    #[test]
    fn laser_movement_does_not_trigger_phantom_grip_settling() {
        let mut phys = ArmPhysics::new();
        let _ = phys.compute_laser_pose(200.0, 300.0, 1440.0, 900.0, 0.13, 1.0 / 120.0);
        assert!(!phys.is_settling());

        // Jump laser across the screen without clicking -> immediately settled (no invisible grip chase).
        let _ = phys.compute_laser_pose(1200.0, 600.0, 1440.0, 900.0, 0.13, 1.0 / 120.0);
        assert!(!phys.is_settling());

        // Click pulse still settles smoothly via press_amount decay.
        phys.press();
        phys.release();
        let _ = phys.compute_laser_pose(1200.0, 600.0, 1440.0, 900.0, 0.13, 1.0 / 120.0);
        assert!(phys.is_settling());
    }

    #[test]
    fn malformed_hand_metrics_produce_finite_pose() {
        let bad_metrics = HandMetrics {
            aspect: f32::NAN,
            hand_top: f32::INFINITY,
            tip: f32::NEG_INFINITY,
            wrist: f32::NAN,
            rod_end: f32::NAN,
            tip_x: f32::NAN,
            rod_x: f32::INFINITY,
            hand_min_x: 0.0,
            hand_max_x: 1.0,
        };
        let mut phys = ArmPhysics::new();
        let pose = phys.compute_hand_pose(
            500.0,
            400.0,
            1440.0,
            900.0,
            0.13,
            true,
            false,
            &bad_metrics,
            1.0 / 120.0,
        );
        assert!(pose.grip_x.is_finite());
        assert!(pose.grip_y.is_finite());
        assert!(pose.rotation.is_finite());
        assert!(pose.width.is_finite() && pose.width > 0.0);
        assert!(pose.rod_len.is_finite() && pose.rod_len > 0.0);
        assert!(pose.hand_len.is_finite() && pose.hand_len > 0.0);
        assert!(pose.anchor_x_frac.is_finite());
    }
}
