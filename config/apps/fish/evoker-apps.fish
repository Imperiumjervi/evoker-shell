# Despachador condicional de Fish para apps opt-in de Evoker Shell.
# Regla de oro: una app usa su wrapper de Evoker ÚNICAMENTE si:
#   (Evoker está en ejecución) Y (su toggle en [ THEMED APPS ] está [ON]).
# Fuera de Evoker o con el toggle [OFF], ejecuta directamente `command <app>`.

function _evoker_shell_running
    set -l rt_dir "/tmp/evoker"
    if set -q XDG_RUNTIME_DIR; and test -n "$XDG_RUNTIME_DIR"
        set rt_dir "$XDG_RUNTIME_DIR/evoker"
    end
    set -l pid_file "$rt_dir/pid"
    set -l sock "$rt_dir/ipc.sock"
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
    set -l state_base "$HOME/.local/state"
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        set state_base "$XDG_STATE_HOME"
    end
    test -f "$state_base/evoker/theme-active"
end

function _evoker_app_enabled
    set -l marker "$argv[1]"
    set -l state_base "$HOME/.local/state"
    if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
        set state_base "$XDG_STATE_HOME"
    end
    test -f "$state_base/evoker/apps/$marker"; and _evoker_shell_running
end

function _evoker_dispatch_app
    set -l cmd_name "$argv[1]"
    set -l marker "$argv[2]"
    set -l wrapper "$HOME/.local/bin/evoker-$cmd_name"
    if _evoker_app_enabled "$marker"; and test -x "$wrapper"
        "$wrapper" $argv[3..-1]
    else
        command $cmd_name $argv[3..-1]
    end
end

function rmpc --wraps rmpc
    _evoker_dispatch_app rmpc rmpc $argv
end

function fastfetch --wraps fastfetch
    _evoker_dispatch_app fastfetch fastfetch $argv
end

function yazi --wraps yazi
    _evoker_dispatch_app yazi yazi $argv
end

function lazygit --wraps lazygit
    _evoker_dispatch_app lazygit lazygit $argv
end

function kitty --wraps kitty
    _evoker_dispatch_app kitty terminals $argv
end
