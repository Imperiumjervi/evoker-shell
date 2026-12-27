#!/bin/sh
# Wrapper opt-in para kitty: inyecta el tema aislado de Evoker únicamente cuando Evoker
# Shell está activo; fuera de Evoker lanza kitty respetando intacto el tema de otra shell.
set -eu

EVOKER_THEME="${XDG_STATE_HOME:-$HOME/.local/state}/evoker/themes/terminals/kitty.conf"
EVOKER_RT="${XDG_RUNTIME_DIR:-/tmp}/evoker"
EVOKER_SOCK="$EVOKER_RT/ipc.sock"
EVOKER_PID="$EVOKER_RT/pid"
EVOKER_FLAG="${XDG_STATE_HOME:-$HOME/.local/state}/evoker/theme-active"

evoker_is_active() {
    if [ -f "$EVOKER_PID" ]; then
        pid=$(tr -d '[:space:]' < "$EVOKER_PID" 2>/dev/null || true)
        [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && [ -S "$EVOKER_SOCK" ]
        return $?
    fi
    [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]
}

if [ -f "$EVOKER_THEME" ] && evoker_is_active; then
    exec kitty -o "include=$EVOKER_THEME" "$@"
fi

exec kitty "$@"
