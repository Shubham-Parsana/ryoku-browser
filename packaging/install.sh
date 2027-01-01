#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
MATUGEN_TPL_DIR="$HOME/.config/matugen/templates"
MATUGEN_CFG="$HOME/.config/matugen/config.toml"

if [[ -x "$SCRIPT_DIR/ryoku-browser" ]]; then
  BIN_SRC="$SCRIPT_DIR/ryoku-browser"
elif [[ -x "$SCRIPT_DIR/../target/release/ryoku-browser" ]]; then
  BIN_SRC="$SCRIPT_DIR/../target/release/ryoku-browser"
else
  echo "Error: compiled ryoku-browser binary not found."
  echo "Run 'cargo build --release' first, or run this from an extracted release archive."
  exit 1
fi

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR" "$HOME/.config/ryoku/themed"

install -m 755 "$BIN_SRC" "$BIN_DIR/ryoku-browser"
install -m 644 "$SCRIPT_DIR/ryoku-browser.svg" "$ICON_DIR/dev.ryoku.Browser.svg"
sed "s|^Exec=ryoku-browser|Exec=$BIN_DIR/ryoku-browser|" \
  "$SCRIPT_DIR/dev.ryoku.Browser.desktop" > "$APP_DIR/dev.ryoku.Browser.desktop"

if [[ -f "$SCRIPT_DIR/ryoku-browser.matugen.css" ]]; then
  mkdir -p "$MATUGEN_TPL_DIR"
  install -m 644 "$SCRIPT_DIR/ryoku-browser.matugen.css" "$MATUGEN_TPL_DIR/ryoku-browser.css"

  if [[ -f "$MATUGEN_CFG" ]] && ! grep -q '^\[templates\.ryoku_browser\]' "$MATUGEN_CFG"; then
    cat << 'TOML' >> "$MATUGEN_CFG"

[templates.ryoku_browser]
input_path = "~/.config/matugen/templates/ryoku-browser.css"
output_path = "~/.config/ryoku/themed/ryoku-browser.css"
TOML
    echo "Registered [templates.ryoku_browser] in $MATUGEN_CFG"
  fi
fi

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" || true
fi

echo "Installed Ryoku Browser to $BIN_DIR/ryoku-browser"
