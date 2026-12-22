#!/bin/sh
# POSIX installer for evoker-shell (Arch/CachyOS, Gentoo, Fedora, Debian, Void)
set -eu

PREFIX=${PREFIX:-$HOME/.local}
CONFIG_HOME=${XDG_CONFIG_HOME:-$HOME/.config}
DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}
SKIP_BUILD=0
UNINSTALL=0
APP_THEMES=ask
INSTALL_SDDM=0

usage() {
    cat <<USAGE
Usage: sh scripts/install.sh [OPTIONS]

Options:
  --skip-build         Install existing target/release/evoker without running cargo
  --prefix DIR         Install prefix (default: ~/.local)
  --with-app-themes    Install optional isolated app theming hooks (kitty/foot/alacritty/btop/GTK/Qt/Vesktop/Spicetify)
  --no-app-themes      Skip optional app theming hooks
  --with-sddm          Also install & configure the Evoker SDDM login theme (prompts for sudo)
  --uninstall          Restore any Evoker app themes and remove installed binary (keeps user config)
  -h, --help           Show this help
USAGE
}

while [ $# -gt 0 ]; do
    case "$1" in
        --skip-build)      SKIP_BUILD=1 ;;
        --uninstall)       UNINSTALL=1 ;;
        --with-app-themes) APP_THEMES=yes ;;
        --no-app-themes)   APP_THEMES=no ;;
        --with-sddm)       INSTALL_SDDM=1 ;;
        --prefix)
            shift
            [ $# -gt 0 ] || { echo "error: --prefix requires a path" >&2; exit 1; }
            PREFIX=$1
            ;;
        -h|--help) usage; exit 0 ;;
        *) echo "error: unknown option: $1" >&2; usage >&2; exit 1 ;;
    esac
    shift
done

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)
BIN_DST="$PREFIX/bin/evoker"
CFG_DIR="$CONFIG_HOME/evoker"
CFG_DST="$CFG_DIR/config.toml"
DATA_DIR="$DATA_HOME/evoker"
HOOKS_DIR="$CFG_DIR/hooks"

if [ "$UNINSTALL" -eq 1 ]; then
    if [ -f "$HOOKS_DIR/render-themes.py" ] && command -v python3 >/dev/null 2>&1; then
        echo "==> Restoring backed-up app themes..."
        python3 "$HOOKS_DIR/render-themes.py" --disable >/dev/null 2>&1 || true
    fi
    rm -f "$BIN_DST" "$HOOKS_DIR/render-themes.py" "$HOOKS_DIR/on-palette-change.sh" "$HOOKS_DIR/on-palette-change.fish"
    rmdir "$HOOKS_DIR" 2>/dev/null || true
    echo "Removed $BIN_DST and Evoker hooks (kept $CFG_DIR/config.toml)"
    exit 0
fi

if [ "$SKIP_BUILD" -eq 0 ]; then
    command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found in PATH" >&2; exit 1; }
    echo "==> Building evoker (release)..."
    (cd "$REPO_ROOT" && cargo build --release -p evoker)
fi

BIN_SRC="$REPO_ROOT/target/release/evoker"
if [ ! -x "$BIN_SRC" ]; then
    if [ -x "$REPO_ROOT/evoker" ]; then
        BIN_SRC="$REPO_ROOT/evoker"
    else
        echo "error: compiled binary not found at $BIN_SRC" >&2
        exit 1
    fi
fi

mkdir -p "$PREFIX/bin" "$CFG_DIR" "$DATA_DIR"
install -m 755 "$BIN_SRC" "$BIN_DST"
echo "==> Installed binary: $BIN_DST"

if [ ! -f "$CFG_DST" ] && [ -f "$REPO_ROOT/config/config.example.toml" ]; then
    cp "$REPO_ROOT/config/config.example.toml" "$CFG_DST"
    echo "==> Created default config: $CFG_DST"
else
    echo "==> Kept existing config: $CFG_DST"
fi

if [ -f "$REPO_ROOT/config/niri-binds.example.kdl" ]; then
    install -m 644 "$REPO_ROOT/config/niri-binds.example.kdl" "$DATA_DIR/niri-binds.example.kdl"
fi
if [ -f "$REPO_ROOT/config/swayidle-evoker.example" ]; then
    install -m 644 "$REPO_ROOT/config/swayidle-evoker.example" "$DATA_DIR/swayidle-evoker.example"
    if [ ! -f "$CFG_DIR/swayidle.conf" ]; then
        install -m 644 "$REPO_ROOT/config/swayidle-evoker.example" "$CFG_DIR/swayidle.conf"
        echo "==> Created default swayidle config: $CFG_DIR/swayidle.conf"
    fi
fi

if [ "$APP_THEMES" = "ask" ]; then
    if [ -t 0 ]; then
        echo ""
        echo "==> Optional: dynamic app theming (Kitty, Foot, Alacritty, btop, GTK3/4, Qt, Vesktop, Spicetify)"
        echo "    All changes are self-contained under Evoker with automatic backups; switching shells or"
        echo "    uninstalling restores previous themes without interfering with other shells."
        printf "Install optional app theming hooks? [y/N]: "
        read -r REPLY || REPLY=""
        case "$REPLY" in
            [yYsS]*) APP_THEMES=yes ;;
            *)       APP_THEMES=no ;;
        esac
    else
        APP_THEMES=no
    fi
fi

if [ "$APP_THEMES" = "yes" ] && [ -f "$REPO_ROOT/config/hooks/render-themes.py" ]; then
    mkdir -p "$HOOKS_DIR"
    install -m 755 "$REPO_ROOT/config/hooks/render-themes.py" "$HOOKS_DIR/render-themes.py"
    install -m 755 "$REPO_ROOT/config/hooks/on-palette-change.sh" "$HOOKS_DIR/on-palette-change.sh"
    echo "==> Installed isolated app theming hooks in $HOOKS_DIR"
fi

if [ "$INSTALL_SDDM" -eq 1 ] && [ -f "$REPO_ROOT/scripts/install-sddm.sh" ]; then
    echo "==> Installing Evoker SDDM theme..."
    sh "$REPO_ROOT/scripts/install-sddm.sh"
fi

echo "==> Runtime dependency & font check:"
check_bin() {
    if command -v "$1" >/dev/null 2>&1; then
        printf "  [OK]   %-20s (%s)\n" "$1" "$2"
    else
        printf "  [MISS] %-20s (%s)\n" "$1" "$2"
    fi
}
check_bin niri "required compositor"
check_bin wpctl "optional: volume control"
check_bin pactl "optional: dynamic system audio sink"
check_bin brightnessctl "optional: backlight OSD"
check_bin wf-recorder "optional: screen recording"
check_bin ffmpeg "optional: auto-remux .mkv to .mp4"
check_bin powerprofilesctl "optional: power profiles"
check_bin swayidle "optional: auto lock/idle"
check_bin python3 "optional: dynamic app theming hooks"

FONT_FOUND=""
for fp in \
    /usr/share/fonts/TTF/JetBrainsMono-Regular.ttf \
    /usr/share/fonts/TTF/JetBrainsMonoNL-Regular.ttf \
    /usr/share/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf \
    /usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf \
    /usr/share/fonts/jetbrains-mono-fonts-all/JetBrainsMono-Regular.ttf \
    /usr/share/fonts/jetbrains-mono-fonts/JetBrainsMono-Regular.ttf \
    /usr/share/fonts/TTF/DejaVuSansMono.ttf \
    /usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf \
    /usr/share/fonts/dejavu/DejaVuSansMono.ttf; do
    if [ -f "$fp" ]; then
        FONT_FOUND=$fp
        break
    fi
done
if [ -n "$FONT_FOUND" ]; then
    printf "  [OK]   %-20s (%s)\n" "monospace font" "$FONT_FOUND"
else
    printf "  [MISS] %-20s (install JetBrains Mono or set general.font_primary in %s)\n" "monospace font" "$CFG_DST"
fi

case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) echo "Note: add $PREFIX/bin to your PATH." ;;
esac
