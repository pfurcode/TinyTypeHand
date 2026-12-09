-- TinyTypeHand — Native Omarchy / Hyprland (Wayland) Configuration (Lua config Hyprland)
--
-- For Hyprland builds configured with Lua (hyprland.lua). Older hyprlang setups
-- use hypr/tinytypehand.conf instead.
--
-- TinyTypeHand also injects these window rules automatically via Hyprland IPC on
-- startup (`eval hl.window_rule(...)`), so loading this file is mainly for
-- persistent keybinds and autostart:
--   cp hypr/tinytypehand.lua ~/.config/hypr/tinytypehand.lua
--   echo 'require("hypr.tinytypehand")' >> ~/.config/hypr/hyprland.lua
--   hyprctl reload
--
-- NOTE: Do NOT add `opaque` to the overlay or toolbar rules — `opaque` forces
-- alpha=1.0 in Hyprland and turns the transparent wgpu overlay solid black.

-- 1. Fullscreen transparent pointer & annotation overlay
hl.window_rule({
  name = "tinytypehand-overlay",
  match = { class = "^(tinytypehand-overlay)$" },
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
  name = "tinytypehand-toolbar",
  match = { class = "^(tinytypehand-toolbar)$" },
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
  opacity = "1.0 override 1.0 override",
})

-- 3. Settings window
hl.window_rule({
  name = "tinytypehand-settings",
  match = { class = "^(tinytypehand-settings)$" },
  float = true,
  center = true,
  size = "820 580",
})

-- Keybinds (descriptions show up in Omarchy's Super+K keybind help)
hl.bind("SUPER + ALT + H", hl.dsp.exec_cmd("tinytypehand toggle"), { description = "Toggle TinyTypeHand pointer" })
hl.bind("SUPER + ALT + X", hl.dsp.exec_cmd("tinytypehand clear"), { description = "Clear TinyTypeHand drawings" })
hl.bind("SUPER + ALT + C", hl.dsp.exec_cmd("tinytypehand click-through"), { description = "Toggle TinyTypeHand click-through" })

-- Autostart background daemon (tray + IPC)
hl.on("hyprland.start", function()
  hl.exec_cmd("tinytypehand")
end)
