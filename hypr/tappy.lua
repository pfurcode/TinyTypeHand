-- Tappy — Native Omarchy / Hyprland (Wayland) Configuration (Lua config Hyprland)
--
-- For Hyprland builds configured with Lua (hyprland.lua). Older hyprlang setups
-- use hypr/tappy.conf instead.
--
-- Tappy also injects these window rules automatically via Hyprland IPC on
-- startup (`eval hl.window_rule(...)`), so loading this file is mainly for
-- persistent keybinds and autostart:
--   cp hypr/tappy.lua ~/.config/hypr/tappy.lua
--   echo 'dofile((os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")) .. "/hypr/tappy.lua")' >> ~/.config/hypr/hyprland.lua
--   hyprctl reload
--
-- NOTE: Do NOT add `opaque` to the overlay or toolbar rules — `opaque` forces
-- alpha=1.0 in Hyprland and turns the transparent wgpu overlay solid black.

-- 1. Fullscreen transparent pointer & annotation overlay
hl.window_rule({
  name = "tappy-overlay",
  match = { class = "^(tappy-overlay)$" },
  float = true,
  pin = true,
  decorate = false,
  border_size = 0,
  rounding = 0,
  no_shadow = true,
  no_blur = true,
  no_anim = true,
  no_dim = true,
  opacity = "1.0 override 1.0 override",
  size = "100% 100%",
  move = "0 0",
  suppress_event = "maximize fullscreen",
})

-- 2. Floating bottom toolbar
hl.window_rule({
  name = "tappy-toolbar",
  match = { class = "^(tappy-toolbar)$" },
  float = true,
  pin = true,
  decorate = false,
  border_size = 0,
  rounding = 0,
  no_shadow = true,
  no_blur = true,
  no_anim = true,
  no_dim = true,
  no_initial_focus = true,
  move = "(monitor_w-window_w)*0.5 monitor_h-window_h-24",
  opacity = "1.0 override 1.0 override",
})

-- 3. Settings window
hl.window_rule({
  name = "tappy-settings",
  match = { class = "^(tappy-settings)$" },
  float = true,
  center = true,
  size = "820 580",
})

-- Keybinds (descriptions show up in Omarchy's Super+K keybind help)
hl.bind("SUPER + ALT + H", hl.dsp.exec_cmd("tappy toggle"), { description = "Toggle Tappy pointer" })
hl.bind("SUPER + ALT + X", hl.dsp.exec_cmd("tappy clear"), { description = "Clear Tappy drawings" })
hl.bind("SUPER + ALT + C", hl.dsp.exec_cmd("tappy click-through"), { description = "Toggle Tappy click-through" })

-- Autostart background daemon (tray + IPC)
hl.on("hyprland.start", function()
  hl.exec_cmd("tappy")
end)
