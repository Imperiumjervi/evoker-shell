#!/bin/sh
# Wrapper opt-in para lazygit: usa el tema TUI dinámico de Evoker únicamente cuando
# Evoker Shell está activo; fuera de Evoker ejecuta lazygit normal intacto.
set -eu

EVOKER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/lazygit/config.yml"
EVOKER_SOCK="${XDG_RUNTIME_DIR:-/tmp}/evoker/ipc.sock"
EVOKER_FLAG="${XDG_STATE_HOME:-$HOME/.local/state}/evoker/theme-active"

has_cfg_arg=0
for arg in "$@"; do
    case "$arg" in
        -ucf|--use-config-file|--use-config-file=*)
            has_cfg_arg=1
            break
            ;;
    esac
done

if [ "$has_cfg_arg" -eq 0 ] \
    && [ -f "$EVOKER_CFG" ] \
    && { [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]; }; then
    USER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/lazygit/config.yml"
    if [ -f "$USER_CFG" ]; then
        exec lazygit --use-config-file="$USER_CFG,$EVOKER_CFG" "$@"
    fi
    exec lazygit --use-config-file="$EVOKER_CFG" "$@"
fi

exec lazygit "$@"
