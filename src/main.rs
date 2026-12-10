#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use tappy::app::TappyApp;
use tappy::automation::{Automation, Command};
use winit::event_loop::EventLoop;

const HELP_TEXT: &str = "\
Tappy {VERSION}
A tiny hand on a stick that points, taps, draws, and types on your screen.

USAGE:
  tappy                                    Start Tappy in the system tray
  tappy on | off | toggle                  Turn the pointer on, off, or toggle it
  tappy clear                              Clear on-screen drawings and typed strips
  tappy style <id>                         Switch to a hand (or 'laser') and turn on
  tappy sound [on|off|toggle]              Control tap/typewriter sound
  tappy hold [on|off|toggle]               Toggle Hold mode (annotations stay on screen)
  tappy spotlight [on|off|toggle]          Toggle cursor spotlight dimming
  tappy spotlight-shape [circle|slit|rect|next] Switch Spotlight Stage shape
  tappy spotlight-pin [on|off|toggle]      Pin or unpin Spotlight in place
  tappy add-stop [caption]                 Drop a numbered Focus Stop at cursor
  tappy next-stop | prev-stop              Glide Spotlight between Focus Stops
  tappy clear-stops                        Clear all Focus Stops
  tappy export-png [path]                  Export annotations as transparent PNG
  tappy eraser [on|off|toggle]             Toggle stroke/label eraser tool
  tappy click-through [on|off|toggle]      Toggle click-through mode
  tappy undo | redo                        Undo or redo the last annotation change
  tappy save-board [name]                  Save current annotations as a named board
  tappy load-board <name>                  Load a previously saved board
  tappy delete-board <name>                Delete a saved board
  tappy type <text>                        Type text live on screen with typewriter animation
  tappy intro                              Play the live interactive capabilities showcase
  tappy settings                           Open the Settings window
  tappy tappy://...                        Run a URL automation command

OPTIONS:
  -h, --help                               Print this help message
  -V, --version                            Print version information";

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
        _ if lower.starts_with("tappy://") || lower.starts_with("tinyhand://") => {
            format!("invalid automation URL '{first}'")
        }
        _ if first.starts_with('-') => format!("unknown option '{first}'"),
        _ => format!("unknown command '{}'", args.join(" ")),
    };
    format!("Error: {detail}\nRun 'tappy --help' for usage.")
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
        // Only attach when stdout isn't already redirected (preserves `tappy -V > out.txt`).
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
    /// Acquires a per-session named kernel mutex so double-clicking `tappy.exe` never
    /// launches duplicate tray icons/hooks and stale PID reuse can never break CLI IPC.
    /// Returns `Some(guard)` if this process owns the instance, or `None` if already running.
    fn try_acquire() -> Option<Self> {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name: Vec<u16> = "Local\\Tappy.SingleInstance.v1\0"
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

#[cfg(unix)]
struct SingleInstanceGuard(Option<std::fs::File>);

#[cfg(unix)]
impl SingleInstanceGuard {
    /// Acquires a non-blocking exclusive kernel advisory `flock` on `<app_data_dir>/instance.lock`
    /// so rapid Hyprland keybind launches or duplicate autostart invocations never race to spawn
    /// two daemon instances. The kernel releases the lock automatically on exit or crash (`SIGKILL`).
    ///
    /// Returns `Some(guard)` if this process owns the instance (or if locking is unavailable on
    /// the backing filesystem, in which case `guard.is_locked()` is `false`), or `None` when
    /// another live instance already holds the lock.
    fn try_acquire() -> Option<Self> {
        Self::try_acquire_in_dir(&tappy::preferences::Preferences::app_data_dir())
    }

    fn try_acquire_in_dir(dir: &std::path::Path) -> Option<Self> {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        use std::os::unix::io::AsRawFd;

        if let Err(e) = std::fs::create_dir_all(dir) {
            log::warn!("Failed to create app data dir {:?} for instance lock: {e}", dir);
            return Some(Self(None));
        }
        let lock_path = dir.join("instance.lock");
        let file = match std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .open(&lock_path)
        {
            Ok(f) => f,
            Err(e) => {
                log::warn!("Failed to open instance lock {:?}: {e}", lock_path);
                return Some(Self(None));
            }
        };
        let _ = std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o600));

        // POSIX/BSD/Linux `LOCK_EX | LOCK_NB` (`0x02 | 0x04`).
        const LOCK_EX: i32 = 2;
        const LOCK_NB: i32 = 4;
        extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }

        loop {
            let res = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
            if res == 0 {
                return Some(Self(Some(file)));
            }
            let err = std::io::Error::last_os_error();
            match err.kind() {
                std::io::ErrorKind::Interrupted => continue,
                std::io::ErrorKind::WouldBlock => return None,
                _ => {
                    log::warn!("flock unavailable on {:?} ({err}); continuing without lock", lock_path);
                    return Some(Self(None));
                }
            }
        }
    }

    fn is_locked(&self) -> bool {
        self.0.is_some()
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
            println!("Tappy {}", env!("CARGO_PKG_VERSION"));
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
            // Another Tappy instance is already running in this Windows session:
            // forward the CLI command (or toggle on plain re-launch) and exit cleanly.
            let forward = startup_cmd.unwrap_or(Command::Toggle);
            if !Automation::send_command_to_running(&forward) {
                let _ = Automation::enqueue_command(&forward);
            }
            return;
        }
    };

    #[cfg(unix)]
    let _single_instance = match SingleInstanceGuard::try_acquire() {
        Some(guard) => {
            if !guard.is_locked() {
                if let Some(ref cmd) = startup_cmd {
                    if Automation::send_command_to_running(cmd) {
                        return;
                    }
                }
            }
            guard
        }
        None => {
            // Another Tappy instance is already running (or still starting up before writing
            // `state.json`): forward the CLI command (or toggle on plain re-launch) and exit.
            let forward = startup_cmd.unwrap_or(Command::Toggle);
            if !Automation::send_command_to_running(&forward) {
                let _ = Automation::enqueue_command(&forward);
            }
            return;
        }
    };

    #[cfg(not(any(target_os = "windows", unix)))]
    if let Some(ref cmd) = startup_cmd {
        if Automation::send_command_to_running(cmd) {
            return;
        }
    }

    let mut builder = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        let show_dock = tappy::preferences::Preferences::load().show_dock_icon;
        let policy = if show_dock {
            ActivationPolicy::Regular
        } else {
            ActivationPolicy::Accessory
        };
        builder.with_activation_policy(policy);
        builder.with_activate_ignoring_other_apps(false);
    }

    let event_loop = match builder.build() {
        Ok(el) => el,
        Err(e) => {
            log::error!("Failed to initialize windowing event loop: {e}");
            eprintln!("Error: Failed to initialize display event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = TappyApp::new(startup_cmd);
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
        assert_eq!(parse_cli(&s(&["intro"])), CliAction::StartApp(Some(Command::Intro)));
        assert_eq!(
            parse_cli(&s(&["tappy://intro"])),
            CliAction::StartApp(Some(Command::Intro))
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
            s(&["tappy://bogus"]),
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
            "intro",
            "settings",
            "--version",
            "--help",
        ] {
            assert!(help.contains(token), "help text missing '{token}'");
        }
    }

    #[cfg(unix)]
    #[test]
    fn unix_single_instance_flock_enforces_mutual_exclusion_and_releases_on_drop() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "tappy_lock_test_{}_{}",
            std::process::id(),
            nanos
        ));

        let first = SingleInstanceGuard::try_acquire_in_dir(&dir)
            .expect("first instance should acquire flock");
        assert!(first.is_locked());

        // Second open file description in the same directory must see EWOULDBLOCK (`None`).
        assert!(SingleInstanceGuard::try_acquire_in_dir(&dir).is_none());

        drop(first);

        // Once the first guard drops, a subsequent instance acquires cleanly.
        let second = SingleInstanceGuard::try_acquire_in_dir(&dir)
            .expect("lock should be released after first guard drops");
        assert!(second.is_locked());
        drop(second);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
