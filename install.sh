#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
PROFILE="${POP_TRANSLATE_BUILD_PROFILE:-release}"
TARGET_DIR="${CARGO_TARGET_DIR:-$SCRIPT_DIR/target}"
REGISTER=1
if [[ "${1:-}" == "--no-register" ]]; then REGISTER=0; shift; fi
if [[ "$#" -gt 0 ]]; then printf 'Usage: %s [--no-register]\n' "$0" >&2; exit 2; fi
if [[ "$PROFILE" != release && "$PROFILE" != debug ]]; then printf 'Build profile must be release or debug\n' >&2; exit 2; fi
command -v cargo >/dev/null || { printf 'Rust/Cargo is required to build Pop Translate.\n' >&2; exit 1; }

printf 'Building Rust + GPUI Pop Translate (%s)…\n' "$PROFILE"
if [[ "$PROFILE" == release ]]; then
    cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --release --locked --target-dir "$TARGET_DIR"
else
    cargo build --manifest-path "$SCRIPT_DIR/Cargo.toml" --locked --target-dir "$TARGET_DIR"
fi
install -d "$PREFIX/bin"
install -m 755 "$TARGET_DIR/$PROFILE/pop-translate" "$PREFIX/bin/pop-translate"
ln -sfn pop-translate "$PREFIX/bin/pop-translate-url"
if [[ "$REGISTER" == 1 ]]; then "$PREFIX/bin/pop-translate" --register; fi
printf '\nInstalled: %s/bin/pop-translate\n' "$PREFIX"
printf 'Bind pop-translate to a global shortcut; use pop-translate --vision for screenshot analysis.\n'
printf 'First run: pop-translate --empty\n'
if ! command -v wl-paste >/dev/null && ! command -v xclip >/dev/null; then
    printf 'Selection requires wl-clipboard (Wayland) or xclip (X11).\n'
fi
