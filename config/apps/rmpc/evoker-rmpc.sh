#!/bin/sh
# Wrapper opt-in para rmpc: usa la configuración y tema dinámico de Evoker
# únicamente cuando Evoker Shell está activo; fuera de Evoker ejecuta rmpc normal.
set -eu

EVOKER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/rmpc/config.ron"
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
    exec rmpc --config "$EVOKER_CFG" "$@"
fi

exec rmpc "$@"
