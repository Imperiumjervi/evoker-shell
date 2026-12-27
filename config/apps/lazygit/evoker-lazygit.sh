#!/bin/sh
# Wrapper opt-in para lazygit: usa el tema TUI dinámico de Evoker únicamente cuando
# Evoker Shell está activo Y lazygit está [ON] en [ THEMED APPS ].
set -eu

EVOKER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/lazygit/config.yml"
EVOKER_RT="${XDG_RUNTIME_DIR:-/tmp}/evoker"
EVOKER_SOCK="$EVOKER_RT/ipc.sock"
EVOKER_PID="$EVOKER_RT/pid"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/evoker"
EVOKER_FLAG="$STATE_DIR/theme-active"
APP_MARKER="$STATE_DIR/apps/lazygit"

evoker_is_active() {
    if [ -f "$EVOKER_PID" ]; then
        pid=$(tr -d '[:space:]' < "$EVOKER_PID" 2>/dev/null || true)
        [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && [ -S "$EVOKER_SOCK" ]
        return $?
    fi
    [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]
}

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
    && [ -f "$APP_MARKER" ] \
    && [ -f "$EVOKER_CFG" ] \
    && evoker_is_active; then
    USER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/lazygit/config.yml"
    if [ -f "$USER_CFG" ]; then
        exec lazygit --use-config-file="$USER_CFG,$EVOKER_CFG" "$@"
    fi
    exec lazygit --use-config-file="$EVOKER_CFG" "$@"
fi

exec lazygit "$@"
