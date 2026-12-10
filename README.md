<p align="center">
  <img src="assets/app_icon.png" alt="Tappy icon" width="88" />
</p>

<h1 align="center">Tappy</h1>

<p align="center">
  <strong>A tiny hand on a stick that points, taps, draws, and types live on your screen.</strong>
</p>

<p align="center">
  <img src="assets/screenshots/hero-overlay.png" alt="Tappy live overlay with lavender hand pointer, tap ripple, translucent highlighter, smart-shape callout box, mechanical typewriter strip, and floating dark-glass toolbar" width="100%" />
</p>

Tappy is a cross-platform Rust screen pointer, annotation, and mechanical typewriter overlay inspired by [TinyHand](https://github.com/nilbuild/tinyhand). Built with pure Rust (`winit` + `wgpu` + `egui` + `tray-icon` + `global-hotkey` + `rodio`), it runs natively on **macOS**, **Linux**, and **Windows**.

---

## Spotlight Stage & Focus Stops

Pin a Circle, Reading Slit, or Rounded Box spotlight in place, drop numbered **Focus Stops**, and press `Tab` / `⇧Tab` to glide between them while your pointer stays free to annotate.

<p align="center">
  <img src="assets/screenshots/spotlight-stage.png" alt="Tappy Spotlight Stage with pinned rounded-box spotlight, numbered focus stops, robot hand pointer, typewriter callout, and open Stage toolbar tray" width="100%" />
</p>

---

## Features

- **36 Built-in Hand Pointers + Laser Dot + Custom PNGs** — Automatic alpha-channel geometry measurement (hand, wrist, rod, and tip) so custom PNG hands align naturally on the stick.
- **120 Hz GPU-Accelerated Transparent Overlay** — Rendered with `wgpu` featuring spring-like grip follow, tap press animation, and soft drop shadow.
- **Tap & Draw Annotations + Smart Shapes & Translucent Highlighter** — Clicks are intercepted with optional expanding SDF **Tap Ripples**; hold and drag for smooth quadratic-curve ink strokes, hold **Shift** for angle-snapped straight lines, **⌘/Ctrl** for arrows, **Shift+⌘/Ctrl** for crisp callout boxes, pause briefly mid-stroke for **Smart Shapes** (auto-snaps lines, circles, ovals, and boxes), or toggle **Highlighter mode** and tune pen thickness (`S`/`M`/`L`/`XL`).
- **Spotlight Stage (Circle, Reading Slit, Box, Pin & Guided Focus Stops)** — Spring-animated GPU Spotlight dimmer with subtle luminous rim, live **scroll-to-resize** (`Shift+Scroll` for opacity), **Circle / Reading Slit / Rounded Box** shapes, **Pin-in-place** so your hand can move freely to point & draw, and numbered **Focus Stops** (`⌘D` / `Ctrl+D` to drop, `Tab` / `Shift+Tab` to smoothly glide from stop to stop, saved inside Boards!).
- **Live Mechanical Typewriter Overlay** — Right-click empty space (or start typing directly) while the pointer is active to stamp bold mechanical text strips right at the cursor, complete with carriage recoil, subtle typebar jitter, impact sparks, configurable text scale (`S`/`M`/`L`), `⌘/Ctrl+drag` strip repositioning, `Shift+Enter` pinning, auto-stacking, and typewriter audio.
- **Hold / Pin Mode, Per-Monitor Canvases & PNG Export** — Pin all drawings and typed strips, preserve annotations independently per display across multi-monitor setups, save/restore named **Boards** (including Focus Stops), and export crisp **transparent PNGs** with one click.
- **Stealth Toolbar & Zero-Conflict Presentation Shortcuts** — Optionally hide the floating dark-glass toolbar from Zoom/OBS screen capture (`Settings → Appearance`), and toggle Spotlight (`⌘L`/`Ctrl+L`), Highlighter (`⌘H`/`Ctrl+H`), Hold (`⌘P`/`Ctrl+P`), Eraser (`⌘E`/`Ctrl+E`), Pin Spotlight (`⌘K`/`Ctrl+K`), Spotlight Shape (`⌘G`/`Ctrl+G`), Focus Stops (`⌘D`/`Ctrl+D`, `Tab`), Pen Size (`⌘[`/`⌘]`), and pinned hands (`⌘1..6`) without interrupting typing.
- **Quick Phrases** — Configure reusable on-demand phrases in **Settings → Presentation** and stamp them with one click from the floating toolbar using the live mechanical typewriter.
- **Click-Through / Interact Mode** — Hold `Option` / `Alt` (configurable) or double-tap **Shift** to pass clicks straight through to apps underneath.
- **Floating Dark-Glass Toolbar** — Auto-reveals at the bottom center of the active display to switch pinned hands, pick ink colors, toggle Highlighter, Eraser, Hold, Spotlight, Undo/Redo, Clear, Boards, Quick Phrases, tap sounds, Settings, or exit.
- **15 Tap Sound Effects** — Played on a dedicated non-blocking `rodio` audio thread.
- **System Tray & Global Hotkeys** — Always a keystroke away (`Ctrl+Alt+H` toggle, `Ctrl+Alt+X` clear, `Esc` cancel/clear & exit), plus tray toggles for Hold Annotations, Cursor Spotlight, and Save Current Board.
- **CLI & URL Automation** — Control a running instance from scripts, window-manager keybinds, or stream decks via CLI commands, `tappy://` URLs, and `state.json` mirroring.

---

## Controls

| Action | Control |
| --- | --- |
| Toggle pointer on / off | `Ctrl+Alt+H` (customizable) or click tray icon |
| Tap | Left-click |
| Draw freehand ink / highlighter | Click and drag |
| Draw straight line / callout box | `Shift` + drag (straight line) · `Shift` + `⌘` / `Ctrl` + drag (box) · Pause mid-stroke for Smart Shapes |
| Move a typed strip | Hold `⌘` (macOS) / `Ctrl` (Linux & Windows) + drag strip |
| Spotlight Stage controls | `⌘L`/`Ctrl+L` toggle · Scroll resize · `Shift+Scroll` dim · `⌘G`/`Ctrl+G` shape · `⌘K`/`Ctrl+K` pin · `⌘D`/`Ctrl+D` drop stop · `Tab` / `⇧Tab` glide between stops |
| Quick mode & style chords | `⌘H`/`Ctrl+H` Highlighter · `⌘P`/`Ctrl+P` Hold · `⌘E`/`Ctrl+E` Eraser · `⌘[`/`⌘]` Pen thickness · `⌘1..6`/`Ctrl+1..6` Pinned hands |
| Live typewriter | Right-click empty space to arm (or start typing) · `Enter` new line, `⇧Enter` / `⌘Enter` (or `Shift+Enter` / `Ctrl+Enter`) pin strip, `Backspace` delete |
| Delete single stroke or typed strip | Right-click on it (or use the Eraser tool) |
| Undo / Redo | `⌘Z` / `⇧⌘Z` (macOS) · `Ctrl+Z` / `Ctrl+Shift+Z` (Linux & Windows) |
| Save current board | `⌘S` (macOS) / `Ctrl+S` (Linux & Windows) or Boards tray |
| Clear all ink & typed strips | `Ctrl+Alt+X` (global) · `⌘⌫` (macOS) / `Ctrl+Backspace` (Windows) while active |
| Pass clicks through (temporary) | Hold `Option` (macOS) / `Alt` (Linux & Windows) |
| Toggle click-through lock | Double-tap `Shift` |
| Cancel typing / Exit overlay | `Esc` |

---

## Installation & Build

Requires [Rust](https://rustup.rs/) (stable toolchain).

### Arch Linux / Omarchy

Install the required system libraries first:

```sh
sudo pacman -S --needed base-devel pkgconf gtk3 libayatana-appindicator alsa-lib libxkbcommon vulkan-icd-loader
```

Then clone and build:

```sh
git clone https://github.com/pfurcode/tappy.git
cd tappy
cargo build --release
```

Run directly or install into `~/.cargo/bin`:

```sh
cargo run --release
# or install globally:
cargo install --path .
```

For **Hyprland / Omarchy** (Wayland), Tappy auto-injects its floating/transparent window rules over Hyprland IPC on startup. To add persistent `Super+Alt+H` / `Super+Alt+X` / `Super+Alt+C` keybinds and autostart:

- **Lua-config Hyprland (`hyprland.lua`):**
  ```sh
  cp hypr/tappy.lua ~/.config/hypr/tappy.lua
  echo 'dofile((os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")) .. "/hypr/tappy.lua")' >> ~/.config/hypr/hyprland.lua
  hyprctl reload
  ```
- **Hyprlang Hyprland (`hyprland.conf`, Hyprland 0.53+):**
  ```sh
  cp hypr/tappy.conf ~/.config/hypr/tappy.conf
  echo 'source = ~/.config/hypr/tappy.conf' >> ~/.config/hypr/hyprland.conf
  hyprctl reload
  ```

### macOS & Windows

On **Windows**, install the [Visual Studio C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (MSVC toolchain) and [Rust](https://rustup.rs/), then run:

```sh
git clone https://github.com/pfurcode/tappy.git
cd tappy
cargo run --release
```

> **Windows packaging note:** When copying `target/release/tappy.exe` to another folder, keep the `assets/` directory next to `tappy.exe` so built-in hands, tray icons, and tap sounds are found automatically.

---

## CLI & Automation

If Tappy is already running, CLI commands forward straight to the live instance over IPC; otherwise they launch Tappy with that command.

```sh
tappy                          # Start in the system tray
tappy toggle                   # Turn pointer on or off
tappy on                       # Turn pointer on
tappy off                      # Turn pointer off
tappy clear                    # Clear on-screen ink and typed strips
tappy hold [on|off|toggle]          # Pin/hold drawings & typed text on screen
tappy spotlight [on|off|toggle]     # Toggle cursor spotlight focus dimmer
tappy spotlight-shape [circle|slit|rect|next] # Switch Spotlight Stage shape
tappy spotlight-pin [on|off|toggle] # Pin or unpin Spotlight in place
tappy add-stop [caption]            # Drop a numbered Focus Stop at cursor
tappy next-stop                     # Glide Spotlight to next Focus Stop
tappy prev-stop                     # Glide Spotlight to previous Focus Stop
tappy clear-stops                   # Clear all Focus Stops
tappy export-png [path]             # Export current ink & text as transparent PNG
tappy eraser [on|off|toggle]        # Toggle selective eraser mode
tappy click-through [on|off|toggle] # Toggle click-through / interact mode (alias: interact)
tappy undo                          # Undo last stroke or typed strip
tappy redo                          # Redo last undone annotation
tappy save-board [name]             # Save current annotations as a named board
tappy load-board <name>             # Restore a saved board
tappy delete-board <name>           # Delete a saved board
tappy style robot                   # Switch to a hand (or 'laser') and turn on
tappy sound [on|off|toggle]         # Toggle tap sound (default: toggle)
tappy type "Hello, world!"          # Auto-type a phrase with typewriter animation
tappy settings                      # Open the Settings window
tappy tappy://toggle                # URL-style command (tinyhand:// also supported)
```

Live state (including `active`, `style`, `soundOn`, `holdMode`, `spotlight`, and available `styles`) is mirrored to `state.json` inside the platform's local app-data directory (e.g. `~/.local/share/tappy/state.json` on Linux, `~/Library/Application Support/dev.tappy.Tappy/state.json` on macOS, `%LOCALAPPDATA%\tappy\Tappy\data\state.json` on Windows).

---

## Platform Notes

- **macOS**: Grant **Accessibility** permission when prompted so Tappy can intercept clicks (`CGEventTap`) and hide the system cursor cleanly.
- **Linux (X11 / Wayland / Omarchy)**:
  - On **X11**, Tappy uses `XFixes` cursor hiding, `XShape` input pass-through, X11 global hotkeys, and pointer polling.
  - On **Wayland** (including **Hyprland / Omarchy**), Tappy supports native Wayland overlays, Waybar AppIndicator tray (`gtk3` + `libayatana-appindicator`), and automatic Hyprland IPC window rules & placement. Because Wayland blocks app-side global key grabs, bind `tappy toggle`, `tappy clear`, and `tappy click-through` in your compositor (see [`hypr/tappy.lua`](hypr/tappy.lua) for Lua-config Hyprland or [`hypr/tappy.conf`](hypr/tappy.conf) for hyprlang). If your system lacks a working Vulkan ICD, Tappy automatically falls back to software Vulkan or OpenGL/EGL (you can also set `WGPU_BACKEND=gl` explicitly, or `WINIT_UNIX_BACKEND=x11 tappy` to force XWayland).
- **Windows**: Uses dynamically managed `WH_MOUSE_LL` / `WH_KEYBOARD_LL` hooks (active only while the overlay is on), Per-Monitor DPI v2 coordinate scaling, DWM-transparent `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` overlays, theme-aware system tray icons, and a per-session single-instance guard. On European AltGr keyboards, AltGr typing works natively in the live typewriter.

---

## License & Attribution

MIT License. See [LICENSE](LICENSE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Hand artwork, menu bar icons, tap sound effects, and original pointer kinematics are derived from [nilbuild/tinyhand](https://github.com/nilbuild/tinyhand) (MIT License, Copyright © 2026 Kamran Ahmed).
