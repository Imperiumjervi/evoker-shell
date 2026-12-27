# Adaptador Evoker Shell para niri-shell-switcher (runtime=binary, Etapa 3).
# Gestiona evoker daemon, backdrop temporal, swayidle opcional y limpieza de wf-recorder/marcadores
# sin tocar ~/.config/niri/config.d/50-startup.kdl ni interferir con iNiR o Noctalia.

set -g EVOKER_REGEX '(^|/)evoker[[:space:]]+daemon([[:space:]]|$)'
set -g EVOKER_BACKDROP_START "// >>> evoker-backdrop >>>"
set -g EVOKER_BACKDROP_END "// <<< evoker-backdrop <<<"

function _evoker_bin
    if test -x "$HOME/.local/bin/evoker"
        echo "$HOME/.local/bin/evoker"
    else if command -q evoker
        command -s evoker
    else
        echo "$HOME/.local/bin/evoker"
    end
end

function _evoker_rt_dir
    if set -q XDG_RUNTIME_DIR; and test -n "$XDG_RUNTIME_DIR"
        echo "$XDG_RUNTIME_DIR/evoker"
    else
        echo "/tmp/evoker-"(id -u)
    end
end

function _evoker_cfg_dir
    if set -q XDG_CONFIG_HOME; and test -n "$XDG_CONFIG_HOME"
        echo "$XDG_CONFIG_HOME/evoker"
    else
        echo "$HOME/.config/evoker"
    end
end

function _evoker_state_dir
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        echo "$XDG_STATE_HOME/evoker"
    else
        echo "$HOME/.local/state/evoker"
    end
end

function _evoker_sock
    echo (_evoker_rt_dir)"/ipc.sock"
end

function _evoker_pid_file
    echo (_evoker_rt_dir)"/pid"
end

function _evoker_backdrop_enable
    set -l rules "$HOME/.config/niri/config.d/80-layer-rules.kdl"
    if not test -f "$rules"
        return 0
    end
    if grep -qF "$EVOKER_BACKDROP_START" "$rules" 2>/dev/null
        return 0
    end
    set -l sdir (_evoker_state_dir)
    mkdir -p "$sdir" 2>/dev/null
    set -l bak "$sdir/80-layer-rules.kdl.bak"
    if not test -f "$bak"
        cp -a "$rules" "$bak" 2>/dev/null
    end
    printf '%s\n' "$EVOKER_BACKDROP_START" "layer-rule {" '    match namespace="^evoker:backdrop$"' "    place-within-backdrop true" "    opacity 1.0" "}" "$EVOKER_BACKDROP_END" >> "$rules"
    niri msg action load-config-file >/dev/null 2>&1; or true
end

function _evoker_backdrop_disable
    set -l rules "$HOME/.config/niri/config.d/80-layer-rules.kdl"
    set -l bak (_evoker_state_dir)"/80-layer-rules.kdl.bak"
    if test -f "$rules"; and grep -qF "$EVOKER_BACKDROP_START" "$rules" 2>/dev/null
        set -l tmp "$rules.evoker.tmp"
        awk -v s="$EVOKER_BACKDROP_START" -v e="$EVOKER_BACKDROP_END" '$0==s{skip=1;next} $0==e{skip=0;next} !skip{print}' "$rules" > "$tmp"
        and mv "$tmp" "$rules"
        niri msg action load-config-file >/dev/null 2>&1; or true
    end
    rm -f "$bak" 2>/dev/null
end


set -g EVOKER_STYLE_START "// >>> evoker:style start"
set -g EVOKER_STYLE_END "// <<< evoker:style end"

function _evoker_style_enable
    set -l extra "$HOME/.config/niri/config.d/90-user-extra.kdl"
    if not test -f "$extra"
        return 0
    end
    if not grep -qF "$EVOKER_STYLE_START" "$extra" 2>/dev/null
        printf "%s
" "$EVOKER_STYLE_START" "window-rule {" "    geometry-corner-radius 0" "    clip-to-geometry true" "}" "$EVOKER_STYLE_END" >> "$extra"
        niri msg action load-config-file >/dev/null 2>&1; or true
    end
end

function _evoker_style_disable
    set -l extra "$HOME/.config/niri/config.d/90-user-extra.kdl"
    if test -f "$extra"; and grep -qF "$EVOKER_STYLE_START" "$extra" 2>/dev/null
        set -l tmp "$extra.evoker.tmp"
        awk -v s="$EVOKER_STYLE_START" -v e="$EVOKER_STYLE_END" '$0==s{skip=1;next} $0==e{skip=0;next} !skip{print}' "$extra" > "$tmp"
        and mv "$tmp" "$extra"
        niri msg action load-config-file >/dev/null 2>&1; or true
    end
end

function _evoker_theme_enable
    set -l sdir (_evoker_state_dir)
    set -l bak_dir "$sdir/backups/apps"
    mkdir -p "$sdir" "$bak_dir" 2>/dev/null
    touch "$sdir/theme-active"

    set -l bin (_evoker_bin)
    if test -x "$bin"
        "$bin" apps resume >/dev/null 2>&1; or true
    end

    if test -x "$HOME/.config/evoker/hooks/render-themes.py"
        python3 "$HOME/.config/evoker/hooks/render-themes.py" --enable --from-wallpaper >/dev/null 2>&1; or true
    end

    # Respaldo y activación opcional de Spicetify únicamente si el usuario habilitó desktop_apps
    if test -f "$sdir/apps/desktop_apps"; and command -q spicetify; and test -f "$HOME/.config/spicetify/config-xpui.ini"
        set -l bak "$bak_dir/spicetify-prev.txt"
        set -l cur_t (awk -F= '/^current_theme/{gsub(/[[:space:]]/,"",$2); print $2; exit}' "$HOME/.config/spicetify/config-xpui.ini")
        set -l cur_c (awk -F= '/^color_scheme/{gsub(/[[:space:]]/,"",$2); print $2; exit}' "$HOME/.config/spicetify/config-xpui.ini")
        if not test -f "$bak"; and test -n "$cur_t"; and test "$cur_t" != "EvokerTUI"
            printf '%s\n%s\n' "$cur_t" "$cur_c" > "$bak"
        end
        if test "$cur_t" != "EvokerTUI"; or test "$cur_c" != "evoker"
            spicetify config current_theme EvokerTUI color_scheme evoker >/dev/null 2>&1
            nohup spicetify apply -n >/dev/null 2>&1 &
            disown
        end
    end
end

function _evoker_restore_spicetify_file
    set -l bak "$argv[1]"
    if not command -q spicetify; or not test -f "$bak"
        return 0
    end
    set -l lines (cat "$bak")
    set -l prev_t ""
    set -l prev_c ""
    if test (count $lines) -ge 1
        set prev_t (string trim -- "$lines[1]")
    end
    if test (count $lines) -ge 2
        set prev_c (string trim -- "$lines[2]")
    end
    if test -n "$prev_t"
        spicetify config current_theme "$prev_t" >/dev/null 2>&1
    end
    if test -n "$prev_c"
        spicetify config color_scheme "$prev_c" >/dev/null 2>&1
    end
    rm -f "$bak" 2>/dev/null
    nohup spicetify apply -n >/dev/null 2>&1 &
    disown
end

function _evoker_theme_disable
    set -l sdir (_evoker_state_dir)
    set -l bak_dir "$sdir/backups/apps"
    rm -f "$sdir/theme-active" 2>/dev/null

    # Restaura Vesktop, Spicetify, GTK 3/4, terminales y btop manteniendo marcadores opt-in
    set -l bin (_evoker_bin)
    if test -x "$bin"
        "$bin" apps suspend >/dev/null 2>&1; or true
    end

    if test -x "$HOME/.config/evoker/hooks/render-themes.py"
        python3 "$HOME/.config/evoker/hooks/render-themes.py" --disable >/dev/null 2>&1; or true
    end

    _evoker_restore_spicetify_file "$bak_dir/spicetify-prev.txt"
    _evoker_restore_spicetify_file "$sdir/spicetify-prev.txt"

    # Si existe una paleta OSC de iNiR/quickshell, re-enviarla a terminales interactivos abiertos
    set -l other_seq "$HOME/.local/state/quickshell/user/generated/terminal/sequences.txt"
    if test -f "$other_seq"; and test -d /dev/pts
        set -l my_uid (id -u)
        for pty in /dev/pts/*
            if string match -qr '/[0-9]+$' -- "$pty"; and test -w "$pty"
                set -l puid (stat -c %u "$pty" 2>/dev/null; or echo "")
                if test "$puid" = "$my_uid"
                    cat "$other_seq" > "$pty" 2>/dev/null; or true
                end
            end
        end
    end
end

function _evoker_swayidle_start
    if not command -q swayidle
        echo "evoker: aviso: swayidle no instalado; inactividad automatica desactivada." >&2
        return 0
    end
    set -l conf (_evoker_cfg_dir)"/swayidle.conf"
    if not test -f "$conf"
        return 0
    end
    set -l rt (_evoker_rt_dir)
    mkdir -p "$rt" 2>/dev/null
    set -l pf "$rt/swayidle.pid"
    if test -f "$pf"
        set -l old_pid (string trim < "$pf" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$old_pid"; and test -r "/proc/$old_pid/cmdline"
            set -l cmd (tr "\0" " " < "/proc/$old_pid/cmdline" 2>/dev/null)
            if string match -q -- "*swayidle*" "$cmd"
                return 0
            end
        end
        rm -f "$pf" 2>/dev/null
    end
    setsid swayidle -w -C "$conf" >/dev/null 2>&1 &
    set -l spid $last_pid
    disown $spid 2>/dev/null
    if string match -qr '^[1-9][0-9]*$' -- "$spid"
        echo $spid > "$pf"
    end
end

function _evoker_swayidle_stop
    set -l pf (_evoker_rt_dir)"/swayidle.pid"
    if test -f "$pf"
        set -l pid (string trim < "$pf" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$pid"; and test -r "/proc/$pid/cmdline"
            set -l cmd (tr "\0" " " < "/proc/$pid/cmdline" 2>/dev/null)
            if string match -q -- "*swayidle*" "$cmd"
                kill -TERM "$pid" 2>/dev/null
                for i in (seq 1 10)
                    if not kill -0 "$pid" 2>/dev/null
                        break
                    end
                    sleep 0.1
                end
            end
        end
        rm -f "$pf" 2>/dev/null
    end
end

function _evoker_rec_stop
    set -l pf (_evoker_rt_dir)"/rec.pid"
    if test -f "$pf"
        set -l pid (string trim < "$pf" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$pid"; and test -r "/proc/$pid/cmdline"
            set -l cmd (tr "\0" " " < "/proc/$pid/cmdline" 2>/dev/null)
            if string match -q -- "*wf-recorder*" "$cmd"
                kill -INT "$pid" 2>/dev/null
                for i in (seq 1 25)
                    if not kill -0 "$pid" 2>/dev/null
                        break
                    end
                    sleep 0.1
                end
                if kill -0 "$pid" 2>/dev/null
                    kill -TERM "$pid" 2>/dev/null
                end
            end
        end
        rm -f "$pf" 2>/dev/null
    end
end

function adapter_meta
    echo "NAME=evoker"
    echo "DISPLAY_NAME=Evoker Shell"
    echo "DESCRIPTION=Shell Wayland nativa en Rust (TUI opaca, bajo RSS)"
    echo "ICON=$PROJECT_ROOT/assets/logos/default.svg"
    echo "RUNTIME=binary"
    echo "EXCLUSIVE_DBUS=1"
    echo "CONFIG_DIR=$HOME/.config/evoker"
end

function adapter_check
    set -l missing
    set -l bin (_evoker_bin)
    if not test -x "$bin"
        set -a missing "falta binario ejecutable $bin (ejecuta scripts/install.fish)"
    end
    if not command -q setsid
        set -a missing "falta binario setsid"
    end
    if test (count $missing) -gt 0
        string join "; " -- $missing
        return 1
    end
    return 0
end

function adapter_status
    if rt_binary_status evoker "$EVOKER_REGEX"
        return 0
    end
    set -l pf (_evoker_pid_file)
    if test -f "$pf"
        set -l pid (string trim < "$pf" 2>/dev/null)
        if _rt_pid_valid "$pid" "$EVOKER_REGEX"
            return 0
        end
    end
    return 1
end

function adapter_start
    _evoker_backdrop_enable
    _evoker_style_enable
    _evoker_theme_enable
    _evoker_swayidle_start
    set -l bin (_evoker_bin)
    rt_binary_start evoker "$EVOKER_REGEX" (_rt_log_dir)"/evoker.log" "$bin" daemon
end

function adapter_is_ready
    if not adapter_status
        return 1
    end
    set -l sock (_evoker_sock)
    if not test -S "$sock"
        return 1
    end
    set -l bin (_evoker_bin)
    "$bin" ctl ping >/dev/null 2>&1
end

function adapter_stop
    set -l bin (_evoker_bin)
    set -l sock (_evoker_sock)
    if test -S "$sock"; and test -x "$bin"
        "$bin" ctl quit >/dev/null 2>&1
        for i in (seq 1 25)
            if not adapter_status
                rm -f (_rt_runtime_dir)"/evoker.pid" (_rt_runtime_dir)"/evoker.started_at"
                _evoker_rec_stop
                _evoker_swayidle_stop
                rm -f (_evoker_rt_dir)"/caffeine" 2>/dev/null
                _evoker_theme_disable
                _evoker_style_disable
                _evoker_backdrop_disable
                return 0
            end
            sleep 0.1
        end
    end
    rt_binary_stop evoker "$EVOKER_REGEX" 5
    set -l pf (_evoker_pid_file)
    if test -f "$pf"
        set -l pid (string trim < "$pf" 2>/dev/null)
        if _rt_pid_valid "$pid" "$EVOKER_REGEX"
            _rt_stop_pid "$pid" "$EVOKER_REGEX" 5
        end
    end
    _evoker_rec_stop
    _evoker_swayidle_stop
    rm -f (_evoker_rt_dir)"/caffeine" 2>/dev/null
    _evoker_theme_disable
    _evoker_style_disable
    _evoker_backdrop_disable
    not adapter_status
end

function adapter_action
    set -l action $argv[1]
    set -l bin (_evoker_bin)
    if not test -x "$bin"
        echo "evoker: binario no encontrado en $bin" >&2
        return 1
    end
    switch "$action"
        case "launcher"
            "$bin" ctl launcher toggle apps
        case "ascii" "launcher-ascii"
            "$bin" ctl launcher toggle ascii
        case "clip" "clipboard" "launcher-clip"
            "$bin" ctl launcher toggle clip
        case "gallery" "wallpaper"
            "$bin" ctl gallery toggle
        case "screenshot" "cap"
            if test (count $argv) -ge 2
                "$bin" ctl cap $argv[2]
            else
                "$bin" ctl cap ui
            end
        case "screenshot-screen"
            "$bin" ctl cap screen
        case "screenshot-window"
            "$bin" ctl cap window
        case "rec"
            if test (count $argv) -ge 2
                "$bin" ctl rec $argv[2]
            else
                "$bin" ctl rec toggle
            end
        case "window-switcher"
            niri msg action toggle-overview
        case "calendar"
            "$bin" ctl calendar toggle
        case "weather"
            "$bin" ctl weather refresh
        case "media"
            if test (count $argv) -ge 2
                "$bin" ctl media $argv[2]
            else
                "$bin" ctl media toggle
            end
        case "lyrics"
            "$bin" ctl lyrics toggle
        case "quick"
            "$bin" ctl quick toggle
        case "dnd"
            if test (count $argv) -ge 2
                "$bin" ctl dnd $argv[2]
            else
                "$bin" ctl dnd toggle
            end
        case "caffeine"
            if test (count $argv) -ge 2
                "$bin" ctl caffeine $argv[2]
            else
                "$bin" ctl caffeine toggle
            end
        case "wifi"
            if test (count $argv) -ge 2
                "$bin" ctl wifi $argv[2]
            else
                "$bin" ctl wifi toggle
            end
        case "bluetooth"
            if test (count $argv) -ge 2
                "$bin" ctl bluetooth $argv[2]
            else
                "$bin" ctl bluetooth toggle
            end
        case "audio"
            if test (count $argv) -ge 2
                switch "$argv[2]"
                    case "volumeUp" "up"
                        wpctl set-volume -l 1.5 @DEFAULT_AUDIO_SINK@ 5%+
                        "$bin" ctl osd show volume >/dev/null 2>&1
                    case "volumeDown" "down"
                        wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%-
                        "$bin" ctl osd show volume >/dev/null 2>&1
                    case "mute"
                        wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle
                        "$bin" ctl osd show volume >/dev/null 2>&1
                    case "micMute"
                        wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle
                    case "*"
                        "$bin" ctl audio toggle
                end
            else
                "$bin" ctl audio toggle
            end
        case "metrics"
            "$bin" ctl metrics toggle
        case "lock"
            "$bin" ctl lock
        case "power" "power-menu" "session"
            "$bin" ctl power toggle
        case "power-profile" "profile"
            "$bin" ctl power-profile toggle
        case "osd"
            if test (count $argv) -ge 2
                "$bin" ctl osd show $argv[2..-1]
            else
                "$bin" ctl osd show volume
            end
        case "notifications-clear"
            "$bin" ctl notifications clear
        case "bar-toggle"
            "$bin" ctl bar toggle
        case "bar-top"
            "$bin" ctl bar toggle top
        case "bar-bottom"
            "$bin" ctl bar toggle bottom
        case "reload"
            "$bin" ctl reload
        case "settings"
            "$bin" ctl settings toggle
        case "close-window"
            niri msg action close-window
        case "brightness"
            set -l sub "increment"
            if test (count $argv) -ge 2
                set sub "$argv[2]"
            end
            switch "$sub"
                case "increment" "up"
                    brightnessctl set +5% >/dev/null 2>&1
                    "$bin" ctl osd show brightness >/dev/null 2>&1
                case "decrement" "down"
                    brightnessctl set 5%- >/dev/null 2>&1
                    "$bin" ctl osd show brightness >/dev/null 2>&1
            end
        case "*"
            echo "evoker: accion '$action' no soportada." >&2
            return 1
    end
end
