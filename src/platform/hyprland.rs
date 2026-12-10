use crate::platform::{Rect, ScreenInfo};
use serde::Deserialize;
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[cfg(unix)]
const MAX_HYPR_RESPONSE_BYTES: u64 = 256 * 1024;
const MONITOR_CACHE_TTL: Duration = Duration::from_millis(500);
const RESERVED_CHECK_CACHE_TTL: Duration = Duration::from_secs(1);
const RELOAD_REINSTALL_COOLDOWN: Duration = Duration::from_secs(2);

type MonitorCache = Mutex<Option<(Instant, Vec<CachedMonitor>)>>;

static RUNTIME_RULES_INSTALLED: AtomicBool = AtomicBool::new(false);
static RULES_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LAST_RELOAD_REINSTALL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
static RULE_SYNTAX: OnceLock<RuleSyntax> = OnceLock::new();
static MONITOR_CACHE: OnceLock<MonitorCache> = OnceLock::new();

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

/// Which window-rule syntax the running Hyprland accepts over IPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleSyntax {
    /// Hyprland with Lua config (0.55+): `keyword` is gone, rules go through
    /// `eval hl.window_rule({ ... })`.
    Lua,
    /// Hyprland 0.53/0.54 hyprlang: `keyword windowrule <effect>, match:class ^(...)$`.
    WindowRule,
    /// Older Hyprland: `keyword windowrulev2 <effect>, class:^(...)$`.
    WindowRuleV2,
}

impl RuleSyntax {
    fn label(self) -> &'static str {
        match self {
            RuleSyntax::Lua => "lua hl.window_rule",
            RuleSyntax::WindowRule => "windowrule v0.53+",
            RuleSyntax::WindowRuleV2 => "windowrulev2",
        }
    }
}

const OVERLAY_CLASS: &str = "tappy-overlay";
const TOOLBAR_CLASS: &str = "tappy-toolbar";
const SETTINGS_CLASS: &str = "tappy-settings";

/// Lua `hl.window_rule` fields per class, as `(field, lua literal)` pairs.
fn lua_rule_fields(class: &str) -> &'static [(&'static str, &'static str)] {
    match class {
        OVERLAY_CLASS => &[
            ("float", "true"),
            ("pin", "true"),
            ("decorate", "false"),
            ("border_size", "0"),
            ("rounding", "0"),
            ("no_shadow", "true"),
            ("no_blur", "true"),
            ("no_anim", "true"),
            ("no_dim", "true"),
            ("opacity", "\"1.0 override 1.0 override\""),
            ("size", "\"100% 100%\""),
            ("move", "\"0 0\""),
            ("suppress_event", "\"maximize fullscreen\""),
        ],
        TOOLBAR_CLASS => &[
            ("float", "true"),
            ("pin", "true"),
            ("decorate", "false"),
            ("border_size", "0"),
            ("rounding", "0"),
            ("no_shadow", "true"),
            ("no_blur", "true"),
            ("no_anim", "true"),
            ("no_dim", "true"),
            ("no_initial_focus", "true"),
            ("move", "\"(monitor_w-window_w)*0.5 monitor_h-window_h-24\""),
            ("opacity", "\"1.0 override 1.0 override\""),
        ],
        SETTINGS_CLASS => &[
            ("float", "true"),
            ("center", "true"),
            ("size", "\"820 580\""),
        ],
        _ => &[],
    }
}

fn lua_window_rule_command(class: &str) -> String {
    let mut fields = vec![
        format!("name = \"{class}\""),
        format!("match = {{ class = \"^({class})$\" }}"),
    ];
    fields.extend(
        lua_rule_fields(class)
            .iter()
            .map(|(key, value)| format!("{key} = {value}")),
    );
    format!("eval hl.window_rule({{ {} }})", fields.join(", "))
}

/// Builds the Hyprland IPC commands that override tiling, borders,
/// titlebars/decorations, shadows, blur, animations, and initial focus for
/// Tappy's windows — without requiring manual `hyprland.conf` edits.
///
/// Lua-config Hyprland gets one `eval hl.window_rule({...})` per window class;
/// hyprlang versions get one `keyword` command per effect.
pub fn runtime_window_rule_commands(syntax: RuleSyntax) -> Vec<String> {
    if syntax == RuleSyntax::Lua {
        return [OVERLAY_CLASS, TOOLBAR_CLASS, SETTINGS_CLASS]
            .iter()
            .map(|class| lua_window_rule_command(class))
            .collect();
    }

    let v053_or_newer = syntax == RuleSyntax::WindowRule;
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
            "tappy-overlay",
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
            "tappy-toolbar",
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
            "tappy-settings",
            &["float on", "center on", "size 820 580"],
        );
    } else {
        push_rules(
            "tappy-overlay",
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
            "tappy-toolbar",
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
        push_rules("tappy-settings", &["float", "center", "size 820 580"]);
    }

    cmds
}

fn is_ok(resp: &str) -> bool {
    resp.trim().eq_ignore_ascii_case("ok")
}

/// Detected once per process; Lua-config Hyprland also needs Lua dispatchers.
fn rule_syntax() -> RuleSyntax {
    *RULE_SYNTAX.get_or_init(detect_rule_syntax)
}

fn detect_rule_syntax() -> RuleSyntax {
    // Lua-config Hyprland answers `eval`; hyprlang builds reply "unknown request".
    if request("eval return 1").is_some_and(|r| is_ok(&r)) {
        return RuleSyntax::Lua;
    }
    if let Some(raw) = request("j/version") {
        if let Some((major, minor)) = parse_hyprland_version(&raw) {
            return if major > 0 || minor >= 53 {
                RuleSyntax::WindowRule
            } else {
                RuleSyntax::WindowRuleV2
            };
        }
    }
    // Fallback probe if `j/version` was unavailable: test a benign v0.53 rule.
    if request("keyword windowrule float on, match:class ^(tappy-overlay)$")
        .is_some_and(|r| is_ok(&r))
    {
        RuleSyntax::WindowRule
    } else {
        RuleSyntax::WindowRuleV2
    }
}

fn apply_runtime_window_rules(syntax: RuleSyntax) -> usize {
    let cmds = runtime_window_rule_commands(syntax);
    let mut applied = 0usize;
    for cmd in &cmds {
        match request(cmd) {
            Some(resp) if is_ok(&resp) => {
                applied += 1;
            }
            Some(resp) => {
                log::warn!("Hyprland rule '{cmd}' returned: {}", resp.trim());
            }
            None => {}
        }
    }
    log::info!(
        "Applied {applied}/{} Hyprland runtime window rules (syntax={})",
        cmds.len(),
        syntax.label()
    );
    applied
}

/// Injects runtime window rules into the active Hyprland instance before Tappy
/// maps its overlay, toolbar, and settings windows so they float borderless and
/// un-tiled even when `hypr/tappy.conf` / `hypr/tappy.lua` has not been loaded.
pub fn install_runtime_window_rules() {
    if !is_hyprland() {
        return;
    }
    let _guard = RULES_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if RUNTIME_RULES_INSTALLED.load(Ordering::SeqCst) {
        return;
    }
    let syntax = rule_syntax();
    if apply_runtime_window_rules(syntax) > 0 {
        RUNTIME_RULES_INSTALLED.store(true, Ordering::SeqCst);
    }
}

/// Ensures runtime window rules are active before mapping windows (e.g. on `activate()` or
/// `open_settings()`), surviving `hyprctl reload`:
/// - On Lua-config Hyprland, rules are named (`name = "tappy-*"`) and idempotent,
///   so re-applying the 3 rules cleanly restores them if `hyprctl reload` wiped them.
/// - On hyprlang builds, anonymous `keyword` rules are only injected once at startup to
///   avoid unbounded duplicates (and are re-injected on demand by
///   `reinstall_runtime_window_rules_after_reload` if a window maps tiled).
pub fn ensure_runtime_window_rules() {
    invalidate_monitor_cache();
    if !is_hyprland() {
        return;
    }
    let _guard = RULES_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let syntax = rule_syntax();
    if (syntax == RuleSyntax::Lua || !RUNTIME_RULES_INSTALLED.load(Ordering::SeqCst))
        && apply_runtime_window_rules(syntax) > 0
    {
        RUNTIME_RULES_INSTALLED.store(true, Ordering::SeqCst);
    }
}

/// Re-applies runtime window rules after detecting that Hyprland tiled a Tappy
/// window (which indicates `hyprctl reload` cleared runtime rules), rate-limited so
/// placement retries never spam duplicate rules.
pub fn reinstall_runtime_window_rules_after_reload() {
    if !is_hyprland() {
        return;
    }
    let _guard = RULES_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let slot = LAST_RELOAD_REINSTALL.get_or_init(|| Mutex::new(None));
    let mut last = slot.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| now.saturating_duration_since(t) < RELOAD_REINSTALL_COOLDOWN) {
        return;
    }
    *last = Some(now);
    let syntax = rule_syntax();
    log::info!("Re-applying Hyprland runtime window rules after detected config reload");
    if apply_runtime_window_rules(syntax) > 0 {
        RUNTIME_RULES_INSTALLED.store(true, Ordering::SeqCst);
    }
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
    /// `[left, top, right, bottom]` logical pixels reserved by Waybar / layer-shell bars.
    #[serde(default)]
    reserved: [f64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CachedMonitor {
    screen: ScreenInfo,
    work_area: Rect,
    focused: bool,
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

    fn work_area(&self) -> Rect {
        let frame = self.to_screen_info().frame;
        let [left, top, right, bottom] = self.reserved;
        let l = if left.is_finite() && left > 0.0 { left } else { 0.0 };
        let t = if top.is_finite() && top > 0.0 { top } else { 0.0 };
        let r = if right.is_finite() && right > 0.0 { right } else { 0.0 };
        let b = if bottom.is_finite() && bottom > 0.0 { bottom } else { 0.0 };
        let w = (frame.width - l - r).max(1.0);
        let h = (frame.height - t - b).max(1.0);
        let x = (frame.x + l).min(frame.x + frame.width - w);
        let y = (frame.y + t).min(frame.y + frame.height - h);
        Rect::new(x, y, w, h)
    }

    fn to_cached(&self) -> CachedMonitor {
        CachedMonitor {
            screen: self.to_screen_info(),
            work_area: self.work_area(),
            focused: self.focused,
        }
    }
}

fn parse_cached_monitors(raw: &str) -> Option<Vec<CachedMonitor>> {
    let monitors: Vec<HyprMonitor> = serde_json::from_str(raw.trim()).ok()?;
    let active: Vec<CachedMonitor> = monitors
        .iter()
        .filter(|m| m.is_valid())
        .map(HyprMonitor::to_cached)
        .collect();
    if active.is_empty() {
        None
    } else {
        Some(active)
    }
}

fn select_cached_for_cursor(monitors: &[CachedMonitor], cx: f64, cy: f64) -> Option<CachedMonitor> {
    if let Some(m) = monitors.iter().find(|m| m.screen.frame.contains(cx, cy)) {
        return Some(*m);
    }
    monitors
        .iter()
        .find(|m| m.focused)
        .or_else(|| monitors.first())
        .copied()
}

fn select_cached_for_screen(monitors: &[CachedMonitor], screen: ScreenInfo) -> Option<CachedMonitor> {
    if let Some(m) = monitors.iter().find(|m| {
        let f = m.screen.frame;
        (f.x - screen.frame.x).abs() <= 2.0
            && (f.y - screen.frame.y).abs() <= 2.0
            && (f.width - screen.frame.width).abs() <= 2.0
            && (f.height - screen.frame.height).abs() <= 2.0
    }) {
        return Some(*m);
    }
    let cx = screen.frame.x + screen.frame.width * 0.5;
    let cy = screen.frame.y + screen.frame.height * 0.5;
    monitors
        .iter()
        .find(|m| m.screen.frame.contains(cx, cy))
        .copied()
}

pub fn invalidate_monitor_cache() {
    if let Some(slot) = MONITOR_CACHE.get() {
        *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn cached_monitors(max_age: Duration) -> Option<Vec<CachedMonitor>> {
    let slot = MONITOR_CACHE.get_or_init(|| Mutex::new(None));
    let now = Instant::now();
    {
        let guard = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((fetched_at, ref list)) = *guard {
            if now.saturating_duration_since(fetched_at) < max_age {
                return Some(list.clone());
            }
        }
    }
    let raw = request("j/monitors")?;
    let parsed = parse_cached_monitors(&raw)?;
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), parsed.clone()));
    Some(parsed)
}

pub fn parse_active_screen(raw: &str, cx: f64, cy: f64) -> Option<ScreenInfo> {
    let monitors = parse_cached_monitors(raw)?;
    select_cached_for_cursor(&monitors, cx, cy).map(|m| m.screen)
}

/// Parses `j/monitors` JSON and returns the logical work area (excluding `reserved`
/// Waybar/panel insets) for the monitor matching `screen`.
pub fn parse_work_area(raw: &str, screen: ScreenInfo) -> Option<Rect> {
    let monitors = parse_cached_monitors(raw)?;
    select_cached_for_screen(&monitors, screen).map(|m| m.work_area)
}

/// Returns `true` when `(x, y)` lies inside a monitor's `reserved` bar region (e.g. Waybar)
/// rather than its usable work area.
pub fn parse_is_in_reserved_area(raw: &str, x: f64, y: f64) -> bool {
    let Some(monitors) = parse_cached_monitors(raw) else {
        return false;
    };
    monitors
        .iter()
        .any(|m| m.screen.frame.contains(x, y) && !m.work_area.contains(x, y))
}

pub fn active_screen_for_cursor(cx: f64, cy: f64) -> Option<ScreenInfo> {
    let raw = request("j/monitors")?;
    let monitors = parse_cached_monitors(&raw)?;
    let slot = MONITOR_CACHE.get_or_init(|| Mutex::new(None));
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), monitors.clone()));
    select_cached_for_cursor(&monitors, cx, cy).map(|m| m.screen)
}

pub fn work_area_for_screen(screen: ScreenInfo) -> Option<Rect> {
    let monitors = cached_monitors(MONITOR_CACHE_TTL)?;
    select_cached_for_screen(&monitors, screen).map(|m| m.work_area)
}

pub fn is_in_reserved_area(x: f64, y: f64) -> bool {
    let Some(monitors) = cached_monitors(RESERVED_CHECK_CACHE_TTL) else {
        return false;
    };
    monitors
        .iter()
        .any(|m| m.screen.frame.contains(x, y) && !m.work_area.contains(x, y))
}

fn window_selector(class: &str) -> String {
    format!("class:^({class})$")
}

/// Hyprland IPC commands that float, size, and move a window, in the given syntax.
pub fn place_window_commands(
    syntax: RuleSyntax,
    class: &str,
    x: i32,
    y: i32,
    size: Option<(i32, i32)>,
) -> Vec<String> {
    let sel = window_selector(class);
    let mut cmds = Vec::new();
    if syntax == RuleSyntax::Lua {
        cmds.push(format!(
            "dispatch hl.dsp.window.float({{ action = \"on\", window = \"{sel}\" }})"
        ));
        if let Some((w, h)) = size {
            cmds.push(format!(
                "dispatch hl.dsp.window.resize({{ x = {w}, y = {h}, window = \"{sel}\" }})"
            ));
        }
        cmds.push(format!(
            "dispatch hl.dsp.window.move({{ x = {x}, y = {y}, window = \"{sel}\" }})"
        ));
    } else {
        cmds.push(format!("dispatch setfloating {sel}"));
        if let Some((w, h)) = size {
            cmds.push(format!("dispatch resizewindowpixel exact {w} {h},{sel}"));
        }
        cmds.push(format!("dispatch movewindowpixel exact {x} {y},{sel}"));
    }
    cmds
}

pub fn raise_window_command(syntax: RuleSyntax, class: &str) -> String {
    let sel = window_selector(class);
    if syntax == RuleSyntax::Lua {
        format!("dispatch hl.dsp.window.alter_zorder({{ mode = \"top\", window = \"{sel}\" }})")
    } else {
        format!("dispatch alterzorder top,{sel}")
    }
}

pub fn focus_window_command(syntax: RuleSyntax, class: &str) -> String {
    let sel = window_selector(class);
    if syntax == RuleSyntax::Lua {
        // Temporarily suppress Hyprland's `cursor.no_warps` during focus so returning focus
        // to the fullscreen `tappy-overlay` never teleports the user's pointer to screen center.
        format!(
            "eval local prev = hl.get_config(\"cursor.no_warps\"); hl.config({{ cursor = {{ no_warps = true }} }}); hl.dispatch(hl.dsp.focus({{ window = \"{sel}\" }})); hl.config({{ cursor = {{ no_warps = prev }} }})"
        )
    } else {
        format!("dispatch focuswindow {sel}")
    }
}

fn send_all(cmds: &[String]) {
    for cmd in cmds {
        log::debug!("Hyprland IPC: {cmd}");
        if let Some(resp) = request(cmd) {
            if !is_ok(&resp) {
                log::warn!("Hyprland '{cmd}' returned: {}", resp.trim());
            }
        }
    }
}

pub fn place_window(class: &str, x: f64, y: f64, w: Option<f64>, h: Option<f64>) {
    if class.is_empty() || !x.is_finite() || !y.is_finite() {
        return;
    }
    let size = match (w, h) {
        (Some(w), Some(h)) if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 => {
            Some((w.round() as i32, h.round() as i32))
        }
        _ => None,
    };
    // Explicitly ensure floating (idempotent) so resize & move still take effect
    // even if the user reloaded Hyprland mid-session.
    send_all(&place_window_commands(
        rule_syntax(),
        class,
        x.round() as i32,
        y.round() as i32,
        size,
    ));
}

#[derive(Debug, Deserialize)]
struct HyprClient {
    #[serde(default)]
    class: String,
    #[serde(default)]
    at: [f64; 2],
    #[serde(default)]
    size: [f64; 2],
    #[serde(default)]
    floating: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HyprWindowState {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub floating: Option<bool>,
}

impl HyprWindowState {
    pub fn matches_origin(&self, rect: Rect) -> bool {
        self.floating != Some(false)
            && (self.x - rect.x).abs() <= 2.0
            && (self.y - rect.y).abs() <= 2.0
    }

    pub fn matches_rect(&self, rect: Rect) -> bool {
        self.matches_origin(rect)
            && (self.width - rect.width).abs() <= 2.0
            && (self.height - rect.height).abs() <= 2.0
    }
}

pub fn parse_window_state(raw: &str, class: &str) -> Option<HyprWindowState> {
    let clients: Vec<HyprClient> = serde_json::from_str(raw.trim()).ok()?;
    clients.iter().find(|c| c.class == class).and_then(|c| {
        if !c.at[0].is_finite() || !c.at[1].is_finite() {
            return None;
        }
        Some(HyprWindowState {
            x: c.at[0],
            y: c.at[1],
            width: if c.size[0].is_finite() { c.size[0] } else { 0.0 },
            height: if c.size[1].is_finite() { c.size[1] } else { 0.0 },
            floating: c.floating,
        })
    })
}

pub fn parse_window_origin(raw: &str, class: &str) -> Option<(i32, i32)> {
    parse_window_state(raw, class).map(|s| (s.x.round() as i32, s.y.round() as i32))
}

/// Current Hyprland geometry and floating state of `class`, if mapped.
pub fn window_state(class: &str) -> Option<HyprWindowState> {
    parse_window_state(&request("j/clients")?, class)
}

/// Where Hyprland currently has the window of `class`, if it is mapped.
pub fn window_origin(class: &str) -> Option<(i32, i32)> {
    parse_window_origin(&request("j/clients")?, class)
}

pub fn raise_window(class: &str) {
    if !class.is_empty() {
        send_all(&[raise_window_command(rule_syntax(), class)]);
    }
}

pub fn focus_window(class: &str) {
    if class.is_empty() {
        return;
    }
    let syntax = rule_syntax();
    if syntax == RuleSyntax::Lua {
        send_all(&[focus_window_command(syntax, class)]);
        return;
    }
    let saved = cursor_position();
    send_all(&[focus_window_command(syntax, class)]);
    if let (Some((sx, sy)), Some((nx, ny))) = (saved, cursor_position()) {
        if (nx - sx).abs() > 2.0 || (ny - sy).abs() > 2.0 {
            dispatch(&format!("movecursor {} {}", sx.round() as i32, sy.round() as i32));
        }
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
        let modern = runtime_window_rule_commands(RuleSyntax::WindowRule);
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule float on, match:class ^(tappy-toolbar)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule decorate off, match:class ^(tappy-toolbar)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule border_size 0, match:class ^(tappy-overlay)$"));
        assert!(modern
            .iter()
            .any(|c| c == "keyword windowrule float on, match:class ^(tappy-settings)$"));

        let legacy = runtime_window_rule_commands(RuleSyntax::WindowRuleV2);
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 float, class:^(tappy-toolbar)$"));
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 noborder, class:^(tappy-overlay)$"));
        assert!(legacy
            .iter()
            .any(|c| c == "keyword windowrulev2 decorate 0, class:^(tappy-toolbar)$"));
    }

    #[test]
    fn runtime_window_rules_use_lua_eval_on_lua_config_hyprland() {
        let lua = runtime_window_rule_commands(RuleSyntax::Lua);
        assert_eq!(lua.len(), 3);
        assert!(lua.iter().all(|c| c.starts_with("eval hl.window_rule({ ")));
        assert!(lua.iter().all(|c| !c.contains("keyword")));

        let toolbar = lua
            .iter()
            .find(|c| c.contains("class = \"^(tappy-toolbar)$\""))
            .expect("toolbar rule");
        assert!(toolbar.contains("name = \"tappy-toolbar\""));
        assert!(toolbar.contains("float = true"));
        assert!(toolbar.contains("decorate = false"));
        assert!(toolbar.contains("no_initial_focus = true"));
        assert!(toolbar.contains("move = \"(monitor_w-window_w)*0.5 monitor_h-window_h-24\""));
        assert!(toolbar.contains("opacity = \"1.0 override 1.0 override\""));

        let overlay = lua
            .iter()
            .find(|c| c.contains("class = \"^(tappy-overlay)$\""))
            .expect("overlay rule");
        assert!(overlay.contains("border_size = 0"));
        assert!(overlay.contains("size = \"100% 100%\""));
        assert!(overlay.contains("suppress_event = \"maximize fullscreen\""));

        let settings = lua
            .iter()
            .find(|c| c.contains("class = \"^(tappy-settings)$\""))
            .expect("settings rule");
        assert!(settings.contains("center = true"));
        assert!(settings.contains("size = \"820 580\""));
    }

    #[test]
    fn window_placement_uses_lua_dispatchers_on_lua_config_hyprland() {
        let lua = place_window_commands(RuleSyntax::Lua, "tappy-toolbar", 2919, 944, Some((818, 58)));
        assert_eq!(
            lua,
            vec![
                r#"dispatch hl.dsp.window.float({ action = "on", window = "class:^(tappy-toolbar)$" })"#,
                r#"dispatch hl.dsp.window.resize({ x = 818, y = 58, window = "class:^(tappy-toolbar)$" })"#,
                r#"dispatch hl.dsp.window.move({ x = 2919, y = 944, window = "class:^(tappy-toolbar)$" })"#,
            ]
        );
        assert_eq!(
            raise_window_command(RuleSyntax::Lua, "tappy-toolbar"),
            r#"dispatch hl.dsp.window.alter_zorder({ mode = "top", window = "class:^(tappy-toolbar)$" })"#
        );
        assert_eq!(
            focus_window_command(RuleSyntax::Lua, "tappy-toolbar"),
            r#"eval local prev = hl.get_config("cursor.no_warps"); hl.config({ cursor = { no_warps = true } }); hl.dispatch(hl.dsp.focus({ window = "class:^(tappy-toolbar)$" })); hl.config({ cursor = { no_warps = prev } })"#
        );

        let legacy = place_window_commands(RuleSyntax::WindowRule, "tappy-overlay", 0, 0, None);
        assert_eq!(
            legacy,
            vec![
                "dispatch setfloating class:^(tappy-overlay)$",
                "dispatch movewindowpixel exact 0 0,class:^(tappy-overlay)$",
            ]
        );
        assert_eq!(
            raise_window_command(RuleSyntax::WindowRuleV2, "tappy-toolbar"),
            "dispatch alterzorder top,class:^(tappy-toolbar)$"
        );
    }

    #[test]
    fn parse_window_origin_finds_class() {
        let json = r#"[
            {"class": "Alacritty", "at": [10, 20]},
            {"class": "tappy-toolbar", "at": [2919, 1358], "size": [818, 58]}
        ]"#;
        assert_eq!(parse_window_origin(json, "tappy-toolbar"), Some((2919, 1358)));
        assert_eq!(parse_window_origin(json, "tappy-overlay"), None);
        assert_eq!(parse_window_origin("not json", "tappy-toolbar"), None);
    }

    #[test]
    fn parse_window_state_handles_fractional_coords_and_floating_flag() {
        let json = r#"[
            {"class": "tappy-overlay", "at": [2560.4, 480.2], "size": [1920, 1080], "floating": true},
            {"class": "tappy-toolbar", "at": [2919, 1358], "size": [818, 58], "floating": false}
        ]"#;
        let overlay = parse_window_state(json, "tappy-overlay").unwrap();
        assert_eq!(overlay.floating, Some(true));
        assert!(overlay.matches_origin(Rect::new(2560.0, 480.0, 1920.0, 1080.0)));
        assert!(overlay.matches_rect(Rect::new(2560.0, 480.0, 1920.0, 1080.0)));
        assert!(!overlay.matches_rect(Rect::new(2560.0, 480.0, 1920.0, 500.0)));
        assert!(!overlay.matches_origin(Rect::new(0.0, 0.0, 1920.0, 1080.0)));

        // Tiled window (`floating: false`) never counts as placed even if coordinates happen to match.
        let toolbar = parse_window_state(json, "tappy-toolbar").unwrap();
        assert_eq!(toolbar.floating, Some(false));
        assert!(!toolbar.matches_origin(Rect::new(2919.0, 1358.0, 818.0, 58.0)));
        assert!(!toolbar.matches_rect(Rect::new(2919.0, 1358.0, 818.0, 58.0)));
    }

    #[test]
    fn parse_work_area_and_reserved_bar_detection_exclude_waybar_insets() {
        let json = r#"[
            {
                "x": 0, "y": 0, "width": 3840, "height": 2160,
                "scale": 1.5, "transform": 0, "focused": true,
                "reserved": [0, 32, 0, 0]
            },
            {
                "x": 2560, "y": 480, "width": 1920, "height": 1080,
                "scale": 1.0, "transform": 0, "focused": false,
                "reserved": [48, 28, 12, 36]
            }
        ]"#;

        // Primary 4K@1.5x -> logical 2560x1440 with 32px top Waybar
        let s1 = parse_active_screen(json, 500.0, 500.0).unwrap();
        assert_eq!(s1.frame, Rect::new(0.0, 0.0, 2560.0, 1440.0));
        assert_eq!(
            parse_work_area(json, s1),
            Some(Rect::new(0.0, 32.0, 2560.0, 1408.0))
        );
        // Inside top Waybar strip -> reserved
        assert!(parse_is_in_reserved_area(json, 100.0, 15.0));
        // Below top Waybar -> normal workspace
        assert!(!parse_is_in_reserved_area(json, 100.0, 40.0));

        // Secondary offset monitor at (2560, 480) with all four edges reserved
        let s2 = parse_active_screen(json, 3000.0, 900.0).unwrap();
        assert_eq!(s2.frame, Rect::new(2560.0, 480.0, 1920.0, 1080.0));
        assert_eq!(
            parse_work_area(json, s2),
            Some(Rect::new(2608.0, 508.0, 1860.0, 1016.0))
        );
        assert!(parse_is_in_reserved_area(json, 2580.0, 900.0)); // left dock
        assert!(parse_is_in_reserved_area(json, 3000.0, 1550.0)); // bottom bar
        assert!(!parse_is_in_reserved_area(json, 3000.0, 900.0)); // interior
        assert!(!parse_is_in_reserved_area(json, -50.0, -50.0)); // outside all monitors

        // Absurdly large reserved values clamp cleanly to >= 1x1 inside frame
        let clamped_json =
            r#"[{"x": 0, "y": 0, "width": 800, "height": 600, "reserved": [500, 400, 500, 400]}]"#;
        let s3 = parse_active_screen(clamped_json, 10.0, 10.0).unwrap();
        let w3 = parse_work_area(clamped_json, s3).unwrap();
        assert!(w3.width >= 1.0 && w3.height >= 1.0);
        assert!(w3.x + w3.width <= 800.0 && w3.y + w3.height <= 600.0);
    }
}
