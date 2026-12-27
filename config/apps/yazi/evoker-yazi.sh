#!/bin/sh
# Wrapper opt-in para yazi: usa el tema TUI aislado de Evoker únicamente cuando Evoker
# está activo Y yazi está [ON] en [ THEMED APPS ], sin tocar ~/.config/yazi/theme.toml.
set -eu

EVOKER_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/yazi"
EVOKER_RT="${XDG_RUNTIME_DIR:-/tmp}/evoker"
EVOKER_SOCK="$EVOKER_RT/ipc.sock"
EVOKER_PID="$EVOKER_RT/pid"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/evoker"
EVOKER_FLAG="$STATE_DIR/theme-active"
APP_MARKER="$STATE_DIR/apps/yazi"

evoker_is_active() {
    if [ -f "$EVOKER_PID" ]; then
        pid=$(tr -d '[:space:]' < "$EVOKER_PID" 2>/dev/null || true)
        [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && [ -S "$EVOKER_SOCK" ]
        return $?
    fi
    [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]
}

if [ -z "${YAZI_CONFIG_HOME:-}" ] \
    && [ -f "$APP_MARKER" ] \
    && [ -f "$EVOKER_DIR/theme.toml" ] \
    && evoker_is_active; then
    YAZI_CONFIG_HOME="$EVOKER_DIR" exec yazi "$@"
fi

exec yazi "$@"
