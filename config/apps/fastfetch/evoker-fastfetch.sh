#!/bin/sh
# Wrapper opt-in para fastfetch: usa la configuración TUI de Evoker (solo logo de distro
# con colores vivos de palette.json) únicamente cuando Evoker Shell está activo.
# Fuera de Evoker delega directo a fastfetch sin tocar ~/.config/fastfetch/.
set -eu

EVOKER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/fastfetch/config.jsonc"
EVOKER_SOCK="${XDG_RUNTIME_DIR:-/tmp}/evoker/ipc.sock"
EVOKER_FLAG="${XDG_STATE_HOME:-$HOME/.local/state}/evoker/theme-active"

has_config_arg=0
for arg in "$@"; do
    case "$arg" in
        -c|--config|--config=*)
            has_config_arg=1
            break
            ;;
    esac
done

if [ "$has_config_arg" -eq 0 ] \
    && [ -f "$EVOKER_CFG" ] \
    && { [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]; }; then
    exec fastfetch -c "$EVOKER_CFG" "$@"
fi

exec fastfetch "$@"
