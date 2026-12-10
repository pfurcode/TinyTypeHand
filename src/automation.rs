use crate::pointer_style::StyleDescriptor;
use crate::preferences::{write_file_atomic, Preferences};
use crate::spotlight::SpotlightShape;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_IPC_BYTES: u64 = 64 * 1024;
const STALE_COMMAND_AGE: Duration = Duration::from_secs(30);
static IPC_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    On,
    Off,
    Toggle,
    Clear,
    Style(String),
    SoundOn,
    SoundOff,
    SoundToggle,
    Hold(Option<bool>),
    Spotlight(Option<bool>),
    SpotlightShape(Option<SpotlightShape>),
    SpotlightPin(Option<bool>),
    AddStop(Option<String>),
    NextStop,
    PrevStop,
    ClearStops,
    ExportPng(Option<String>),
    Eraser(Option<bool>),
    ClickThrough(Option<bool>),
    Undo,
    Redo,
    SaveBoard(Option<String>),
    LoadBoard(String),
    DeleteBoard(String),
    Settings,
    Intro,
    Type(String),
}

fn strip_url_scheme(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    for prefix in ["tappy://", "tinyhand://"] {
        if trimmed.len() >= prefix.len()
            && trimmed
                .as_bytes()
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
        {
            return Some(&trimmed[prefix.len()..]);
        }
    }
    None
}

impl Command {
    /// Parses a `tappy://...` or `tinyhand://...` URL into a `Command`.
    pub fn from_url(raw: &str) -> Option<Self> {
        let rest = strip_url_scheme(raw)?;
        if rest.len() >= 5
            && rest
                .as_bytes()
                .get(..5)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"type/"))
        {
            let text = &rest[5..];
            let decoded = percent_decode(text);
            if !decoded.is_empty() {
                return Some(Self::Type(decoded));
            }
            return None;
        }
        let mut parts = rest.splitn(2, '/');
        let cmd = parts.next()?.trim().to_lowercase();
        let arg_raw = parts
            .next()
            .map(|s| {
                if matches!(cmd.as_str(), "export-png" | "export_png" | "exportpng") {
                    s.strip_suffix('/').unwrap_or(s)
                } else {
                    s.trim_matches('/')
                }
            })
            .filter(|s| !s.is_empty());
        let decoded_arg = arg_raw.map(percent_decode);
        Self::from_parts(&cmd, decoded_arg.as_deref())
    }

    /// Parses CLI args (after program name) into a `Command`.
    pub fn from_cli_args(args: &[String]) -> Option<Self> {
        let first = args.first()?;
        if strip_url_scheme(first).is_some() {
            return Self::from_url(first);
        }
        let cmd = first.trim().to_lowercase();
        if cmd == "type" {
            let joined = args[1..].join(" ");
            if !joined.is_empty() {
                return Some(Self::Type(joined));
            }
            return None;
        }
        if matches!(
            cmd.as_str(),
            "style"
                | "save-board"
                | "save_board"
                | "saveboard"
                | "load-board"
                | "load_board"
                | "loadboard"
                | "delete-board"
                | "delete_board"
                | "deleteboard"
                | "add-stop"
                | "add_stop"
                | "addstop"
                | "export-png"
                | "export_png"
                | "exportpng"
        ) {
            let joined = args[1..].join(" ");
            let arg = if joined.trim().is_empty() {
                None
            } else {
                Some(joined.trim())
            };
            return Self::from_parts(&cmd, arg);
        }
        let arg = args.get(1).map(|s| s.as_str());
        Self::from_parts(&cmd, arg)
    }

    fn parse_toggle_arg(arg: Option<&str>) -> Option<Option<bool>> {
        match arg.map(|s| s.trim().to_lowercase()).as_deref() {
            Some("on") | Some("true") | Some("1") => Some(Some(true)),
            Some("off") | Some("false") | Some("0") => Some(Some(false)),
            Some("toggle") | None => Some(None),
            _ => None,
        }
    }

    fn from_parts(cmd: &str, arg: Option<&str>) -> Option<Self> {
        match cmd {
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            "toggle" => Some(Self::Toggle),
            "clear" => Some(Self::Clear),
            "settings" => Some(Self::Settings),
            "intro" | "showcase" | "demo" => Some(Self::Intro),
            "undo" => Some(Self::Undo),
            "redo" => Some(Self::Redo),
            "style" => arg
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| Self::Style(s.to_lowercase())),
            "sound" => match Self::parse_toggle_arg(arg)? {
                Some(true) => Some(Self::SoundOn),
                Some(false) => Some(Self::SoundOff),
                None => Some(Self::SoundToggle),
            },
            "hold" => Self::parse_toggle_arg(arg).map(Self::Hold),
            "spotlight" => Self::parse_toggle_arg(arg).map(Self::Spotlight),
            "spotlight-shape" | "spotlight_shape" | "spotlightshape" => match arg {
                None => Some(Self::SpotlightShape(None)),
                Some(s) if s.trim().eq_ignore_ascii_case("next") => Some(Self::SpotlightShape(None)),
                Some(s) => SpotlightShape::from_str_loose(s).map(|sh| Self::SpotlightShape(Some(sh))),
            },
            "spotlight-pin" | "spotlight_pin" | "spotlightpin" | "pin-spotlight"
            | "pin_spotlight" | "pinspotlight" => {
                Self::parse_toggle_arg(arg).map(Self::SpotlightPin)
            }
            "add-stop" | "add_stop" | "addstop" => {
                let caption = arg
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                Some(Self::AddStop(caption))
            }
            "next-stop" | "next_stop" | "nextstop" => Some(Self::NextStop),
            "prev-stop" | "prev_stop" | "prevstop" => Some(Self::PrevStop),
            "clear-stops" | "clear_stops" | "clearstops" => Some(Self::ClearStops),
            "export-png" | "export_png" | "exportpng" => {
                let path = arg
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                Some(Self::ExportPng(path))
            }
            "eraser" => Self::parse_toggle_arg(arg).map(Self::Eraser),
            "click-through" | "click_through" | "clickthrough" | "interact" => {
                Self::parse_toggle_arg(arg).map(Self::ClickThrough)
            }
            "save-board" | "save_board" | "saveboard" => {
                let name = arg
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                Some(Self::SaveBoard(name))
            }
            "load-board" | "load_board" | "loadboard" => {
                let name = arg.map(|s| s.trim()).filter(|s| !s.is_empty())?;
                Some(Self::LoadBoard(name.to_string()))
            }
            "delete-board" | "delete_board" | "deleteboard" => {
                let name = arg.map(|s| s.trim()).filter(|s| !s.is_empty())?;
                Some(Self::DeleteBoard(name.to_string()))
            }
            _ => None,
        }
    }

    pub fn to_wire(&self) -> String {
        match self {
            Self::On => "tappy://on".into(),
            Self::Off => "tappy://off".into(),
            Self::Toggle => "tappy://toggle".into(),
            Self::Clear => "tappy://clear".into(),
            Self::Style(id) => format!("tappy://style/{}", percent_encode(id)),
            Self::SoundOn => "tappy://sound/on".into(),
            Self::SoundOff => "tappy://sound/off".into(),
            Self::SoundToggle => "tappy://sound/toggle".into(),
            Self::Hold(Some(true)) => "tappy://hold/on".into(),
            Self::Hold(Some(false)) => "tappy://hold/off".into(),
            Self::Hold(None) => "tappy://hold/toggle".into(),
            Self::Spotlight(Some(true)) => "tappy://spotlight/on".into(),
            Self::Spotlight(Some(false)) => "tappy://spotlight/off".into(),
            Self::Spotlight(None) => "tappy://spotlight/toggle".into(),
            Self::SpotlightShape(Some(sh)) => format!("tappy://spotlight-shape/{}", sh.id()),
            Self::SpotlightShape(None) => "tappy://spotlight-shape/next".into(),
            Self::SpotlightPin(Some(true)) => "tappy://spotlight-pin/on".into(),
            Self::SpotlightPin(Some(false)) => "tappy://spotlight-pin/off".into(),
            Self::SpotlightPin(None) => "tappy://spotlight-pin/toggle".into(),
            Self::AddStop(Some(cap)) => format!("tappy://add-stop/{}", percent_encode(cap)),
            Self::AddStop(None) => "tappy://add-stop".into(),
            Self::NextStop => "tappy://next-stop".into(),
            Self::PrevStop => "tappy://prev-stop".into(),
            Self::ClearStops => "tappy://clear-stops".into(),
            Self::ExportPng(Some(p)) => format!("tappy://export-png/{}", percent_encode(p)),
            Self::ExportPng(None) => "tappy://export-png".into(),
            Self::Eraser(Some(true)) => "tappy://eraser/on".into(),
            Self::Eraser(Some(false)) => "tappy://eraser/off".into(),
            Self::Eraser(None) => "tappy://eraser/toggle".into(),
            Self::ClickThrough(Some(true)) => "tappy://click-through/on".into(),
            Self::ClickThrough(Some(false)) => "tappy://click-through/off".into(),
            Self::ClickThrough(None) => "tappy://click-through/toggle".into(),
            Self::Undo => "tappy://undo".into(),
            Self::Redo => "tappy://redo".into(),
            Self::SaveBoard(Some(name)) => {
                format!("tappy://save-board/{}", percent_encode(name))
            }
            Self::SaveBoard(None) => "tappy://save-board".into(),
            Self::LoadBoard(name) => {
                format!("tappy://load-board/{}", percent_encode(name))
            }
            Self::DeleteBoard(name) => {
                format!("tappy://delete-board/{}", percent_encode(name))
            }
            Self::Settings => "tappy://settings".into(),
            Self::Intro => "tappy://intro".into(),
            Self::Type(text) => format!("tappy://type/{}", percent_encode(text)),
        }
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Decodes RFC 3986 percent-encoded URL path segments (leaving `+` literal and
/// passing through malformed/truncated `%` sequences safely).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    write_file_atomic(path, content, false)
}

fn read_bounded_ipc_file(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_IPC_BYTES {
        log::warn!(
            "Ignoring oversized, symlinked, or non-regular IPC file {:?} ({} bytes)",
            path,
            meta.len()
        );
        return None;
    }
    fs::read_to_string(path).ok()
}

fn is_stale_file_with_max_age(path: &Path, max_age: Duration) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age > max_age)
}

fn sweep_stale_root_processing_files(dir: &Path, max_age: Duration) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with(".command.ipc.processing.")
            && fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
            && is_stale_file_with_max_age(&path, max_age)
        {
            let _ = fs::remove_file(&path);
        }
    }
}

#[derive(Serialize)]
struct StateFile<'a> {
    pid: u32,
    active: bool,
    style: &'a str,
    #[serde(rename = "soundOn")]
    sound_on: bool,
    #[serde(rename = "holdMode")]
    hold_mode: bool,
    spotlight: bool,
    styles: Vec<StyleEntry<'a>>,
}

#[derive(Serialize)]
struct StyleEntry<'a> {
    id: &'a str,
    name: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
}

pub struct Automation;

impl Automation {
    pub fn state_path() -> PathBuf {
        Preferences::app_data_dir().join("state.json")
    }

    pub fn command_path() -> PathBuf {
        Preferences::app_data_dir().join("command.ipc")
    }

    pub fn command_queue_dir() -> PathBuf {
        Preferences::app_data_dir().join("commands")
    }

    pub fn write_state(
        active: bool,
        style_id: &str,
        sound_on: bool,
        hold_mode: bool,
        spotlight: bool,
        styles: &[StyleDescriptor],
    ) {
        Self::write_state_in_dir(
            &Preferences::app_data_dir(),
            active,
            style_id,
            sound_on,
            hold_mode,
            spotlight,
            styles,
        );
    }

    fn write_state_in_dir(
        dir: &Path,
        active: bool,
        style_id: &str,
        sound_on: bool,
        hold_mode: bool,
        spotlight: bool,
        styles: &[StyleDescriptor],
    ) {
        let state = StateFile {
            pid: std::process::id(),
            active,
            style: style_id,
            sound_on,
            hold_mode,
            spotlight,
            styles: styles
                .iter()
                .map(|s| StyleEntry {
                    id: &s.id,
                    name: &s.title,
                    kind: s.kind.as_str(),
                })
                .collect(),
        };
        let path = dir.join("state.json");
        match serde_json::to_string_pretty(&state) {
            Ok(json) => {
                if let Err(e) = write_atomic(&path, json.as_bytes()) {
                    log::warn!("Failed to write state file {:?}: {e}", path);
                }
            }
            Err(e) => log::warn!("Failed to serialize state.json: {e}"),
        }
    }

    pub fn remove_state() {
        Self::remove_state_in_dir(&Preferences::app_data_dir());
    }

    fn remove_state_in_dir(dir: &Path) {
        let state_path = dir.join("state.json");
        if let Some(content) = read_bounded_ipc_file(&state_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(pid) = val.get("pid").and_then(|v| v.as_u64()) {
                    if pid != std::process::id() as u64
                        && pid > 0
                        && pid <= u32::MAX as u64
                        && is_process_alive(pid as u32)
                    {
                        log::info!(
                            "Skipping state cleanup: state.json is owned by live PID {pid}"
                        );
                        return;
                    }
                }
            }
        }
        let _ = fs::remove_file(&state_path);
        let _ = fs::remove_file(dir.join("command.ipc"));
        let queue_dir = dir.join("commands");
        if let Ok(entries) = fs::read_dir(&queue_dir) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Sends a command to an already-running instance if one appears active.
    pub fn send_command_to_running(cmd: &Command) -> bool {
        Self::send_command_in_dir(&Preferences::app_data_dir(), cmd)
    }

    /// Enqueues a command directly when the caller already verified a live instance (e.g. via
    /// Windows' named single-instance kernel mutex during early startup before `state.json` exists).
    pub fn enqueue_command(cmd: &Command) -> bool {
        Self::enqueue_command_in_dir(&Preferences::app_data_dir(), cmd)
    }

    fn send_command_in_dir(dir: &Path, cmd: &Command) -> bool {
        let state_path = dir.join("state.json");
        let Some(content) = read_bounded_ipc_file(&state_path) else {
            return false;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else {
            log::warn!("Removing malformed state file {:?}", state_path);
            let _ = fs::remove_file(&state_path);
            return false;
        };
        let Some(pid) = val.get("pid").and_then(|v| v.as_u64()) else {
            log::warn!("Removing state file missing pid {:?}", state_path);
            let _ = fs::remove_file(&state_path);
            return false;
        };
        if pid == 0 || pid > u32::MAX as u64 || !is_process_alive(pid as u32) {
            // Clean up stale state file left behind after a crash or forced kill.
            let _ = fs::remove_file(&state_path);
            return false;
        }
        Self::enqueue_command_in_dir(dir, cmd)
    }

    fn enqueue_command_in_dir(dir: &Path, cmd: &Command) -> bool {
        let queue_dir = dir.join("commands");
        if let Err(e) = fs::create_dir_all(&queue_dir) {
            log::warn!("Failed to create IPC queue dir {:?}: {e}", queue_dir);
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&queue_dir, fs::Permissions::from_mode(0o700));
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let seq = IPC_SEQ.fetch_add(1, Ordering::Relaxed);
        let target = queue_dir.join(format!("{nanos:020}-{pid:08}-{seq:08}.cmd"));
        if let Err(e) = write_atomic(&target, cmd.to_wire().as_bytes()) {
            log::warn!("Failed to enqueue IPC command {:?}: {e}", target);
            return false;
        }
        true
    }

    /// Polls and consumes any pending IPC command dropped by another CLI invocation.
    pub fn poll_command() -> Option<Command> {
        Self::poll_command_in_dir(&Preferences::app_data_dir())
    }

    fn poll_command_in_dir(dir: &Path) -> Option<Command> {
        Self::poll_command_in_dir_with_max_age(dir, STALE_COMMAND_AGE)
    }

    fn poll_command_in_dir_with_max_age(dir: &Path, max_age: Duration) -> Option<Command> {
        // 0. Sweep stale `.command.ipc.processing.*` crash leftovers from the root data dir.
        sweep_stale_root_processing_files(dir, max_age);

        // 1. Backwards-compatible check for external callers writing directly to `command.ipc`.
        let legacy_path = dir.join("command.ipc");
        if fs::symlink_metadata(&legacy_path).is_ok_and(|m| m.is_file()) {
            let seq = IPC_SEQ.fetch_add(1, Ordering::Relaxed);
            let claimed = dir.join(format!(
                ".command.ipc.processing.{}.{seq}",
                std::process::id()
            ));
            if fs::rename(&legacy_path, &claimed).is_ok() {
                let stale = is_stale_file_with_max_age(&claimed, max_age);
                let parsed = if stale {
                    None
                } else {
                    read_bounded_ipc_file(&claimed).and_then(|c| Command::from_url(&c))
                };
                let _ = fs::remove_file(&claimed);
                if parsed.is_some() {
                    return parsed;
                }
            }
        }

        // 2. Drain the atomic FIFO queue directory (`commands/*.cmd`).
        let queue_dir = dir.join("commands");
        let entries = fs::read_dir(&queue_dir).ok()?;
        let mut cmd_files: Vec<PathBuf> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let is_regular = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            if !is_regular {
                continue;
            }
            if name.ends_with(".cmd") && !name.starts_with('.') {
                cmd_files.push(path);
            } else if (name.ends_with(".tmp") || name.starts_with(".cmd.processing."))
                && is_stale_file_with_max_age(&path, max_age)
            {
                let _ = fs::remove_file(&path);
            }
        }
        cmd_files.sort();

        for path in cmd_files {
            if is_stale_file_with_max_age(&path, max_age) {
                let _ = fs::remove_file(&path);
                continue;
            }
            let seq = IPC_SEQ.fetch_add(1, Ordering::Relaxed);
            let claimed = queue_dir.join(format!(
                ".cmd.processing.{}.{seq}",
                std::process::id()
            ));
            if fs::rename(&path, &claimed).is_err() {
                continue;
            }
            let content = read_bounded_ipc_file(&claimed);
            let _ = fs::remove_file(&claimed);
            if let Some(cmd) = content.and_then(|c| Command::from_url(&c)) {
                return Some(cmd);
            }
        }
        None
    }
}

/// Parses Linux `/proc/<pid>/stat` and returns `true` if the process is a zombie (`Z`) or
/// dead (`X`/`x`). On Linux, `kill(pid, 0)` still returns `0` for unreaped zombie processes,
/// which would otherwise leave a stale `state.json` blocking CLI launches.
#[cfg(any(target_os = "linux", test))]
fn proc_stat_indicates_dead(stat: &str) -> bool {
    // Format: `<pid> (<comm>) <state> <ppid> ...`
    // `<comm>` can contain spaces and parentheses, so locate the LAST `)`.
    let Some(close_paren) = stat.rfind(')') else {
        return false;
    };
    let state = stat[close_paren + 1..]
        .trim_start()
        .as_bytes()
        .first()
        .copied();
    matches!(state, Some(b'Z' | b'X' | b'x'))
}

fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        if pid > i32::MAX as u32 {
            return false;
        }
        // `kill(pid, 0)` checks existence without sending a signal.
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let res = unsafe { kill(pid as i32, 0) };
        let exists = if res == 0 {
            true
        } else {
            // EPERM (1 on macOS & Linux) means the process exists but belongs to another user.
            std::io::Error::last_os_error().raw_os_error() == Some(1)
        };
        if !exists {
            return false;
        }
        #[cfg(target_os = "linux")]
        {
            match fs::read_to_string(format!("/proc/{pid}/stat")) {
                Ok(stat) => {
                    if proc_stat_indicates_dead(&stat) {
                        return false;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // Only treat missing `/proc/<pid>/stat` as exited when `/proc` is mounted.
                    if Path::new("/proc/self").exists() {
                        return false;
                    }
                }
                Err(_) => {}
            }
        }
        true
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };
        const STILL_ACTIVE: u32 = 259;
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                // ERROR_ACCESS_DENIED (5) means the process exists under another privilege level.
                return std::io::Error::last_os_error().raw_os_error() == Some(5);
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code) != 0;
            CloseHandle(handle);
            ok && exit_code == STILL_ACTIVE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer_style::StyleKind;

    fn temp_ipc_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "tappy_automation_test_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn parse_urls() {
        assert_eq!(Command::from_url("tinyhand://toggle"), Some(Command::Toggle));
        assert_eq!(
            Command::from_url("tappy://style/robot"),
            Some(Command::Style("robot".into()))
        );
        assert_eq!(
            Command::from_url("tinyhand://sound/off"),
            Some(Command::SoundOff)
        );
        assert_eq!(
            Command::from_url("tinyhand://sound"),
            Some(Command::SoundToggle)
        );
        assert_eq!(
            Command::from_url("tinyhand://sound/1"),
            Some(Command::SoundOn)
        );
        assert_eq!(
            Command::from_url("tinyhand://sound/false"),
            Some(Command::SoundOff)
        );
    }

    #[test]
    fn parse_urls_case_insensitive_scheme_and_utf8_percent_decoding() {
        assert_eq!(
            Command::from_url("Tappy://Toggle"),
            Some(Command::Toggle)
        );
        assert_eq!(
            Command::from_url("TINYHAND://TYPE/Hello%20World%21"),
            Some(Command::Type("Hello World!".into()))
        );
        // Literal '+' stays '+' in RFC 3986 path segments; '%2B' decodes to '+'
        assert_eq!(
            Command::from_url("tappy://type/C++%20%2B%20Rust"),
            Some(Command::Type("C++ + Rust".into()))
        );
        // Multi-byte UTF-8 (Polish + emoji)
        let text = "Cześć 👋 100% ready";
        let cmd = Command::Type(text.into());
        assert_eq!(Command::from_url(&cmd.to_wire()), Some(cmd));

        // Style IDs with spaces roundtrip cleanly
        let style = Command::Style("my custom hand".into());
        assert_eq!(Command::from_url(&style.to_wire()), Some(style));

        // Malformed / truncated percent escapes do not panic
        assert_eq!(
            Command::from_url("tappy://type/50%"),
            Some(Command::Type("50%".into()))
        );
        assert_eq!(
            Command::from_url("tappy://type/bad%2Ghex%2"),
            Some(Command::Type("bad%2Ghex%2".into()))
        );
        // Invalid UTF-8 bytes become replacement chars rather than panicking
        let decoded = percent_decode("%FF%FE");
        assert!(!decoded.is_empty());

        // Empty / invalid inputs
        assert_eq!(Command::from_url(""), None);
        assert_eq!(Command::from_url("https://example.com"), None);
        assert_eq!(Command::from_url("tappy://type/"), None);
        assert_eq!(Command::from_url("tappy://style/"), None);
        assert_eq!(Command::from_url("tappy://style/%20%20"), None);
        assert_eq!(Command::from_url("tappy://unknown"), None);
    }

    #[test]
    fn parse_presentation_urls_and_wire_roundtrip() {
        let cases = [
            ("tappy://hold", Command::Hold(None)),
            ("tappy://hold/on", Command::Hold(Some(true))),
            ("tappy://hold/off", Command::Hold(Some(false))),
            ("tappy://hold/toggle", Command::Hold(None)),
            ("tappy://spotlight", Command::Spotlight(None)),
            ("tappy://spotlight/on", Command::Spotlight(Some(true))),
            (
                "tappy://spotlight/off",
                Command::Spotlight(Some(false)),
            ),
            ("tappy://eraser", Command::Eraser(None)),
            ("tappy://eraser/on", Command::Eraser(Some(true))),
            ("tappy://eraser/off", Command::Eraser(Some(false))),
            ("tappy://click-through", Command::ClickThrough(None)),
            (
                "tappy://click-through/on",
                Command::ClickThrough(Some(true)),
            ),
            (
                "tappy://click-through/off",
                Command::ClickThrough(Some(false)),
            ),
            (
                "tappy://click-through/toggle",
                Command::ClickThrough(None),
            ),
            ("tappy://interact/on", Command::ClickThrough(Some(true))),
            ("tappy://undo", Command::Undo),
            ("tappy://redo", Command::Redo),
            ("tappy://save-board", Command::SaveBoard(None)),
            (
                "tappy://save-board/Slide%201",
                Command::SaveBoard(Some("Slide 1".into())),
            ),
            (
                "tappy://load-board/Architecture%20Diagram",
                Command::LoadBoard("Architecture Diagram".into()),
            ),
            (
                "tappy://delete-board/Old%20Board",
                Command::DeleteBoard("Old Board".into()),
            ),
        ];

        for (url, expected) in cases {
            let parsed = Command::from_url(url);
            assert_eq!(parsed, Some(expected.clone()), "failed url: {url}");
            let wire = expected.to_wire();
            assert_eq!(
                Command::from_url(&wire),
                Some(expected),
                "failed wire roundtrip: {wire}"
            );
        }

        assert_eq!(Command::from_url("tappy://load-board"), None);
        assert_eq!(Command::from_url("tappy://delete-board"), None);
        assert_eq!(Command::from_url("tappy://hold/maybe"), None);
        assert_eq!(Command::from_url("tappy://click-through/maybe"), None);
    }

    #[test]
    fn parse_click_through_cli_and_url_aliases() {
        let args = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            Command::from_cli_args(&args(&["click-through"])),
            Some(Command::ClickThrough(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["click-through", "on"])),
            Some(Command::ClickThrough(Some(true)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["click-through", "off"])),
            Some(Command::ClickThrough(Some(false)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["click-through", "toggle"])),
            Some(Command::ClickThrough(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["click_through", "1"])),
            Some(Command::ClickThrough(Some(true)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["clickthrough", "false"])),
            Some(Command::ClickThrough(Some(false)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["interact"])),
            Some(Command::ClickThrough(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["interact", "on"])),
            Some(Command::ClickThrough(Some(true)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["click-through", "invalid"])),
            None
        );

        assert_eq!(
            Command::from_url("tinyhand://interact/off"),
            Some(Command::ClickThrough(Some(false)))
        );
        assert_eq!(
            Command::ClickThrough(None).to_wire(),
            "tappy://click-through/toggle"
        );
        assert_eq!(
            Command::ClickThrough(Some(true)).to_wire(),
            "tappy://click-through/on"
        );
        assert_eq!(
            Command::ClickThrough(Some(false)).to_wire(),
            "tappy://click-through/off"
        );
    }

    #[test]
    fn parse_presentation_cli_args() {
        let args = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            Command::from_cli_args(&args(&["hold"])),
            Some(Command::Hold(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["hold", "on"])),
            Some(Command::Hold(Some(true)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["hold", "off"])),
            Some(Command::Hold(Some(false)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["hold", "toggle"])),
            Some(Command::Hold(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["spotlight", "on"])),
            Some(Command::Spotlight(Some(true)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["eraser", "off"])),
            Some(Command::Eraser(Some(false)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["undo"])),
            Some(Command::Undo)
        );
        assert_eq!(
            Command::from_cli_args(&args(&["redo"])),
            Some(Command::Redo)
        );
        assert_eq!(
            Command::from_cli_args(&args(&["save-board"])),
            Some(Command::SaveBoard(None))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["save-board", "Demo", "Slide"])),
            Some(Command::SaveBoard(Some("Demo Slide".into())))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["load-board", "Demo", "Slide"])),
            Some(Command::LoadBoard("Demo Slide".into()))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["delete-board", "Demo", "Slide"])),
            Some(Command::DeleteBoard("Demo Slide".into()))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["TinyHand://on"])),
            Some(Command::On)
        );
        assert_eq!(Command::from_cli_args(&args(&["style", "   "])), None);
        assert_eq!(Command::from_cli_args(&args(&[])), None);
    }

    #[test]
    fn rapid_fire_ipc_preserves_all_commands_in_fifo_order() {
        let dir = temp_ipc_dir("fifo");
        let styles = vec![StyleDescriptor {
            id: "robot".into(),
            title: "Robot".into(),
            kind: StyleKind::Hand,
            ink: [0.0, 1.0, 0.5, 1.0],
        }];
        Automation::write_state_in_dir(&dir, true, "robot", true, false, false, &styles);
        assert!(dir.join("state.json").exists());

        let sent = [
            Command::Style("robot".into()),
            Command::Spotlight(Some(true)),
            Command::Type("Hello FIFO!".into()),
            Command::Clear,
        ];
        for cmd in &sent {
            assert!(Automation::send_command_in_dir(&dir, cmd));
        }

        let mut received = Vec::new();
        while let Some(cmd) = Automation::poll_command_in_dir(&dir) {
            received.push(cmd);
        }
        assert_eq!(received, sent);

        Automation::remove_state_in_dir(&dir);
        assert!(!dir.join("state.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_command_ipc_and_malformed_queue_entries_are_handled_safely() {
        let dir = temp_ipc_dir("legacy");
        // Drop a legacy single-file command
        fs::write(dir.join("command.ipc"), "tappy://undo").unwrap();
        // Drop a malformed file and a valid file into queue
        let q = dir.join("commands");
        fs::create_dir_all(&q).unwrap();
        fs::write(q.join("00000000000000000001-00000001-00000001.cmd"), "not a url").unwrap();
        fs::write(
            q.join("00000000000000000002-00000001-00000002.cmd"),
            "tappy://redo",
        )
        .unwrap();

        assert_eq!(Automation::poll_command_in_dir(&dir), Some(Command::Undo));
        assert_eq!(Automation::poll_command_in_dir(&dir), Some(Command::Redo));
        assert_eq!(Automation::poll_command_in_dir(&dir), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dead_or_invalid_pid_cleans_stale_state_file() {
        let dir = temp_ipc_dir("stale_pid");
        assert!(!is_process_alive(0));
        assert!(is_process_alive(std::process::id()));

        // PID 0 is never alive; send_command should clean stale state.json and return false.
        fs::write(dir.join("state.json"), r#"{"pid": 0, "active": true}"#).unwrap();
        assert!(!Automation::send_command_in_dir(&dir, &Command::Toggle));
        assert!(!dir.join("state.json").exists());

        // Malformed JSON should also be cleaned up and return false.
        fs::write(dir.join("state.json"), "{not valid json").unwrap();
        assert!(!Automation::send_command_in_dir(&dir, &Command::Toggle));
        assert!(!dir.join("state.json").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_spotlight_stage_and_export_commands() {
        let cases = [
            ("tappy://spotlight-shape/slit", Command::SpotlightShape(Some(SpotlightShape::Slit))),
            ("tappy://spotlight-shape/rect", Command::SpotlightShape(Some(SpotlightShape::Rect))),
            ("tappy://spotlight-shape/next", Command::SpotlightShape(None)),
            ("tappy://spotlight-pin/on", Command::SpotlightPin(Some(true))),
            ("tappy://spotlight-pin/toggle", Command::SpotlightPin(None)),
            ("tappy://add-stop/Intro%20Slide", Command::AddStop(Some("Intro Slide".into()))),
            ("tappy://add-stop", Command::AddStop(None)),
            ("tappy://next-stop", Command::NextStop),
            ("tappy://prev-stop", Command::PrevStop),
            ("tappy://clear-stops", Command::ClearStops),
            ("tappy://export-png", Command::ExportPng(None)),
        ];
        for (url, expected) in cases {
            assert_eq!(Command::from_url(url), Some(expected.clone()), "url: {url}");
            assert_eq!(Command::from_url(&expected.to_wire()), Some(expected));
        }

        // Multi-word style names and pin_spotlight aliases via CLI args.
        let args = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            Command::from_cli_args(&args(&["style", "My", "Custom", "Hand"])),
            Some(Command::Style("my custom hand".into()))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["pin_spotlight", "off"])),
            Some(Command::SpotlightPin(Some(false)))
        );
        assert_eq!(
            Command::from_cli_args(&args(&["pinspotlight", "1"])),
            Some(Command::SpotlightPin(Some(true)))
        );
    }

    #[test]
    fn missing_pid_and_non_regular_ipc_entries_are_handled_safely() {
        let dir = temp_ipc_dir("missing_pid");

        // State file missing `pid` should be cleaned up and return false.
        fs::write(dir.join("state.json"), r#"{"active": true}"#).unwrap();
        assert!(!Automation::send_command_in_dir(&dir, &Command::Toggle));
        assert!(!dir.join("state.json").exists());

        // Non-regular directory named `command.ipc` must not break polling or crash.
        fs::create_dir_all(dir.join("command.ipc")).unwrap();
        let q = dir.join("commands");
        fs::create_dir_all(&q).unwrap();
        fs::create_dir_all(q.join("00000000000000000001.cmd")).unwrap();
        fs::write(
            q.join("00000000000000000002-00000001-00000001.cmd"),
            "tappy://toggle",
        )
        .unwrap();
        assert_eq!(Automation::poll_command_in_dir(&dir), Some(Command::Toggle));

        // remove_state_in_dir must NOT delete state.json owned by another live process.
        // PID 1 is always alive on Unix (launchd / init); skip check on non-Unix.
        #[cfg(unix)]
        {
            let other_pid = if std::process::id() == 1 { 2 } else { 1 };
            if is_process_alive(other_pid) {
                fs::write(
                    dir.join("state.json"),
                    format!(r#"{{"pid": {other_pid}, "active": true}}"#),
                )
                .unwrap();
                Automation::remove_state_in_dir(&dir);
                assert!(
                    dir.join("state.json").exists(),
                    "remove_state_in_dir clobbered live PID {other_pid}'s state.json"
                );
            }
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_commands_and_processing_leftovers_are_evicted() {
        let dir = temp_ipc_dir("stale_evict");
        let q = dir.join("commands");
        fs::create_dir_all(&q).unwrap();

        let root_leftover = dir.join(".command.ipc.processing.99999.0");
        let queue_leftover = q.join(".cmd.processing.99999.1");
        let tmp_leftover = q.join(".00001.tmp");
        let stale_cmd = q.join("00000000000000000001-00000001-00000001.cmd");

        fs::write(&root_leftover, "tappy://toggle").unwrap();
        fs::write(&queue_leftover, "tappy://clear").unwrap();
        fs::write(&tmp_leftover, "partial").unwrap();
        fs::write(&stale_cmd, "tappy://toggle").unwrap();

        // Wait a tiny tick so the files are strictly older than `Duration::from_millis(1)`.
        std::thread::sleep(Duration::from_millis(15));

        assert_eq!(
            Automation::poll_command_in_dir_with_max_age(&dir, Duration::from_millis(1)),
            None
        );
        assert!(
            !root_leftover.exists(),
            "stale root .command.ipc.processing.* should be swept"
        );
        assert!(
            !queue_leftover.exists(),
            "stale queue .cmd.processing.* should be swept"
        );
        assert!(!tmp_leftover.exists(), "stale .tmp should be swept");
        assert!(!stale_cmd.exists(), "stale .cmd should be evicted and removed");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn proc_stat_detects_linux_zombies_and_dead_processes_even_with_parens_in_comm() {
        assert!(proc_stat_indicates_dead("1234 (tappy) Z 1 1234 1234 0 -1"));
        assert!(proc_stat_indicates_dead("1234 (tappy (wayland) v1) Z 1 0"));
        assert!(proc_stat_indicates_dead("999 (dead proc) X 1 0"));
        assert!(proc_stat_indicates_dead("999 (dead proc) x 1 0"));
        assert!(!proc_stat_indicates_dead("1234 (tappy) S 1 1234 1234 0 -1"));
        assert!(!proc_stat_indicates_dead("1234 (tappy (Z)) R 1 1234 1234 0 -1"));
        assert!(!proc_stat_indicates_dead(""));
        assert!(!proc_stat_indicates_dead("malformed without parens"));
    }

    #[cfg(unix)]
    #[test]
    fn ipc_reader_rejects_symlinks() {
        let dir = temp_ipc_dir("symlink");
        let real = dir.join("real.txt");
        let link = dir.join("state.json");
        fs::write(&real, r#"{"pid": 1, "active": true}"#).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        assert!(read_bounded_ipc_file(&link).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
