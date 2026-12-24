#!/bin/sh
# POSIX installer for evoker-shell (Arch/CachyOS, Gentoo, Fedora, Debian, Void)
set -eu

PREFIX=${PREFIX:-$HOME/.local}
CONFIG_HOME=${XDG_CONFIG_HOME:-$HOME/.config}
DATA_HOME=${XDG_DATA_HOME:-$HOME/.local/share}
STATE_HOME=${XDG_STATE_HOME:-$HOME/.local/state}
SKIP_BUILD=0
UNINSTALL=0
APP_THEMES=ask
SETUP_NIRI=ask
INSTALL_SDDM=0
INSTALL_DEPS=0

usage() {
    cat <<USAGE
Usage: sh scripts/install.sh [OPTIONS]

Options:
  --install-deps       Install build and optional runtime dependencies for detected distro (prompts for sudo)
  --skip-build         Install existing target/release/evoker without running cargo
  --prefix DIR         Install prefix (default: ~/.local)
  --setup-niri         Add validated Evoker includes (niri-effects.kdl, niri-system.kdl) to ~/.config/niri/config.kdl
  --no-setup-niri      Skip modifying ~/.config/niri/config.kdl
  --with-app-themes    Install optional legacy Python hooks (note: all 11 themed apps including Obsidian &
                       browsers are also built into Rust via 'evoker ctl apps' / Ajustes -> Apps tematizadas)
  --no-app-themes      Skip optional legacy Python hooks
  --with-sddm          Also install & configure the Evoker SDDM login theme (prompts for sudo)
  --uninstall          Restore backed-up hook themes and remove installed binary (keeps user config)
  -h, --help           Show this help
USAGE
}

while [ $# -gt 0 ]; do
    case "$1" in
        --install-deps)    INSTALL_DEPS=1 ;;
        --skip-build)      SKIP_BUILD=1 ;;
        --uninstall)       UNINSTALL=1 ;;
        --setup-niri)      SETUP_NIRI=yes ;;
        --no-setup-niri)   SETUP_NIRI=no ;;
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
NIRI_CFG="$CONFIG_HOME/niri/config.kdl"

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

install_distro_deps() {
    if command -v sudo >/dev/null 2>&1; then
        ELEV="sudo"
    elif [ "$(id -u)" -eq 0 ]; then
        ELEV=""
    else
        echo "error: --install-deps requiere root o sudo." >&2
        exit 1
    fi

    if command -v pacman >/dev/null 2>&1; then
        echo "==> Instalando dependencias para Arch/CachyOS (pacman)..."
        # shellcheck disable=SC2086
        $ELEV pacman -S --needed pkgconf pam libpulse wireplumber brightnessctl swayidle wf-recorder ffmpeg power-profiles-daemon ttf-jetbrains-mono python
    elif command -v emerge >/dev/null 2>&1; then
        echo "==> Instalando dependencias para Gentoo (emerge)..."
        # shellcheck disable=SC2086
        $ELEV emerge --noreplace dev-util/pkgconf sys-libs/pam media-libs/libpulse media-video/wireplumber app-misc/brightnessctl gui-apps/swayidle media-video/wf-recorder media-video/ffmpeg sys-power/power-profiles-daemon media-fonts/jetbrains-mono
    elif command -v dnf >/dev/null 2>&1; then
        echo "==> Instalando dependencias para Fedora (dnf)..."
        # shellcheck disable=SC2086
        $ELEV dnf install -y pkgconf-pkg-config pam-devel pulseaudio-libs-devel wireplumber brightnessctl swayidle wf-recorder ffmpeg-free power-profiles-daemon jetbrains-mono-fonts-all python3
    elif command -v apt-get >/dev/null 2>&1; then
        echo "==> Instalando dependencias para Debian/Ubuntu (apt-get)..."
        # shellcheck disable=SC2086
        $ELEV apt-get update && $ELEV apt-get install -y pkg-config libpam0g-dev libpulse-dev wireplumber brightnessctl swayidle wf-recorder ffmpeg power-profiles-daemon fonts-jetbrains-mono python3
    elif command -v xbps-install >/dev/null 2>&1; then
        echo "==> Instalando dependencias para Void Linux (xbps-install)..."
        # shellcheck disable=SC2086
        $ELEV xbps-install -S pkg-config pam-devel pulseaudio-devel wireplumber brightnessctl swayidle wf-recorder ffmpeg power-profiles-daemon font-jetbrains-mono-ttf python3
    else
        echo "aviso: gestor de paquetes no reconocido; instala manualmente pkg-config, libpam, libpulse, brightnessctl, swayidle, wf-recorder, ffmpeg y JetBrains Mono." >&2
    fi
}

ensure_kdl_stub() {
    stub_path=$1
    stub_header=$2
    if [ ! -f "$stub_path" ]; then
        printf '%s\n' "$stub_header" > "$stub_path"
        echo "==> Created KDL stub: $stub_path"
    fi
}

setup_niri_includes() {
    if [ ! -f "$NIRI_CFG" ]; then
        return 0
    fi
    NEED_EFFECTS=0
    NEED_SYSTEM=0
    grep -Eq '^[[:space:]]*include[[:space:]]+".*niri-effects\.kdl"' "$NIRI_CFG" 2>/dev/null || NEED_EFFECTS=1
    grep -Eq '^[[:space:]]*include[[:space:]]+".*niri-system\.kdl"' "$NIRI_CFG" 2>/dev/null || NEED_SYSTEM=1

    if [ "$NEED_EFFECTS" -eq 0 ] && [ "$NEED_SYSTEM" -eq 0 ]; then
        echo "==> Niri config already includes Evoker effects & system KDL files."
        return 0
    fi

    if [ "$SETUP_NIRI" = "ask" ]; then
        if [ -t 0 ]; then
            echo ""
            echo "==> Optional: add Evoker KDL includes to $NIRI_CFG"
            echo "    Enables Niri compositor blur (6:EFECTOS) and Monitors/Keybinds manager (7:SISTEMA)."
            printf "Add includes (validated with 'niri validate' + automatic backup)? [y/N]: "
            read -r REPLY || REPLY=""
            case "$REPLY" in
                [yYsS]*) SETUP_NIRI=yes ;;
                *)       SETUP_NIRI=no ;;
            esac
        else
            SETUP_NIRI=no
        fi
    fi

    if [ "$SETUP_NIRI" != "yes" ]; then
        return 0
    fi

    BAK_DIR="$STATE_HOME/evoker/backups"
    mkdir -p "$BAK_DIR"
    BAK_FILE="$BAK_DIR/niri-config.kdl.bak"
    if [ ! -f "$BAK_FILE" ]; then
        cp "$NIRI_CFG" "$BAK_FILE"
        echo "==> Backed up $NIRI_CFG to $BAK_FILE"
    fi

    TMP_NIRI="${NIRI_CFG}.evoker.$$.tmp"
    cp "$NIRI_CFG" "$TMP_NIRI"
    printf '\n' >> "$TMP_NIRI"
    if [ "$NEED_EFFECTS" -eq 1 ]; then
        printf 'include "../evoker/niri-effects.kdl"\n' >> "$TMP_NIRI"
    fi
    if [ "$NEED_SYSTEM" -eq 1 ]; then
        printf 'include "../evoker/niri-system.kdl"\n' >> "$TMP_NIRI"
    fi

    if command -v niri >/dev/null 2>&1; then
        if ! niri validate -c "$TMP_NIRI" >/dev/null 2>&1; then
            rm -f "$TMP_NIRI"
            echo "aviso: 'niri validate' rechazó la modificación; se conservó $NIRI_CFG intacto." >&2
            return 0
        fi
    fi

    mv "$TMP_NIRI" "$NIRI_CFG"
    echo "==> Added Evoker KDL includes to $NIRI_CFG"
}

if [ "$INSTALL_DEPS" -eq 1 ]; then
    install_distro_deps
fi

if [ "$SKIP_BUILD" -eq 0 ]; then
    command -v cargo >/dev/null 2>&1 || {
        echo "error: cargo not found in PATH (install Rust toolchain via rustup or distro packages)" >&2
        exit 1
    }
    echo "==> Building evoker (release)..."
    (cd "$REPO_ROOT" && cargo build --release -p evoker)
fi

TARGET_ROOT=${CARGO_TARGET_DIR:-$REPO_ROOT/target}
BIN_SRC="$TARGET_ROOT/release/evoker"
if [ ! -x "$BIN_SRC" ]; then
    if [ -x "$REPO_ROOT/target/release/evoker" ]; then
        BIN_SRC="$REPO_ROOT/target/release/evoker"
    elif [ -x "$REPO_ROOT/evoker" ]; then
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

ensure_kdl_stub "$CFG_DIR/niri-effects.kdl" "// Auto-generado por Evoker Shell ([effects] en config.toml)."
ensure_kdl_stub "$CFG_DIR/niri-system.kdl" "// Auto-generado por Evoker Shell ([system] en config.toml)."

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

setup_niri_includes

if [ "$APP_THEMES" = "ask" ]; then
    if [ -t 0 ]; then
        echo ""
        echo "==> Optional: legacy Python palette-change hooks (note: all 11 opt-in themed apps,"
        echo "    including Fastfetch, LazyVim, rmpc, Lazygit, Yazi, btop, Terminals, GTK 3/4,"
        echo "    Vesktop/Spicetify, Obsidian & Browsers, work natively in 'evoker ctl apps')"
        printf "Install optional legacy Python hooks as well? [y/N]: "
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
check_bin ffmpeg "optional: live wallpapers (.gif/.mp4/.webm) & .mp4 remux"
check_bin powerprofilesctl "optional: power profiles"
check_bin swayidle "optional: auto lock/idle"
printf "  [INFO] %-20s (%s)\n" "night-light" "native Wayland zwlr_gamma_control_manager_v1 (0 extra deps)"
printf "  [INFO] %-20s (%s)\n" "i18n" "auto-detected system locale (12 languages, configurable in Ajustes)"
printf "  [INFO] %-20s (%s)\n" "themed-apps" "11 opt-in apps incl. Obsidian & Browsers via 'evoker ctl apps'"
printf "  [INFO] %-20s (%s)\n" "system-tools" "Monitors ('evoker ctl monitors') & Keybinds ('evoker ctl keybinds')"
printf "  [TIP]  Run 'sh scripts/install.sh --install-deps --setup-niri' for a full guided setup.\n"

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
