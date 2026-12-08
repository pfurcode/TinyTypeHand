# TinyTypeHand

**A tiny hand on a stick that points, taps, draws, and types live on your screen.**

TinyTypeHand is a cross-platform Rust screen pointer, annotation, and mechanical typewriter overlay inspired by [TinyHand](https://github.com/nilbuild/tinyhand). Built with pure Rust (`winit` + `wgpu` + `egui` + `tray-icon` + `global-hotkey` + `rodio`), it runs natively on **macOS**, **Linux**, and **Windows**.

---

## Features

- **36 Built-in Hand Pointers + Laser Dot + Custom PNGs** — Automatic alpha-channel geometry measurement (hand, wrist, rod, and tip) so custom PNG hands align naturally on the stick.
- **120 Hz GPU-Accelerated Transparent Overlay** — Rendered with `wgpu` featuring spring-like grip follow, tap press animation, and soft drop shadow.
- **Live Mechanical Typewriter Overlay** — Just start typing while the pointer is active to stamp bold mechanical text strips right at the cursor, complete with carriage recoil, subtle typebar jitter, impact sparks, auto-stacking, and typewriter audio.
- **Tap & Draw Annotations** — Clicks are intercepted so nothing underneath gets accidentally triggered; hold and drag to draw smooth quadratic-curve ink strokes, or hold **⌘** (macOS) / **Ctrl** (Linux & Windows) while dragging to snap an arrowhead.
- **Click-Through / Interact Mode** — Hold `Option` / `Alt` (configurable) or double-tap **Shift** to pass clicks straight through to apps underneath.
- **Floating Dark-Glass Toolbar** — Auto-reveals at the bottom center of the active display to switch pinned hands, pick ink colors, toggle tap sounds, open Settings, or exit.
- **15 Tap Sound Effects** — Played on a dedicated non-blocking `rodio` audio thread.
- **System Tray & Global Hotkeys** — Always a keystroke away (`Ctrl+Alt+H` toggle, `Ctrl+Alt+X` clear, `Esc` cancel/clear & exit).
- **CLI & URL Automation** — Control a running instance from scripts, window-manager keybinds, or stream decks via CLI commands, `tinytypehand://` URLs, and `state.json` mirroring.

---

## Controls

| Action | Control |
| --- | --- |
| Toggle pointer on / off | `Ctrl+Alt+H` (customizable) or click tray icon |
| Tap | Left-click |
| Draw freehand ink | Click and drag |
| Draw arrow | Hold `⌘` (macOS) / `Ctrl` (Linux & Windows) + drag |
| Live typewriter | Just start typing while active |
| Clear ink & typed strips | `Ctrl+Alt+X` |
| Pass clicks through (temporary) | Hold `Option` (macOS) / `Alt` (Linux & Windows) |
| Toggle click-through lock | Double-tap `Shift` |
| Cancel typing / Exit overlay | `Esc` |

---

## Installation & Build

Requires [Rust](https://rustup.rs/) (stable toolchain).

### Arch Linux / Omarchy

Install the required system libraries first:

```sh
sudo pacman -S --needed base-devel pkgconf gtk3 libayatana-appindicator alsa-lib libxdo vulkan-icd-loader
```

Then clone and build:

```sh
git clone https://github.com/pfurcode/TinyTypeHand.git
cd TinyTypeHand
cargo build --release
```

Run directly or install into `~/.cargo/bin`:

```sh
cargo run --release
# or install globally:
cargo install --path .
```

### macOS & Windows

```sh
git clone https://github.com/pfurcode/TinyTypeHand.git
cd TinyTypeHand
cargo run --release
```

---

## CLI & Automation

If TinyTypeHand is already running, CLI commands forward straight to the live instance over IPC; otherwise they launch TinyTypeHand with that command.

```sh
tinytypehand                          # Start in the system tray
tinytypehand toggle                   # Turn pointer on or off
tinytypehand on                       # Turn pointer on
tinytypehand off                      # Turn pointer off
tinytypehand clear                    # Clear on-screen ink and typed strips
tinytypehand style robot              # Switch to a hand (or 'laser') and turn on
tinytypehand sound toggle             # Toggle tap sound (on | off | toggle)
tinytypehand type "Hello, world!"     # Auto-type a phrase with typewriter animation
tinytypehand settings                 # Open the Settings window
tinytypehand tinytypehand://toggle    # URL-style command (tinyhand:// also supported)
```

Live state is mirrored to `state.json` inside the platform's local app-data directory (e.g. `~/.local/share/tinytypehand/state.json` on Linux, `~/Library/Application Support/dev.tinytypehand.TinyTypeHand/state.json` on macOS).

---

## Platform Notes

- **macOS**: Grant **Accessibility** permission when prompted so TinyTypeHand can intercept clicks (`CGEventTap`) and hide the system cursor cleanly.
- **Linux (X11 / Wayland / Omarchy)**:
  - On **X11**, TinyTypeHand uses `XFixes` cursor hiding, `XShape` input pass-through, and pointer polling.
  - On **Wayland** (including **Hyprland / Omarchy**), TinyTypeHand runs in best-effort overlay mode; you can also force XWayland with `WINIT_UNIX_BACKEND=x11 tinytypehand` if you want X11 input-shape behavior, and bind `tinytypehand toggle` / `tinytypehand clear` directly in your Hyprland `bindings.conf`.
- **Windows**: Uses `WH_MOUSE_LL` / `WH_KEYBOARD_LL` hooks and `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST` overlay windows.

---

## License & Attribution

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Hand artwork, menu bar icons, tap sound effects, and original pointer kinematics are derived from [nilbuild/tinyhand](https://github.com/nilbuild/tinyhand) (MIT License, Copyright © 2026 Kamran Ahmed).
