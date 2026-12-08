use tinytypehand::app::TinyTypeHandApp;
use tinytypehand::automation::{Automation, Command};
use winit::event_loop::EventLoop;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "TinyTypeHand {}\n\
             A tiny hand on a stick that points, taps, draws, and types on your screen.\n\n\
             USAGE:\n  \
               tinytypehand                     Start TinyTypeHand in the system tray\n  \
               tinytypehand on | off | toggle   Turn the pointer on, off, or toggle it\n  \
               tinytypehand clear               Clear on-screen drawings and typed strips\n  \
               tinytypehand style <id>          Switch to a hand (or 'laser') and turn on\n  \
               tinytypehand sound <on|off|toggle>\n  \
               tinytypehand type <text>         Type text live on screen with typewriter animation\n  \
               tinytypehand settings            Open the Settings window\n  \
               tinytypehand tinytypehand://...  Run a URL automation command",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    let startup_cmd = Command::from_cli_args(&args);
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
