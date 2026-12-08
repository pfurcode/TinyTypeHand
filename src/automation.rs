use crate::pointer_style::StyleDescriptor;
use crate::preferences::Preferences;
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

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
    Settings,
    Type(String),
}

impl Command {
    /// Parses a `tinytypehand://...` or `tinyhand://...` URL into a `Command`.
    pub fn from_url(raw: &str) -> Option<Self> {
        let lower = raw.trim();
        let rest = lower
            .strip_prefix("tinytypehand://")
            .or_else(|| lower.strip_prefix("tinyhand://"))?;
        if let Some(text) = rest.strip_prefix("type/") {
            let decoded = percent_decode(text);
            if !decoded.is_empty() {
                return Some(Self::Type(decoded));
            }
            return None;
        }
        let mut parts = rest.split('/').filter(|s| !s.is_empty());
        let cmd = parts.next()?.to_lowercase();
        let arg = parts.next().map(|s| s.to_string());
        Self::from_parts(&cmd, arg.as_deref())
    }

    /// Parses CLI args (after program name) into a `Command`.
    pub fn from_cli_args(args: &[String]) -> Option<Self> {
        let first = args.first()?;
        if first.starts_with("tinytypehand://") || first.starts_with("tinyhand://") {
            return Self::from_url(first);
        }
        let cmd = first.to_lowercase();
        if cmd == "type" {
            let joined = args[1..].join(" ");
            if !joined.is_empty() {
                return Some(Self::Type(joined));
            }
            return None;
        }
        let arg = args.get(1).map(|s| s.as_str());
        Self::from_parts(&cmd, arg)
    }

    fn from_parts(cmd: &str, arg: Option<&str>) -> Option<Self> {
        match cmd {
            "on" => Some(Self::On),
            "off" => Some(Self::Off),
            "toggle" => Some(Self::Toggle),
            "clear" => Some(Self::Clear),
            "settings" => Some(Self::Settings),
            "style" => arg.map(|s| Self::Style(s.to_lowercase())),
            "sound" => match arg.map(|s| s.to_lowercase()).as_deref() {
                Some("on") => Some(Self::SoundOn),
                Some("off") => Some(Self::SoundOff),
                Some("toggle") | None => Some(Self::SoundToggle),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn to_wire(&self) -> String {
        match self {
            Self::On => "tinytypehand://on".into(),
            Self::Off => "tinytypehand://off".into(),
            Self::Toggle => "tinytypehand://toggle".into(),
            Self::Clear => "tinytypehand://clear".into(),
            Self::Style(id) => format!("tinytypehand://style/{id}"),
            Self::SoundOn => "tinytypehand://sound/on".into(),
            Self::SoundOff => "tinytypehand://sound/off".into(),
            Self::SoundToggle => "tinytypehand://sound/toggle".into(),
            Self::Settings => "tinytypehand://settings".into(),
            Self::Type(text) => format!("tinytypehand://type/{}", percent_encode(text)),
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

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Serialize)]
struct StateFile<'a> {
    pid: u32,
    active: bool,
    style: &'a str,
    #[serde(rename = "soundOn")]
    sound_on: bool,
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

    pub fn write_state(active: bool, style_id: &str, sound_on: bool, styles: &[StyleDescriptor]) {
        let state = StateFile {
            pid: std::process::id(),
            active,
            style: style_id,
            sound_on,
            styles: styles
                .iter()
                .map(|s| StyleEntry {
                    id: &s.id,
                    name: &s.title,
                    kind: s.kind.as_str(),
                })
                .collect(),
        };
        let path = Self::state_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn remove_state() {
        let _ = fs::remove_file(Self::state_path());
    }

    /// Sends a command to an already-running instance if one appears active.
    pub fn send_command_to_running(cmd: &Command) -> bool {
        let state_path = Self::state_path();
        let Ok(content) = fs::read_to_string(&state_path) else {
            return false;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else {
            return false;
        };
        let Some(pid) = val.get("pid").and_then(|v| v.as_u64()) else {
            return false;
        };
        if !is_process_alive(pid as u32) {
            return false;
        }
        let cmd_path = Self::command_path();
        if let Some(dir) = cmd_path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        fs::write(&cmd_path, cmd.to_wire()).is_ok()
    }

    /// Polls and consumes any pending IPC command dropped by another CLI invocation.
    pub fn poll_command() -> Option<Command> {
        let path = Self::command_path();
        if !path.exists() {
            return None;
        }
        let content = fs::read_to_string(&path).ok()?;
        let _ = fs::remove_file(&path);
        Command::from_url(&content)
    }
}

fn is_process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // `kill(pid, 0)` checks existence without sending a signal.
        extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        unsafe { kill(pid as i32, 0) == 0 }
    }
    #[cfg(windows)]
    {
        let _ = pid;
        // On Windows, if state.json exists, assume running (cleaned up on normal exit).
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_urls() {
        assert_eq!(Command::from_url("tinyhand://toggle"), Some(Command::Toggle));
        assert_eq!(
            Command::from_url("tinytypehand://style/robot"),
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
    }
}
