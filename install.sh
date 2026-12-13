#!/bin/sh
# Rustamp installer for Omarchy / Arch Linux and Ubuntu / Debian.
# Run as your normal user; sudo is used only to install missing system packages.
set -eu

usage() {
    cat <<'USAGE'
Usage: ./install.sh [options]
  --system      install to /usr/local for all users (default: ~/.local)
  --tiled       Hyprland: do not float the player, let it tile like other windows
  --no-hypr     do not touch the Hyprland configuration
  --no-deps     do not install system packages
  --build       build from source even if a prebuilt binary is next to the script
  --uninstall   remove Rustamp (settings are kept)
  -y, --yes     do not ask before installing packages
USAGE
}

HERE=$(cd "$(dirname "$0")" && pwd)
PREFIX="$HOME/.local"
SYSTEM=0 TILED=0 HYPR=1 DEPS=1 BUILD=0 UNINSTALL=0 YES=0
for arg in "$@"; do
    case "$arg" in
        --system) SYSTEM=1 PREFIX=/usr/local ;;
        --tiled) TILED=1 ;;
        --no-hypr) HYPR=0 ;;
        --no-deps) DEPS=0 ;;
        --build) BUILD=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -y|--yes) YES=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $arg" >&2; usage >&2; exit 1 ;;
    esac
done

say() { printf '\033[1;32m==>\033[0m %s\n' "$*"; }
die() { printf 'Error: %s\n' "$*" >&2; exit 1; }
as_root() { if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi; }
# Writes into PREFIX, with sudo only for a system-wide install.
into_prefix() { if [ "$SYSTEM" = 1 ]; then as_root "$@"; else "$@"; fi; }
confirm() {
    [ "$YES" = 1 ] && return 0
    printf '%s [Y/n] ' "$1"
    read -r answer || return 1
    case "$answer" in ''|y|Y|t|T|yes|tak) return 0 ;; *) return 1 ;; esac
}

[ "$(id -u)" != 0 ] || [ "$SYSTEM" = 1 ] || [ "$HOME" = /root ] || die "run without sudo (or use --system)"

BIN="$PREFIX/bin/rustamp"
DESKTOP="$PREFIX/share/applications/rustamp.desktop"
ICON="$PREFIX/share/icons/hicolor/scalable/apps/rustamp.svg"
HYPR_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
HYPR_LINE='require("hypr.rustamp")'

if [ "$UNINSTALL" = 1 ]; then
    into_prefix rm -f "$BIN" "$DESKTOP" "$ICON"
    if [ "$HYPR" = 1 ] && [ -f "$HYPR_DIR/hyprland.lua" ]; then
        # --follow-symlinks keeps a dotfiles symlink a symlink.
        sed -i --follow-symlinks -e '/^-- Rustamp window rules$/d' -e '/^require("hypr\.rustamp")$/d' "$HYPR_DIR/hyprland.lua"
        rm -f "$HYPR_DIR/rustamp.lua"
    fi
    say "Rustamp removed (settings remain in ~/.config/rustamp)."
    exit 0
fi

# --- Binary: shipped next to this script, or built here -------------------------------------
SRC=""
[ "$BUILD" = 0 ] && [ -x "$HERE/rustamp" ] && [ -f "$HERE/rustamp" ] && SRC="$HERE/rustamp"
if [ -z "$SRC" ]; then
    [ -f "$HERE/Cargo.toml" ] || die "no rustamp binary and no sources next to the installer"
fi

# --- System packages ------------------------------------------------------------------------
if [ "$DEPS" = 1 ]; then
    if command -v pacman >/dev/null 2>&1; then
        PKGS="ffmpeg alsa-lib libxkbcommon wayland libglvnd libx11 libxcursor libxi libxrandr xdg-desktop-portal-gtk"
        [ -n "$SRC" ] || PKGS="$PKGS base-devel pkgconf"
        # A Rust toolchain may already come from rustup or mise.
        [ -n "$SRC" ] || command -v cargo >/dev/null 2>&1 || PKGS="$PKGS rust"
        MISSING=$(pacman -T $PKGS || true)
        if [ -n "$MISSING" ]; then
            confirm "Install packages: $(echo $MISSING)?" || die "missing packages (or use --no-deps)"
            as_root pacman -S --needed --noconfirm $MISSING
        fi
    elif command -v apt-get >/dev/null 2>&1; then
        ASOUND=libasound2
        apt-cache show libasound2t64 >/dev/null 2>&1 && ASOUND=libasound2t64
        PKGS="ffmpeg $ASOUND libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libwayland-cursor0 libwayland-egl1 libegl1 libgl1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 xdg-desktop-portal-gtk ca-certificates"
        [ -n "$SRC" ] || PKGS="$PKGS build-essential pkg-config libasound2-dev curl"
        MISSING=""
        for p in $PKGS; do
            dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q 'ok installed' || MISSING="$MISSING $p"
        done
        if [ -n "$MISSING" ]; then
            confirm "Install packages:$MISSING?" || die "missing packages (or use --no-deps)"
            as_root apt-get update
            as_root env DEBIAN_FRONTEND=noninteractive apt-get install -y $MISSING
        fi
    else
        echo "Unknown distribution: install ALSA, OpenGL, Wayland/X11 and xkbcommon yourself."
    fi
fi

# --- Build ----------------------------------------------------------------------------------
if [ -z "$SRC" ]; then
    MIN_MINOR=92
    rust_ok() {
        command -v cargo >/dev/null 2>&1 || return 1
        v=$(cd "$HERE" && rustc --version 2>/dev/null | sed -n 's/^rustc 1\.\([0-9]*\).*/\1/p')
        [ -n "$v" ] && [ "$v" -ge "$MIN_MINOR" ]
    }
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    if ! rust_ok; then
        confirm "Rust 1.$MIN_MINOR or newer is needed. Install it with rustup (https://rustup.rs)?" || die "Rust too old"
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
        . "$HOME/.cargo/env"
        rustup default stable
        rust_ok || die "Rust installation failed"
    fi
    say "Building (a few minutes the first time)…"
    (cd "$HERE" && cargo build --release --locked)
    SRC="${CARGO_TARGET_DIR:-$HERE/target}/release/rustamp"
fi

# --- Install --------------------------------------------------------------------------------
"$SRC" --version >/dev/null || die "the binary does not start on this system; try --build"
into_prefix install -Dm755 "$SRC" "$BIN"
into_prefix install -Dm644 "$HERE/packaging/rustamp.desktop" "$DESKTOP"
into_prefix install -Dm644 "$HERE/packaging/rustamp.svg" "$ICON"
command -v update-desktop-database >/dev/null 2>&1 && into_prefix update-desktop-database -q "$PREFIX/share/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && into_prefix gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true

# --- Hyprland (Omarchy's Lua configuration) ---------------------------------------------------
if [ "$HYPR" = 1 ] && [ -f "$HYPR_DIR/hyprland.lua" ] && grep -q 'default\.hypr' "$HYPR_DIR/hyprland.lua"; then
    FLOAT=true
    [ "$TILED" = 0 ] || FLOAT=false
    cat > "$HYPR_DIR/rustamp.lua" <<RULES
-- Written by the Rustamp installer; re-run it to change (--tiled / default floating).
-- No border, shadow, blur or opacity: only the player's own panes are visible.
o.window("^rustamp\$", {
  float = $FLOAT,
  border_size = 0,
  rounding = 0,
  no_shadow = true,
  no_blur = true,
  no_dim = true,
  opacity = "1.0 override 1.0 override",
})
o.window("^rustamp-video\$", {
  float = true,
  center = true,
  opacity = "1.0 override 1.0 override",
})
RULES
    if ! grep -qxF "$HYPR_LINE" "$HYPR_DIR/hyprland.lua"; then
        cp "$HYPR_DIR/hyprland.lua" "$HYPR_DIR/hyprland.lua.bak.$(date +%s)"
        printf '\n-- Rustamp window rules\n%s\n' "$HYPR_LINE" >> "$HYPR_DIR/hyprland.lua"
    fi
    command -v hyprctl >/dev/null 2>&1 && hyprctl reload >/dev/null 2>&1 || true
    say "Hyprland rules written to $HYPR_DIR/rustamp.lua"
fi

say "Rustamp installed: $BIN"
command -v ffmpeg >/dev/null 2>&1 || echo "Note: install ffmpeg for video and the less common audio formats."
case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) echo "Note: $PREFIX/bin is not in your PATH; the application menu entry may need a re-login." ;;
esac
