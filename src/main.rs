#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use tinytypehand::app::TinyTypeHandApp;
use tinytypehand::automation::{Automation, Command};
use winit::event_loop::EventLoop;

const HELP_TEXT: &str = "\
TinyTypeHand {VERSION}
A tiny hand on a stick that points, taps, draws, and types on your screen.

USAGE:
  tinytypehand                                    Start TinyTypeHand in the system tray
  tinytypehand on | off | toggle                  Turn the pointer on, off, or toggle it
  tinytypehand clear                              Clear on-screen drawings and typed strips
  tinytypehand style <id>                         Switch to a hand (or 'laser') and turn on
  tinytypehand sound [on|off|toggle]              Control tap/typewriter sound
  tinytypehand hold [on|off|toggle]               Toggle Hold mode (annotations stay on screen)
  tinytypehand spotlight [on|off|toggle]          Toggle cursor spotlight dimming
  tinytypehand spotlight-shape [circle|slit|rect|next] Switch Spotlight Stage shape
  tinytypehand spotlight-pin [on|off|toggle]      Pin or unpin Spotlight in place
  tinytypehand add-stop [caption]                 Drop a numbered Focus Stop at cursor
  tinytypehand next-stop | prev-stop              Glide Spotlight between Focus Stops
  tinytypehand clear-stops                        Clear all Focus Stops
  tinytypehand export-png [path]                  Export annotations as transparent PNG
  tinytypehand eraser [on|off|toggle]             Toggle stroke/label eraser tool
  tinytypehand click-through [on|off|toggle]      Toggle click-through mode
  tinytypehand undo | redo                        Undo or redo the last annotation change
  tinytypehand save-board [name]                  Save current annotations as a named board
  tinytypehand load-board <name>                  Load a previously saved board
  tinytypehand delete-board <name>                Delete a saved board
  tinytypehand type <text>                        Type text live on screen with typewriter animation
  tinytypehand settings                           Open the Settings window
  tinytypehand tinytypehand://...                 Run a URL automation command

OPTIONS:
  -h, --help                                      Print this help message
  -V, --version                                   Print version information";

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    Help,
    Version,
    StartApp(Option<Command>),
    Invalid(String),
}

fn help_text() -> String {
    HELP_TEXT.replace("{VERSION}", env!("CARGO_PKG_VERSION"))
}

fn format_cli_error(args: &[String]) -> String {
    let first = args.first().map(|s| s.as_str()).unwrap_or("");
    let lower = first.to_lowercase();
    let detail = match lower.as_str() {
        "style" => "missing required argument: style <id>".to_string(),
        "type" => "missing required argument: type <text>".to_string(),
        "load-board" | "load_board" | "loadboard" => {
            "missing required argument: load-board <name>".to_string()
        }
        "delete-board" | "delete_board" | "deleteboard" => {
            "missing required argument: delete-board <name>".to_string()
        }
        "sound" => format!(
            "invalid sound mode '{}'; expected 'on', 'off', or 'toggle'",
            args.get(1).map(|s| s.as_str()).unwrap_or("")
        ),
        "spotlight-shape" | "spotlight_shape" | "spotlightshape" => format!(
            "invalid spotlight shape '{}'; expected 'circle', 'slit', 'rect', or 'next'",
            args.get(1).map(|s| s.as_str()).unwrap_or("")
        ),
        "hold"
        | "spotlight"
        | "spotlight-pin"
        | "spotlight_pin"
        | "spotlightpin"
        | "pin-spotlight"
        | "eraser"
        | "click-through"
        | "click_through"
        | "clickthrough" => {
            format!(
                "invalid {lower} mode '{}'; expected 'on', 'off', or 'toggle'",
                args.get(1).map(|s| s.as_str()).unwrap_or("")
            )
        }
        _ if first.starts_with("tinytypehand://") || first.starts_with("tinyhand://") => {
            format!("invalid automation URL '{first}'")
        }
        _ if first.starts_with('-') => format!("unknown option '{first}'"),
        _ => format!("unknown command '{}'", args.join(" ")),
    };
    format!("Error: {detail}\nRun 'tinytypehand --help' for usage.")
}

fn parse_cli(raw_args: &[String]) -> CliAction {
    // Filter macOS LaunchServices process serial number flag (`-psn_0_...`) when launched from Finder.
    let args: Vec<String> = raw_args
        .iter()
        .filter(|a| !a.starts_with("-psn_"))
        .cloned()
        .collect();

    let Some(first) = args.first() else {
        return CliAction::StartApp(None);
    };

    match first.as_str() {
        "-h" | "--help" | "help" => return CliAction::Help,
        "-V" | "--version" | "version" => return CliAction::Version,
        _ => {}
    }

    if let Some(cmd) = Command::from_cli_args(&args) {
        CliAction::StartApp(Some(cmd))
    } else {
        CliAction::Invalid(format_cli_error(&args))
    }
}

#[cfg(all(target_os = "windows", not(debug_assertions)))]
fn attach_parent_console_if_needed() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    unsafe {
        // Only attach when stdout isn't already redirected (preserves `tinytypehand -V > out.txt`).
        let h_out = GetStdHandle(STD_OUTPUT_HANDLE);
        if h_out.is_null() || h_out == INVALID_HANDLE_VALUE {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(target_os = "windows")]
struct SingleInstanceGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(target_os = "windows")]
impl SingleInstanceGuard {
    /// Acquires a per-session named kernel mutex so double-clicking `tinytypehand.exe` never
    /// launches duplicate tray icons/hooks and stale PID reuse can never break CLI IPC.
    /// Returns `Some(guard)` if this process owns the instance, or `None` if already running.
    fn try_acquire() -> Option<Self> {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name: Vec<u16> = "Local\\TinyTypeHand.SingleInstance.v1\0"
            .encode_utf16()
            .collect();
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if handle.is_null() {
                return Some(Self(std::ptr::null_mut()));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self(handle))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let action = parse_cli(&args);

    // Attach to the parent terminal ONLY for short-lived CLI output (`--help`, `--version`,
    // parse errors), never for long-lived GUI launches.
    #[cfg(all(target_os = "windows", not(debug_assertions)))]
    if matches!(
        action,
        CliAction::Help | CliAction::Version | CliAction::Invalid(_)
    ) {
        attach_parent_console_if_needed();
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let startup_cmd = match action {
        CliAction::Help => {
            println!("{}", help_text());
            return;
        }
        CliAction::Version => {
            println!("TinyTypeHand {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        CliAction::Invalid(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
        CliAction::StartApp(cmd) => cmd,
    };

    #[cfg(target_os = "windows")]
    let _single_instance = match SingleInstanceGuard::try_acquire() {
        Some(guard) => guard,
        None => {
            // Another TinyTypeHand instance is already running in this Windows session:
            // forward the CLI command (or toggle on plain re-launch) and exit cleanly.
            let forward = startup_cmd.unwrap_or(Command::Toggle);
            if !Automation::send_command_to_running(&forward) {
                let _ = Automation::enqueue_command(&forward);
            }
            return;
        }
    };

    #[cfg(not(target_os = "windows"))]
    if let Some(ref cmd) = startup_cmd {
        if Automation::send_command_to_running(cmd) {
            return;
        }
    }

    let mut builder = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }

    let event_loop = builder.build().expect("create winit event loop");
    let mut app = TinyTypeHandApp::new(startup_cmd);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("Event loop error: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn cli_help_and_version_flags() {
        assert_eq!(parse_cli(&s(&["-h"])), CliAction::Help);
        assert_eq!(parse_cli(&s(&["--help"])), CliAction::Help);
        assert_eq!(parse_cli(&s(&["-V"])), CliAction::Version);
        assert_eq!(parse_cli(&s(&["--version"])), CliAction::Version);
        assert_eq!(parse_cli(&s(&[])), CliAction::StartApp(None));
        // macOS Finder launch arg is ignored cleanly.
        assert_eq!(parse_cli(&s(&["-psn_0_12345"])), CliAction::StartApp(None));
    }

    #[test]
    fn cli_parses_all_commands_including_type_with_flag_like_text() {
        assert_eq!(
            parse_cli(&s(&["hold", "on"])),
            CliAction::StartApp(Some(Command::Hold(Some(true))))
        );
        assert_eq!(
            parse_cli(&s(&["spotlight"])),
            CliAction::StartApp(Some(Command::Spotlight(None)))
        );
        assert_eq!(
            parse_cli(&s(&["eraser", "off"])),
            CliAction::StartApp(Some(Command::Eraser(Some(false))))
        );
        assert_eq!(
            parse_cli(&s(&["click-through"])),
            CliAction::StartApp(Some(Command::ClickThrough(None)))
        );
        assert_eq!(
            parse_cli(&s(&["click-through", "on"])),
            CliAction::StartApp(Some(Command::ClickThrough(Some(true))))
        );
        assert_eq!(
            parse_cli(&s(&["click-through", "off"])),
            CliAction::StartApp(Some(Command::ClickThrough(Some(false))))
        );
        assert_eq!(
            parse_cli(&s(&["click-through", "toggle"])),
            CliAction::StartApp(Some(Command::ClickThrough(None)))
        );
        assert_eq!(parse_cli(&s(&["undo"])), CliAction::StartApp(Some(Command::Undo)));
        assert_eq!(parse_cli(&s(&["redo"])), CliAction::StartApp(Some(Command::Redo)));
        assert_eq!(
            parse_cli(&s(&["save-board", "Slide", "1"])),
            CliAction::StartApp(Some(Command::SaveBoard(Some("Slide 1".into()))))
        );
        assert_eq!(
            parse_cli(&s(&["load-board", "Slide", "1"])),
            CliAction::StartApp(Some(Command::LoadBoard("Slide 1".into())))
        );
        assert_eq!(
            parse_cli(&s(&["delete-board", "Slide", "1"])),
            CliAction::StartApp(Some(Command::DeleteBoard("Slide 1".into())))
        );
        assert_eq!(
            parse_cli(&s(&["type", "--help", "me"])),
            CliAction::StartApp(Some(Command::Type("--help me".into())))
        );
    }

    #[test]
    fn cli_rejects_unknown_and_incomplete_commands() {
        for bad in [
            s(&["--unknown"]),
            s(&["bogus"]),
            s(&["style"]),
            s(&["type"]),
            s(&["load-board"]),
            s(&["delete-board"]),
            s(&["hold", "maybe"]),
            s(&["click-through", "maybe"]),
            s(&["sound", "loud"]),
            s(&["tinytypehand://bogus"]),
        ] {
            assert!(
                matches!(parse_cli(&bad), CliAction::Invalid(_)),
                "expected invalid for {bad:?}"
            );
        }
    }

    #[test]
    fn help_text_covers_all_commands() {
        let help = help_text();
        for token in [
            "on | off | toggle",
            "clear",
            "style <id>",
            "sound",
            "hold",
            "spotlight",
            "eraser",
            "click-through [on|off|toggle]",
            "undo",
            "redo",
            "save-board",
            "load-board",
            "delete-board",
            "type <text>",
            "settings",
            "--version",
            "--help",
        ] {
            assert!(help.contains(token), "help text missing '{token}'");
        }
    }
}
