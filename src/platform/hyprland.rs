use crate::platform::{Rect, ScreenInfo};
use serde::Deserialize;
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;

pub fn is_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

#[cfg(unix)]
fn socket_path() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(runtime)
            .join("hypr")
            .join(&sig)
            .join(".socket.sock");
        if p.exists() {
            return Some(p);
        }
    }
    let fallback = PathBuf::from("/tmp/hypr").join(sig).join(".socket.sock");
    fallback.exists().then_some(fallback)
}

#[cfg(unix)]
pub fn request(cmd: &str) -> Option<String> {
    let path = socket_path()?;
    let mut stream = UnixStream::connect(path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(50)));
    stream.write_all(cmd.as_bytes()).ok()?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf).ok()?;
    Some(buf)
}

#[cfg(not(unix))]
pub fn request(_cmd: &str) -> Option<String> {
    None
}

pub fn dispatch(args: &str) {
    let _ = request(&format!("dispatch {args}"));
}

#[derive(Debug, Deserialize)]
struct CursorPos {
    x: f64,
    y: f64,
}

pub fn parse_cursor_pos(raw: &str) -> Option<(f64, f64)> {
    let pos: CursorPos = serde_json::from_str(raw).ok()?;
    Some((pos.x, pos.y))
}

pub fn cursor_position() -> Option<(f64, f64)> {
    let raw = request("j/cursorpos")?;
    parse_cursor_pos(&raw)
}

#[derive(Debug, Deserialize)]
struct HyprMonitor {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    focused: bool,
}

impl HyprMonitor {
    fn to_screen_info(&self) -> ScreenInfo {
        let scale = if self.scale > 0.1 { self.scale } else { 1.0 };
        // Transforms 1, 3, 5, 7 are 90°/270° rotations where width & height swap.
        let (pw, ph) = if matches!(self.transform, 1 | 3 | 5 | 7) {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        ScreenInfo {
            frame: Rect::new(self.x, self.y, (pw / scale).round(), (ph / scale).round()),
            scale_factor: scale,
        }
    }
}

pub fn parse_active_screen(raw: &str, cx: f64, cy: f64) -> Option<ScreenInfo> {
    let monitors: Vec<HyprMonitor> = serde_json::from_str(raw).ok()?;
    if let Some(m) = monitors
        .iter()
        .find(|m| m.to_screen_info().frame.contains(cx, cy))
    {
        return Some(m.to_screen_info());
    }
    monitors
        .iter()
        .find(|m| m.focused)
        .or_else(|| monitors.first())
        .map(HyprMonitor::to_screen_info)
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> Option<ScreenInfo> {
    let raw = request("j/monitors")?;
    parse_active_screen(&raw, cx, cy)
}

pub fn place_window(class: &str, x: f64, y: f64, w: Option<f64>, h: Option<f64>) {
    let sel = format!("class:^({class})$");
    if let (Some(w), Some(h)) = (w, h) {
        dispatch(&format!(
            "resizewindowpixel exact {} {},{sel}",
            w.round() as i32,
            h.round() as i32
        ));
    }
    dispatch(&format!(
        "movewindowpixel exact {} {},{sel}",
        x.round() as i32,
        y.round() as i32
    ));
}

pub fn raise_window(class: &str) {
    dispatch(&format!("alterzorder top,class:^({class})$"));
}

pub fn focus_window(class: &str) {
    dispatch(&format!("focuswindow class:^({class})$"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hyprland_cursor_pos_json() {
        let json = r#"{"x": 1920, "y": 540}"#;
        assert_eq!(parse_cursor_pos(json), Some((1920.0, 540.0)));
    }

    #[test]
    fn parse_hyprland_monitors_with_scale_and_rotation() {
        let json = r#"[
            {"x": 0, "y": 0, "width": 3840, "height": 2160, "scale": 2.0, "transform": 0, "focused": true},
            {"x": 1920, "y": 0, "width": 2560, "height": 1440, "scale": 1.0, "transform": 1, "focused": false}
        ]"#;
        // Cursor on primary 4K@2x monitor -> logical 1920x1080
        let s1 = parse_active_screen(json, 500.0, 400.0).unwrap();
        assert_eq!(s1.frame, Rect::new(0.0, 0.0, 1920.0, 1080.0));
        assert!((s1.scale_factor - 2.0).abs() < 1e-6);

        // Cursor on portrait-rotated secondary monitor -> 1440x2560
        let s2 = parse_active_screen(json, 2200.0, 1800.0).unwrap();
        assert_eq!(s2.frame, Rect::new(1920.0, 0.0, 1440.0, 2560.0));
        assert!((s2.scale_factor - 1.0).abs() < 1e-6);
    }
}
