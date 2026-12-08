use crate::pointer_style::HandMetrics;

const MIN_ROD_FRAC: f32 = 0.05;
const GRIP_LEAN_FRAC: f32 = 0.30;
const GRIP_DEPTH_FRAC: f32 = 0.12;
const GRIP_FOLLOW: f32 = 0.08;
const LIFT_FRAC: f32 = 0.06;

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
    grip_x: Option<f32>,
    grip_target: Option<f32>,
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
            self.press_amount = self.press_amount.max(0.62);
        }
    }

    pub fn release(&mut self) {
        self.held = false;
    }

    pub fn reset(&mut self) {
        self.held = false;
        self.press_amount = 0.0;
        self.grip_x = None;
        self.grip_target = None;
    }

    pub fn is_settling(&self) -> bool {
        if self.press_amount > 0.002 {
            return true;
        }
        if let (Some(gx), Some(target)) = (self.grip_x, self.grip_target) {
            return (target - gx).abs() > 0.5;
        }
        false
    }

    /// Advances smooth grip follow and press decay for one frame (normalized to 120Hz or dt).
    pub fn step_state(&mut self, cursor_x: f32, screen_w: f32, dt_secs: f32) -> f32 {
        let target_x = (cursor_x + GRIP_LEAN_FRAC * screen_w)
            .clamp(screen_w * 0.15, screen_w * 1.05);
        // Scale per-frame exponential smoothing to match TinyHand's 120Hz reference rate.
        let frames = (dt_secs * 120.0).clamp(0.1, 4.0);
        let follow = 1.0 - (1.0 - GRIP_FOLLOW).powf(frames);
        let gx = match self.grip_x {
            Some(prev) => prev + (target_x - prev) * follow,
            None => target_x,
        };
        self.grip_x = Some(gx);
        self.grip_target = Some(target_x);

        if !self.held {
            let decay = 1.0 - (1.0 - 0.18_f32).powf(frames);
            self.press_amount += (0.0 - self.press_amount) * decay;
            if self.press_amount < 0.0005 {
                self.press_amount = 0.0;
            }
        }
        gx
    }

    pub fn compute_hand_pose(
        &mut self,
        cursor_x: f32,
        cursor_y: f32,
        screen_w: f32,
        screen_h: f32,
        hand_len_frac: f32,
        show_shadow: bool,
        metrics: &HandMetrics,
        dt_secs: f32,
    ) -> HandPose {
        let gx = self.step_state(cursor_x, screen_w, dt_secs);
        let grip_y_top = screen_h + GRIP_DEPTH_FRAC * screen_h;

        let dx = cursor_x - gx;
        let dy_up = grip_y_top - cursor_y;
        let reach = dx.hypot(dy_up);
        let aim_angle = dy_up.atan2(dx);

        let hand_pts = hand_len_frac * screen_h * (1.0 - 0.06 * self.press_amount);
        let denom = (metrics.wrist - metrics.hand_top).max(0.01);
        let s = hand_pts / denom;
        let width_pts = s * metrics.aspect;
        let hand_tip_pts = (metrics.wrist - metrics.tip) * s;
        let tip_off_x = (metrics.tip_x - metrics.rod_x) * width_pts;

        let along = (reach * reach - tip_off_x * tip_off_x).max(0.0).sqrt();
        let rod_len = (along - hand_tip_pts).max(MIN_ROD_FRAC * screen_h);
        let tip_angle = (rod_len + hand_tip_pts).atan2(tip_off_x);
        let rotation = aim_angle - tip_angle;

        let lift = LIFT_FRAC * screen_h * (1.0 - 0.8 * self.press_amount);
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
            grip_y: grip_y_top,
            rotation,
            width: width_pts,
            rod_len,
            hand_len: hand_pts,
            anchor_x_frac: metrics.rod_x,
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
        self.step_state(cursor_x, screen_w, dt_secs);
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

    #[test]
    fn hand_tip_lands_on_cursor() {
        let metrics = HandMetrics {
            aspect: 0.4,
            hand_top: 0.02,
            tip: 0.024,
            wrist: 0.32,
            rod_end: 0.90,
            tip_x: 0.46,
            rod_x: 0.50,
            hand_min_x: 0.1,
            hand_max_x: 0.9,
        };
        let mut phys = ArmPhysics::new();
        let (cx, cy) = (720.0, 380.0);
        let pose = phys.compute_hand_pose(cx, cy, 1440.0, 900.0, 0.13, true, &metrics, 1.0 / 120.0);

        let denom = metrics.wrist - metrics.hand_top;
        let s = pose.hand_len / denom;
        let tip_off_x = (metrics.tip_x - metrics.rod_x) * pose.width;
        let hand_tip_pts = (metrics.wrist - metrics.tip) * s;
        let (tx, ty) = pose.local_to_screen(tip_off_x, pose.rod_len + hand_tip_pts);

        assert!((tx - cx).abs() < 0.1, "tip x {tx} != cursor x {cx}");
        assert!((ty - cy).abs() < 0.1, "tip y {ty} != cursor y {cy}");
    }
}
