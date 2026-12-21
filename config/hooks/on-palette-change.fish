#!/usr/bin/env fish
python3 "$HOME/.config/evoker/hooks/render-themes.py" $argv
if test -f "$HOME/.local/state/evoker/theme-active"; and command -q spicetify
    nohup spicetify refresh >/dev/null 2>&1 &
    disown
end
