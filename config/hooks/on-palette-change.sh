#!/bin/sh
set -eu
HOOK="$HOME/.config/evoker/hooks/render-themes.py"
[ -f "$HOOK" ] || exit 0
python3 "$HOOK" "$@"
if [ -f "$HOME/.local/state/evoker/theme-active" ] && command -v spicetify >/dev/null 2>&1; then
    nohup spicetify refresh >/dev/null 2>&1 &
fi
