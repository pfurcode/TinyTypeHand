use crate::platform::{Rect, ScreenInfo};
use serde::Deserialize;
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Once;
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
const MAX_HYPR_RESPONSE_BYTES: u64 = 256 * 1024;

static RUNTIME_RULES_INSTALLED: Once = Once::new();

pub fn is_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

#[cfg(unix)]
fn socket_path() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    if sig.is_empty() || sig.contains('/') || sig.contains('\\') || sig.contains("..") {
        return None;
    }
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        if !runtime.is_empty() {
            let p = PathBuf::from(runtime)
                .join("hypr")
                .join(&sig)
                .join(".socket.sock");
            if p.exists() {
                return Some(p);
            }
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
    stream
        .take(MAX_HYPR_RESPONSE_BYTES)
        .read_to_string(&mut buf)
        .ok()?;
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
struct HyprVersion {
    #[serde(default)]
    version: String,
    #[serde(default)]
    tag: String,
}

fn parse_major_minor(s: &str) -> Option<(u32, u32)> {
    let trimmed = s.trim().trim_start_matches(['v', 'V']);
    let mut parts = trimmed.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor_raw = parts.next()?;
    let minor_digits: String = minor_raw
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let minor: u32 = minor_digits.parse().ok()?;
    Some((major, minor))
}

pub fn parse_hyprland_version(raw: &str) -> Option<(u32, u32)> {
    let info: HyprVersion = serde_json::from_str(raw.trim()).ok()?;
    parse_major_minor(&info.version).or_else(|| parse_major_minor(&info.tag))
}

/// Builds the Hyprland IPC `keyword` commands that override tiling, borders,
/// titlebars/decorations, shadows, blur, animations, and initial focus for
/// TinyTypeHand's windows — without requiring manual `hyprland.conf` edits.
///
/// Hyprland >= 0.53 uses the unified `windowrule` syntax (`<effect>, match:class ^(...)$`);
/// older Hyprland versions use `windowrulev2` (`<effect>, class:^(...)$`).
pub fn runtime_window_rule_commands(v053_or_newer: bool) -> Vec<String> {
    let mut cmds = Vec::new();
    let mut push_rules = |class: &str, effects: &[&str]| {
        for effect in effects {
            if v053_or_newer {
                cmds.push(format!(
                    "keyword windowrule {effect}, match:class ^({class})$"
                ));
            } else {
                cmds.push(format!(
                    "keyword windowrulev2 {effect}, class:^({class})$"
                ));
            }
        }
    };

    if v053_or_newer {
        push_rules(
            "tinytypehand-overlay",
            &[
                "float on",
                "pin on",
                "decorate off",
                "border_size 0",
                "rounding 0",
                "no_shadow on",
                "no_blur on",
                "no_anim on",
                "no_dim on",
                "opacity 1.0 override 1.0 override",
                "size 100% 100%",
                "move 0 0",
                "suppress_event maximize fullscreen",
            ],
        );
        push_rules(
            "tinytypehand-toolbar",
            &[
                "float on",
                "pin on",
                "decorate off",
                "border_size 0",
                "rounding 0",
                "no_shadow on",
                "no_blur on",
                "no_anim on",
                "no_dim on",
                "no_initial_focus on",
                "opacity 1.0 override 1.0 override",
            ],
        );
        push_rules(
            "tinytypehand-settings",
            &["float on", "center on", "size 820 580"],
        );
    } else {
        push_rules(
            "tinytypehand-overlay",
            &[
                "float",
                "pin",
                "noborder",
                "rounding 0",
                "noshadow",
                "noblur",
                "noanim",
                "nodim",
                "decorate 0",
                "opacity 1.0 override 1.0 override",
                "size 100% 100%",
                "move 0 0",
                "suppressevent maximize fullscreen",
            ],
        );
        push_rules(
            "tinytypehand-toolbar",
            &[
                "float",
                "pin",
                "noborder",
                "rounding 0",
                "noshadow",
                "noblur",
                "noanim",
                "nodim",
                "decorate 0",
                "noinitialfocus",
                "opacity 1.0 override 1.0 override",
            ],
        );
        push_rules("tinytypehand-settings", &["float", "center", "size 820 580"]);
    }

    cmds
}

fn detect_v053_rule_syntax() -> bool {
    if let Some(raw) = request("j/version") {
        if let Some((major, minor)) = parse_hyprland_version(&raw) {
            return major > 0 || minor >= 53;
        }
    }
    // Fallback probe if `j/version` was unavailable: test a benign v0.53 rule.
    request("keyword windowrule float on, match:class ^(tinytypehand-overlay)$")
        .is_some_and(|r| r.trim().eq_ignore_ascii_case("ok"))
}

/// Injects runtime window rules into the active Hyprland instance before TinyTypeHand
/// maps its overlay, toolbar, and settings windows so they float borderless and
/// un-tiled even when `hypr/tinytypehand.conf` has not been sourced in `hyprland.conf`.
pub fn install_runtime_window_rules() {
    if !is_hyprland() {
        return;
    }
    RUNTIME_RULES_INSTALLED.call_once(|| {
        let v053 = detect_v053_rule_syntax();
        let cmds = runtime_window_rule_commands(v053);
        let mut applied = 0usize;
        for cmd in &cmds {
            match request(cmd) {
                Some(resp) if resp.trim().eq_ignore_ascii_case("ok") => {
                    applied += 1;
                }
                Some(resp) => {
                    log::debug!("Hyprland rule '{cmd}' returned: {}", resp.trim());
                }
                None => {}
            }
        }
        log::info!(
            "Applied {applied}/{} Hyprland runtime window rules (syntax={})",
            cmds.len(),
            if v053 { "windowrule v0.53+" } else { "windowrulev2" }
        );
    });
}

#[derive(Debug, Deserialize)]
struct CursorPos {
    x: f64,
    y: f64,
}

pub fn parse_cursor_pos(raw: &str) -> Option<(f64, f64)> {
    let pos: CursorPos = serde_json::from_str(raw.trim()).ok()?;
    if !pos.x.is_finite() || !pos.y.is_finite() {
        return None;
    }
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
    #[serde(default = "default_scale")]
    scale: f64,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    focused: bool,
    #[serde(default)]
    disabled: bool,
}

fn default_scale() -> f64 {
    1.0
}

impl HyprMonitor {
    fn is_valid(&self) -> bool {
        !self.disabled
            && self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.0
            && self.height > 0.0
    }

    fn to_screen_info(&self) -> ScreenInfo {
        let scale = if self.scale.is_finite() && self.scale > 0.1 {
            self.scale
        } else {
            1.0
        };
        // Transforms 1, 3, 5, 7 are 90°/270° rotations (normal & flipped) where width & height swap.
        let (pw, ph) = if matches!(self.transform % 8, 1 | 3 | 5 | 7) {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        ScreenInfo {
            frame: Rect::new(
                self.x,
                self.y,
                (pw / scale).round().max(1.0),
                (ph / scale).round().max(1.0),
            ),
            scale_factor: scale,
        }
    }
}

pub fn parse_active_screen(raw: &str, cx: f64, cy: f64) -> Option<ScreenInfo> {
    let monitors: Vec<HyprMonitor> = serde_json::from_str(raw.trim()).ok()?;
    let active: Vec<&HyprMonitor> = monitors.iter().filter(|m| m.is_valid()).collect();
    if active.is_empty() {
        return None;
    }
    if let Some(m) = active
        .iter()
        .find(|m| m.to_screen_info().frame.contains(cx, cy))
    {
        return Some(m.to_screen_info());
    }
    active
        .iter()
        .find(|m| m.focused)
        .or_else(|| active.first())
        .map(|m| m.to_screen_info())
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> Option<ScreenInfo> {
    let raw = request("j/monitors")?;
    parse_active_screen(&raw, cx, cy)
}

pub fn place_window(class: &str, x: f64, y: f64, w: Option<f64>, h: Option<f64>) {
    if class.is_empty() || !x.is_finite() || !y.is_finite() {
        return;
    }
    let sel = format!("class:^({class})$");
    // Explicitly ensure floating (idempotent) so `resizewindowpixel` & `movewindowpixel`
    // still take effect even if the user ran `hyprctl reload` mid-session.
    dispatch(&format!("setfloating {sel}"));
    if let (Some(w), Some(h)) = (w, h) {
        if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
            dispatch(&format!(
                "resizewindowpixel exact {} {},{sel}",
                w.round() as i32,
                h.round() as i32
            ));
        }
    }
    dispatch(&format!(
        "movewindowpixel exact {} {},{sel}",
        x.round() as i32,
        y.round() as i32
    ));
}

pub fn raise_window(class: &str) {
    if !class.is_empty() {
        dispatch(&format!("alterzorder top,class:^({class})$"));
    }
}

pub fn focus_window(class: &str) {
    if !class.is_empty() {
        dispatch(&format!("focuswindow class:^({class})$"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hyprland_cursor_pos_json() {
        let json = r#"{"x": 1920, "y": 540}"#;
        assert_eq!(parse_cursor_pos(json), Some((1920.0, 540.0)));
        assert_eq!(parse_cursor_pos(r#"{"x": -320.5, "y": 100}"#), Some((-320.5, 100.0)));
        // Malformed / incomplete JSON returns None cleanly
        assert_eq!(parse_cursor_pos(""), None);
        assert_eq!(parse_cursor_pos("not json"), None);
        assert_eq!(parse_cursor_pos(r#"{"x": "bad", "y": 10}"#), None);
        assert_eq!(parse_cursor_pos(r#"{"x": 10}"#), None);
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

        // Cursor outside all monitors falls back to focused monitor
        let s3 = parse_active_screen(json, -500.0, -500.0).unwrap();
        assert_eq!(s3, s1);
    }

    #[test]
    fn parse_hyprland_monitors_handles_disabled_fractional_and_malformed() {
        // Malformed & empty inputs
        assert_eq!(parse_active_screen("", 0.0, 0.0), None);
        assert_eq!(parse_active_screen("{not an array}", 0.0, 0.0), None);
        assert_eq!(parse_active_screen("[]", 0.0, 0.0), None);

        // Disabled & zero-dimension monitors are skipped; fractional scale & zero scale handled
        let json = r#"[
            {"x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "disabled": true, "focused": true},
            {"x": 0, "y": 0, "width": 0, "height": 0, "scale": 1.0},
            {"x": 1920, "y": 0, "width": 2560, "height": 1600, "scale": 1.25, "transform": 3, "focused": false},
            {"x": 0, "y": 1080, "width": 1920, "height": 1080, "scale": 0.0, "transform": 2, "focused": false}
        ]"#;
        // Transform 3 swaps 2560x1600 -> 1600x2560, divided by 1.25 -> 1280x2048
        let rotated = parse_active_screen(json, 2000.0, 500.0).unwrap();
        assert_eq!(rotated.frame, Rect::new(1920.0, 0.0, 1280.0, 2048.0));
        assert!((rotated.scale_factor - 1.25).abs() < 1e-6);

        // Zero scale falls back to 1.0; transform 2 preserves landscape 1920x1080
        let landscape = parse_active_screen(json, 100.0, 1200.0).unwrap();
        assert_eq!(landscape.frame, Rect::new(0.0, 1080.0, 1920.0, 1080.0));
        assert!((landscape.scale_factor - 1.0).abs() < 1e-6);

        // All-disabled array returns None
        let all_disabled = r#"[{"x":0,"y":0,"width":1920,"height":1080,"scale":1.0,"disabled":true}]"#;
        assert_eq!(parse_active_screen(all_disabled, 10.0, 10.0), None);
    }

    #[test]
    fn parse_hyprland_version_supports_version_and_tag() {
        assert_eq!(
            parse_hyprland_version(r#"{"version": "0.53.1", "tag": "v0.53.1"}"#),
            Some((0, 53))
        );
        assert_eq!(
            parse_hyprland_version(r#"{"version": "0.56.0", "tag": "v0.56.0-147-g62b40e1d0"}"#),
            Some((0, 56))
        );
        assert_eq!(
            parse_hyprland_version(r#"{"version": "", "tag": "v0.49.0-dirty"}"#),
            Some((0, 49))
        );
        assert_eq!(parse_hyprland_version("not json"), None);
    }

    #[test]
    fn runtime_window_rules_cover_overlay_toolbar_and_settings_for_both_syntaxes() {
        let modern = runtime_window_rule_commands(true);
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule float on, match:class ^(tinytypehand-toolbar)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule decorate off, match:class ^(tinytypehand-toolbar)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule border_size 0, match:class ^(tinytypehand-overlay)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule float on, match:class ^(tinytypehand-settings)$"));

        let legacy = runtime_window_rule_commands(false);
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 float, class:^(tinytypehand-toolbar)$"));
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 noborder, class:^(tinytypehand-overlay)$"));
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 decorate 0, class:^(tinytypehand-toolbar)$"));
    }
}
