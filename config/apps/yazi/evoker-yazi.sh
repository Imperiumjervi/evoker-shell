#!/bin/sh
# Wrapper opt-in para yazi: usa el tema TUI dinámico de Evoker únicamente cuando
# Evoker Shell está activo; fuera de Evoker ejecuta yazi normal intacto.
set -eu

EVOKER_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/evoker/yazi"
EVOKER_SOCK="${XDG_RUNTIME_DIR:-/tmp}/evoker/ipc.sock"
EVOKER_FLAG="${XDG_STATE_HOME:-$HOME/.local/state}/evoker/theme-active"

if [ -z "${YAZI_CONFIG_HOME:-}" ] \
    && [ -f "$EVOKER_DIR/theme.toml" ] \
    && { [ -S "$EVOKER_SOCK" ] || [ -f "$EVOKER_FLAG" ]; }; then
    YAZI_CONFIG_HOME="$EVOKER_DIR" exec yazi "$@"
fi

exec yazi "$@"
