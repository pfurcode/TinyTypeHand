#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
CONF_DST="$HYPR_DIR/tinytypehand.conf"
HYPR_MAIN="$HYPR_DIR/hyprland.conf"

echo "==> Installing Arch/Omarchy build & runtime dependencies..."
sudo pacman -S --needed --noconfirm \
  base-devel pkg-config gtk3 libayatana-appindicator alsa-lib libxkbcommon vulkan-icd-loader

echo "==> Building & installing tinytypehand..."
cargo install --path "$REPO_ROOT" --locked --force

echo "==> Installing Hyprland config to $CONF_DST..."
mkdir -p "$HYPR_DIR"
cp "$SCRIPT_DIR/tinytypehand.conf" "$CONF_DST"

SOURCE_LINE="source = ~/.config/hypr/tinytypehand.conf"
if [ -f "$HYPR_MAIN" ] && ! grep -Fq "$SOURCE_LINE" "$HYPR_MAIN"; then
  printf '\n# TinyTypeHand overlay\n%s\n' "$SOURCE_LINE" >> "$HYPR_MAIN"
  echo "==> Added '$SOURCE_LINE' to $HYPR_MAIN"
fi

if command -v hyprctl >/dev/null 2>&1 && [ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]; then
  hyprctl reload || true
fi

echo "==> Done! Press Super+Alt+H to toggle TinyTypeHand (Super+Alt+C for click-through, Super+Alt+X to clear)."
