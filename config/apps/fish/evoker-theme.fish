# Tema TUI aislado de Evoker Shell para Fish (100% set -g, hot-reload por mtime).
# Se activa SOLO cuando Evoker está en ejecución; jamás modifica variables universales
# ni interfiere con iNiR u otra shell cuando Evoker está apagado.

function _evoker_is_active
    set -l rt_dir "/tmp/evoker"
    if set -q XDG_RUNTIME_DIR; and test -n "$XDG_RUNTIME_DIR"
        set rt_dir "$XDG_RUNTIME_DIR/evoker"
    end
    set -l pid_file "$rt_dir/pid"
    set -l sock "$rt_dir/ipc.sock"
    set -l state_base "$HOME/.local/state"
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        set state_base "$XDG_STATE_HOME"
    end
    test -f "$state_base/evoker/apps/terminals"; or return 1
    if test -f "$pid_file"
        set -l pid (string trim < "$pid_file" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$pid"; and test -r "/proc/$pid/cmdline"; and test -S "$sock"
            return 0
        end
        return 1
    end
    if test -S "$sock"
        return 0
    end
    test -f "$state_base/evoker/theme-active"
end

if not _evoker_is_active
    return 0
end

set -g _evoker_pal_mtime 0

function _evoker_palette_file
    set -l state_base "$HOME/.local/state"
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        set state_base "$XDG_STATE_HOME"
    end
    set -l iso "$state_base/evoker/themes/fish/palette.fish"
    if test -f "$iso"
        echo "$iso"
        return 0
    end
    set -l cache_base "$HOME/.cache"
    if set -q XDG_CACHE_HOME; and test -n "$XDG_CACHE_HOME"
        set cache_base "$XDG_CACHE_HOME"
    end
    echo "$cache_base/evoker/palette.fish"
end

function _evoker_sequences_file
    set -l state_base "$HOME/.local/state"
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        set state_base "$XDG_STATE_HOME"
    end
    set -l iso "$state_base/evoker/themes/terminals/sequences.txt"
    if test -f "$iso"
        echo "$iso"
        return 0
    end
    set -l cache_base "$HOME/.cache"
    if set -q XDG_CACHE_HOME; and test -n "$XDG_CACHE_HOME"
        set cache_base "$XDG_CACHE_HOME"
    end
    echo "$cache_base/evoker/terminal-sequences.txt"
end

function _evoker_sync_fish_palette --on-event fish_prompt
    if not _evoker_is_active
        return 0
    end
    set -l pf (_evoker_palette_file)
    if not test -f "$pf"
        return 0
    end
    set -l mtime (stat -c %Y "$pf" 2>/dev/null; or echo 0)
    if test "$mtime" = "$_evoker_pal_mtime"
        return 0
    end
    set -g _evoker_pal_mtime "$mtime"
    source "$pf"

    set -l c_fg (string replace -r '^#' '' -- "$EVOKER_FG")
    set -l c_muted (string replace -r '^#' '' -- "$EVOKER_MUTED")
    set -l c_acc1 (string replace -r '^#' '' -- "$EVOKER_ACCENT1")
    set -l c_acc2 (string replace -r '^#' '' -- "$EVOKER_ACCENT2")
    set -l c_surf (string replace -r '^#' '' -- "$EVOKER_SURFACE")
    test -n "$c_fg"; or set c_fg E6EDF3
    test -n "$c_muted"; or set c_muted 7D93A8
    test -n "$c_acc1"; or set c_acc1 5FC3D9
    test -n "$c_acc2"; or set c_acc2 5CC9A7
    test -n "$c_surf"; or set c_surf 171F29

    set -g fish_color_normal $c_fg
    set -g fish_color_command $c_acc1
    set -g fish_color_keyword $c_acc2
    set -g fish_color_param $c_fg
    set -g fish_color_quote $c_acc2
    set -g fish_color_redirection $c_acc1
    set -g fish_color_operator $c_acc2
    set -g fish_color_escape $c_acc2
    set -g fish_color_comment $c_muted
    set -g fish_color_autosuggestion $c_muted
    set -g fish_color_cwd $c_acc1
    set -g fish_color_error E06C75
    set -g fish_color_valid_path --underline
    set -g fish_color_selection --background=$c_surf
    set -g fish_color_search_match --background=$c_surf
end

set -l seq_file (_evoker_sequences_file)
if test -f "$seq_file"
    cat "$seq_file"
end
_evoker_sync_fish_palette

function fish_prompt
    set -l last_status $status
    set -l acc1 (string replace -r '^#' '' -- "$EVOKER_ACCENT1")
    set -l acc2 (string replace -r '^#' '' -- "$EVOKER_ACCENT2")
    set -l muted (string replace -r '^#' '' -- "$EVOKER_MUTED")
    test -n "$acc1"; or set acc1 5FC3D9
    test -n "$acc2"; or set acc2 5CC9A7
    test -n "$muted"; or set muted 7D93A8

    set_color $muted
    printf '['
    set_color --bold $acc1
    printf '%s' (prompt_pwd)
    set_color normal
    set_color $muted
    printf ']'

    set -l git_branch (command git symbolic-ref --short HEAD 2>/dev/null)
    if test -n "$git_branch"
        printf ' ['
        set_color $acc2
        printf '%s' "$git_branch"
        set_color $muted
        printf ']'
    end

    if test $last_status -ne 0
        set_color E06C75
        printf ' [ERR:%d]' $last_status
    end

    set_color --bold $acc2
    printf ' > '
    set_color normal
end

function fish_right_prompt
    set -l muted (string replace -r '^#' '' -- "$EVOKER_MUTED")
    test -n "$muted"; or set muted 7D93A8
    set_color $muted
    if test -n "$CMD_DURATION"; and test "$CMD_DURATION" -gt 1000
        set -l secs (math -s1 "$CMD_DURATION / 1000")
        printf '%ss | ' "$secs"
    end
    printf 'evoker'
    set_color normal
end
