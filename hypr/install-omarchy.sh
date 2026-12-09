#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
HYPR_LUA_MAIN="$HYPR_DIR/hyprland.lua"
HYPR_CONF_MAIN="$HYPR_DIR/hyprland.conf"

echo "==> Installing Arch/Omarchy build & runtime dependencies..."
sudo pacman -S --needed --noconfirm \
  base-devel pkg-config gtk3 libayatana-appindicator alsa-lib libxkbcommon vulkan-icd-loader

echo "==> Building & installing tappy..."
cargo install --path "$REPO_ROOT" --locked --force

mkdir -p "$HYPR_DIR"
if [ -f "$HYPR_LUA_MAIN" ]; then
  LUA_DST="$HYPR_DIR/tappy.lua"
  echo "==> Detected Lua Hyprland config ($HYPR_LUA_MAIN); installing $LUA_DST..."
  cp "$SCRIPT_DIR/tappy.lua" "$LUA_DST"
  LOAD_LINE='dofile((os.getenv("XDG_CONFIG_HOME") or (os.getenv("HOME") .. "/.config")) .. "/hypr/tappy.lua")'
  if ! grep -Fq "tappy" "$HYPR_LUA_MAIN"; then
    printf '\n-- Tappy overlay\n%s\n' "$LOAD_LINE" >> "$HYPR_LUA_MAIN"
    echo "==> Added Tappy loader to $HYPR_LUA_MAIN"
  fi
else
  CONF_DST="$HYPR_DIR/tappy.conf"
  echo "==> Installing Hyprland config to $CONF_DST..."
  cp "$SCRIPT_DIR/tappy.conf" "$CONF_DST"
  SOURCE_LINE="source = ~/.config/hypr/tappy.conf"
  if [ -f "$HYPR_CONF_MAIN" ] && ! grep -Fq "tappy.conf" "$HYPR_CONF_MAIN"; then
    printf '\n# Tappy overlay\n%s\n' "$SOURCE_LINE" >> "$HYPR_CONF_MAIN"
    echo "==> Added '$SOURCE_LINE' to $HYPR_CONF_MAIN"
  fi
fi

if command -v hyprctl >/dev/null 2>&1 && [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
  hyprctl reload || true
fi

echo "==> Done! Press Super+Alt+H to toggle Tappy (Super+Alt+C for click-through, Super+Alt+X to clear)."
