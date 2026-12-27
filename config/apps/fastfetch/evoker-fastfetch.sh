#!/bin/sh
# Wrapper opt-in para fastfetch: usa la configuración aislada de Evoker (capa de colores
# no destructiva sobre tu config.jsonc) únicamente cuando Evoker está activo Y fastfetch [ON].
set -eu

EVOKER_CFG="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/fastfetch/config.jsonc"
EVOKER_RT="${XDG_RUNTIME_DIR:-/tmp}/evoker"
EVOKER_SOCK="$EVOKER_RT/ipc.sock"
EVOKER_PID="$EVOKER_RT/pid"
STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/evoker"
EVOKER_FLAG="$STATE_DIR/theme-active"
APP_MARKER="$STATE_DIR/apps/fastfetch"

evoker_is_active() {
    if [ -f "$EVOKER_PID" ]; then
        pid=$(tr -d '[:space:]' < "$EVOKER_PID" 2>/dev/null || true)
        [ -n "$pid" ] && [ -r "/proc/$pid/cmdline" ] && [ -S "$EVOKER_SOCK" ]
        return $?
    fi
    [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]
}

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
    && [ -f "$APP_MARKER" ] \
    && [ -f "$EVOKER_CFG" ] \
    && evoker_is_active; then
    exec fastfetch -c "$EVOKER_CFG" "$@"
fi

exec fastfetch "$@"
