#!/bin/sh
# Instalador opt-in y reversible de apps tematizadas de Evoker Shell:
#   - rmpc       (~/.config/evoker/rmpc/ + ~/.local/bin/evoker-rmpc)
#   - lazy.nvim  (~/.config/nvim/{colors,lua/plugins}/evoker.lua con respaldo)
#   - fastfetch  (~/.config/evoker/fastfetch/ + ~/.local/bin/evoker-fastfetch)
#
# Nunca modifica .bashrc/.zshrc/config.fish ni sobrescribe ~/.config/fastfetch/.
set -eu

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)
APPS_SRC="$REPO_ROOT/config/apps"
RENDER_HOOK="$REPO_ROOT/config/hooks/render-themes.py"

CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
STATE_HOME="${XDG_STATE_HOME:-$HOME/.local/state}"
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
BACKUP_DIR="$STATE_HOME/evoker/backups/apps"

RMPC_DIR="$CONFIG_HOME/evoker/rmpc"
RMPC_BIN="$BIN_DIR/evoker-rmpc"
FF_DIR="$CONFIG_HOME/evoker/fastfetch"
FF_BIN="$BIN_DIR/evoker-fastfetch"
NVIM_COLORS="$CONFIG_HOME/nvim/colors/evoker.lua"
NVIM_PLUGIN="$CONFIG_HOME/nvim/lua/plugins/evoker.lua"
INSTALLED_HOOK="$CONFIG_HOME/evoker/hooks/render-themes.py"

DO_RMPC=0
DO_NVIM=0
DO_FASTFETCH=0
DO_STATUS=0
DO_UNINSTALL=0

usage() {
    cat <<USAGE
Uso: sh scripts/install-apps.sh [OPCIONES]

Instala o revierte integraciones opt-in de apps ligadas a ~/.cache/evoker/palette.json.
Cada app se activa únicamente cuando Evoker Shell está corriendo.

Opciones:
  --all           Instala rmpc, lazy.nvim y fastfetch (o los desinstala con --uninstall)
  --rmpc          Instala/desinstala configuración aislada y wrapper evoker-rmpc
  --nvim          Instala/desinstala tema y plugin lazy.nvim (con respaldo automático)
  --fastfetch     Instala/desinstala fastfetch Evoker (solo logo de distro, customizable)
  --status        Muestra el estado de instalación de cada app
  --uninstall     Revierte las apps seleccionadas (o todas si no se indica ninguna)
  --prefix DIR    Prefijo para wrappers ejecutables (default: ~/.local)
  -h, --help      Muestra esta ayuda
USAGE
}

if [ $# -eq 0 ]; then
    usage
    exit 0
fi

while [ $# -gt 0 ]; do
    case "$1" in
        --all)
            DO_RMPC=1
            DO_NVIM=1
            DO_FASTFETCH=1
            ;;
        --rmpc)       DO_RMPC=1 ;;
        --nvim)       DO_NVIM=1 ;;
        --fastfetch)  DO_FASTFETCH=1 ;;
        --status)     DO_STATUS=1 ;;
        --uninstall)  DO_UNINSTALL=1 ;;
        --prefix)
            shift
            [ $# -gt 0 ] || { echo "error: --prefix requiere una ruta" >&2; exit 1; }
            PREFIX=$1
            BIN_DIR="$PREFIX/bin"
            RMPC_BIN="$BIN_DIR/evoker-rmpc"
            FF_BIN="$BIN_DIR/evoker-fastfetch"
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: opción desconocida: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
    shift
done

backup_file_once() {
    src=$1
    bak_name=$2
    if [ -f "$src" ]; then
        mkdir -p "$BACKUP_DIR"
        if [ ! -f "$BACKUP_DIR/$bak_name" ]; then
            cp "$src" "$BACKUP_DIR/$bak_name"
        fi
    fi
}

restore_or_remove() {
    dst=$1
    bak_name=$2
    if [ -f "$BACKUP_DIR/$bak_name" ]; then
        mkdir -p "$(dirname "$dst")"
        mv "$BACKUP_DIR/$bak_name" "$dst"
        echo "  restaurado respaldo: $dst"
    elif [ -f "$dst" ]; then
        rm -f "$dst"
        echo "  eliminado: $dst"
    fi
}

print_status() {
    echo "==> Estado de apps tematizadas de Evoker (opt-in)"
    if [ -x "$RMPC_BIN" ] && [ -f "$RMPC_DIR/config.ron" ]; then
        echo "  [OK] rmpc       ($RMPC_BIN -> $RMPC_DIR)"
    else
        echo "  [--] rmpc       (no instalado)"
    fi
    if [ -f "$NVIM_COLORS" ] && [ -f "$NVIM_PLUGIN" ]; then
        echo "  [OK] lazy.nvim  ($NVIM_COLORS + $NVIM_PLUGIN)"
    else
        echo "  [--] lazy.nvim  (no instalado)"
    fi
    if [ -x "$FF_BIN" ] && [ -f "$FF_DIR/config.jsonc" ]; then
        echo "  [OK] fastfetch  ($FF_BIN -> $FF_DIR/config.jsonc)"
        if [ -f "$FF_DIR/user.json" ]; then
            echo "       overrides: $FF_DIR/user.json"
        fi
    else
        echo "  [--] fastfetch  (no instalado)"
    fi
}

sync_hook_notice() {
    if [ -f "$INSTALLED_HOOK" ] && ! grep -q "write_fastfetch_config" "$INSTALLED_HOOK" 2>/dev/null; then
        echo "aviso: tu hook instalado ($INSTALLED_HOOK) es anterior a fastfetch."
        echo "       Actualízalo con: install -m 755 \"$RENDER_HOOK\" \"$INSTALLED_HOOK\""
    fi
}

install_rmpc() {
    echo "==> Instalando rmpc (opt-in aislado)..."
    mkdir -p "$RMPC_DIR/themes" "$BIN_DIR" "$STATE_HOME/evoker/apps"
    if [ ! -f "$RMPC_DIR/user.json" ] && [ -f "$APPS_SRC/rmpc/user.example.json" ]; then
        install -m 644 "$APPS_SRC/rmpc/user.example.json" "$RMPC_DIR/user.json"
        echo "  creado archivo editable: $RMPC_DIR/user.json"
    fi
    if [ ! -f "$RMPC_DIR/config.ron" ]; then
        install -m 644 "$APPS_SRC/rmpc/config.ron" "$RMPC_DIR/config.ron"
    else
        echo "  conservado config existente: $RMPC_DIR/config.ron"
    fi
    install -m 755 "$APPS_SRC/rmpc/evoker-rmpc.sh" "$RMPC_BIN"
    printf '1\n' > "$STATE_HOME/evoker/apps/rmpc"
    if command -v python3 >/dev/null 2>&1 && [ -f "$RENDER_HOOK" ]; then
        python3 "$RENDER_HOOK" --only-rmpc
    fi
    echo "  listo: ejecuta 'evoker-rmpc' (o añade: alias rmpc='evoker-rmpc')"
}

install_nvim() {
    echo "==> Instalando tema y spec lazy.nvim..."
    mkdir -p "$(dirname "$NVIM_COLORS")" "$(dirname "$NVIM_PLUGIN")" "$STATE_HOME/evoker/apps"
    backup_file_once "$NVIM_COLORS" "nvim-colors-evoker.lua"
    backup_file_once "$NVIM_PLUGIN" "nvim-plugins-evoker.lua"
    install -m 644 "$APPS_SRC/nvim/colors/evoker.lua" "$NVIM_COLORS"
    install -m 644 "$APPS_SRC/nvim/lua/plugins/evoker.lua" "$NVIM_PLUGIN"
    printf '1\n' > "$STATE_HOME/evoker/apps/nvim"
    echo "  listo: activo automáticamente en Neovim/LazyVim solo cuando Evoker está corriendo."
}

install_fastfetch() {
    echo "==> Instalando fastfetch (solo logo de distro, customizable)..."
    mkdir -p "$FF_DIR" "$BIN_DIR" "$STATE_HOME/evoker/apps"
    if [ ! -f "$FF_DIR/user.json" ]; then
        install -m 644 "$APPS_SRC/fastfetch/user.example.json" "$FF_DIR/user.json"
        echo "  creado archivo editable: $FF_DIR/user.json"
    else
        echo "  conservado overrides existentes: $FF_DIR/user.json"
    fi
    install -m 755 "$APPS_SRC/fastfetch/evoker-fastfetch.sh" "$FF_BIN"
    printf '1\n' > "$STATE_HOME/evoker/apps/fastfetch"
    if command -v python3 >/dev/null 2>&1 && [ -f "$RENDER_HOOK" ]; then
        python3 "$RENDER_HOOK" --only-fastfetch
    fi
    sync_hook_notice
    echo "  listo: ejecuta 'evoker-fastfetch' (o añade: alias fastfetch='evoker-fastfetch')"
    echo "  personaliza módulos, padding o logo_type en: $FF_DIR/user.json"
}

uninstall_rmpc() {
    echo "==> Desinstalando rmpc Evoker..."
    rm -f "$STATE_HOME/evoker/apps/rmpc" "$RMPC_BIN" "$RMPC_DIR/themes/evoker.ron" "$RMPC_DIR/config.ron"
    rmdir "$RMPC_DIR/themes" 2>/dev/null || true
    rmdir "$RMPC_DIR" 2>/dev/null || true
}

uninstall_nvim() {
    echo "==> Desinstalando integración lazy.nvim..."
    rm -f "$STATE_HOME/evoker/apps/nvim"
    restore_or_remove "$NVIM_COLORS" "nvim-colors-evoker.lua"
    restore_or_remove "$NVIM_PLUGIN" "nvim-plugins-evoker.lua"
}

uninstall_fastfetch() {
    echo "==> Desinstalando fastfetch Evoker..."
    rm -f "$STATE_HOME/evoker/apps/fastfetch" "$FF_BIN" "$FF_DIR/config.jsonc"
    if [ -f "$FF_DIR/user.json" ]; then
        echo "  conservado tu $FF_DIR/user.json (bórralo manualmente si no lo necesitas)"
    fi
    rmdir "$FF_DIR" 2>/dev/null || true
}

if [ "$DO_STATUS" -eq 1 ]; then
    print_status
    exit 0
fi

if [ "$DO_UNINSTALL" -eq 1 ]; then
    if [ "$DO_RMPC" -eq 0 ] && [ "$DO_NVIM" -eq 0 ] && [ "$DO_FASTFETCH" -eq 0 ]; then
        DO_RMPC=1
        DO_NVIM=1
        DO_FASTFETCH=1
    fi
    [ "$DO_RMPC" -eq 1 ] && uninstall_rmpc
    [ "$DO_NVIM" -eq 1 ] && uninstall_nvim
    [ "$DO_FASTFETCH" -eq 1 ] && uninstall_fastfetch
    rmdir "$BACKUP_DIR" 2>/dev/null || true
    exit 0
fi

if [ "$DO_RMPC" -eq 0 ] && [ "$DO_NVIM" -eq 0 ] && [ "$DO_FASTFETCH" -eq 0 ]; then
    echo "error: indica al menos una app (--all, --rmpc, --nvim, --fastfetch) o --status." >&2
    usage >&2
    exit 1
fi

[ "$DO_RMPC" -eq 1 ] && install_rmpc
[ "$DO_NVIM" -eq 1 ] && install_nvim
[ "$DO_FASTFETCH" -eq 1 ] && install_fastfetch

echo ""
echo "Alias opcionales (añádelos solo si quieres reemplazar los comandos al usar Evoker):"
echo "  bash/zsh: alias fastfetch='evoker-fastfetch' rmpc='evoker-rmpc'"
echo "  fish:     alias fastfetch 'evoker-fastfetch'; alias rmpc 'evoker-rmpc'"
