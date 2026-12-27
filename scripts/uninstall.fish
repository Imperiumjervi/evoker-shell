#!/usr/bin/env fish
# Desinstalador limpio de Evoker Shell guiado por manifiesto.
# Sin sudo ni rm -rf amplios; rechaza cualquier ruta vacia o fuera de HOME / XDG_RUNTIME_DIR.

set -l purge_config 0
set -l dry_run 0
for arg in $argv
    switch "$arg"
        case "--purge-config"
            set purge_config 1
        case "--dry-run"
            set dry_run 1
        case "-h" "--help"
            echo "Uso: uninstall.fish [--purge-config] [--dry-run]"
            exit 0
        case "*"
            echo "Argumento desconocido: $arg" >&2
            exit 2
    end
end

function _path_is_under_dir
    set -l target "$argv[1]"
    set -l base (string trim -r -c "/" -- "$argv[2]")
    if test -z "$target"; or test -z "$base"
        return 1
    end
    if test (string sub -l 1 -- "$target") != "/"; or test (string sub -l 1 -- "$base") != "/"
        return 1
    end
    for seg in (string split "/" -- "$target")
        if test "$seg" = ".."
            return 1
        end
    end
    set -l prefix "$base/"
    set -l plen (string length -- "$prefix")
    if test (string length -- "$target") -le $plen
        return 1
    end
    test (string sub -l $plen -- "$target") = "$prefix"
end

function _safe_rm_file
    set -l target "$argv[1]"
    set -l base "$argv[2]"
    set -l is_dry "$argv[3]"
    if not _path_is_under_dir "$target" "$base"
        echo "ABORTADO: ruta insegura rechazada: $target (base: $base)" >&2
        exit 1
    end
    if not string match -q -- "*evoker*" "$target"
        echo "ABORTADO: ruta no perteneciente a evoker rechazada: $target" >&2
        exit 1
    end
    if test -e "$target"; or test -L "$target"
        if test "$is_dry" -eq 1
            echo "[dry-run] rm -f $target"
        else
            rm -f -- "$target"
        end
    end
end

function _safe_rmdir
    set -l target "$argv[1]"
    set -l base "$argv[2]"
    set -l is_dry "$argv[3]"
    if not _path_is_under_dir "$target" "$base"
        echo "ABORTADO: directorio inseguro rechazado: $target (base: $base)" >&2
        exit 1
    end
    if not string match -q -- "*evoker*" "$target"
        echo "ABORTADO: directorio no perteneciente a evoker rechazado: $target" >&2
        exit 1
    end
    if test -d "$target"
        if test "$is_dry" -eq 1
            echo "[dry-run] rmdir $target"
        else
            rmdir -- "$target" 2>/dev/null
        end
    end
end

if test -z "$HOME"; or test (string sub -l 1 -- "$HOME") != "/"
    echo "ABORTADO: HOME vacio o relativo." >&2
    exit 1
end

set -l cfg_base "$HOME/.config"
if set -q XDG_CONFIG_HOME; and test -n "$XDG_CONFIG_HOME"
    set cfg_base "$XDG_CONFIG_HOME"
end
set -l data_base "$HOME/.local/share"
if set -q XDG_DATA_HOME; and test -n "$XDG_DATA_HOME"
    set data_base "$XDG_DATA_HOME"
end
set -l state_base "$HOME/.local/state"
if set -q XDG_STATE_HOME; and test -n "$XDG_STATE_HOME"
    set state_base "$XDG_STATE_HOME"
end
set -l cache_base "$HOME/.cache"
if set -q XDG_CACHE_HOME; and test -n "$XDG_CACHE_HOME"
    set cache_base "$XDG_CACHE_HOME"
end

set -l cfg_dir "$cfg_base/evoker"
set -l data_dir "$data_base/evoker"
set -l state_dir "$state_base/evoker"
set -l cache_dir "$cache_base/evoker"
set -l manifest "$data_dir/manifest.txt"

for d in "$cfg_dir" "$data_dir" "$state_dir" "$cache_dir"
    if not _path_is_under_dir "$d" "$HOME"
        echo "ABORTADO: ruta XDG fuera de HOME rechazada: $d" >&2
        exit 1
    end
end

set -l rt_base ""
set -l rt_dir ""
if set -q XDG_RUNTIME_DIR; and test -n "$XDG_RUNTIME_DIR"
    set rt_base "$XDG_RUNTIME_DIR"
    set rt_dir "$rt_base/evoker"
    if not _path_is_under_dir "$rt_dir" "$rt_base"
        echo "ABORTADO: ruta runtime invalida: $rt_dir" >&2
        exit 1
    end
end

# Detener daemon evoker propio antes de borrar archivos
if test $dry_run -eq 0; and test -n "$rt_dir"
    if test -S "$rt_dir/ipc.sock"; and test -x "$HOME/.local/bin/evoker"
        "$HOME/.local/bin/evoker" ctl quit >/dev/null 2>&1
        sleep 0.3
    end
    if test -f "$rt_dir/pid"
        set -l pid (string trim < "$rt_dir/pid" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$pid"; and test -r "/proc/$pid/cmdline"
            set -l cmd (tr "\0" " " < "/proc/$pid/cmdline" 2>/dev/null)
            if string match -qr '(^|/)evoker[[:space:]]+daemon([[:space:]]|$)' -- "$cmd"
                kill -TERM "$pid" 2>/dev/null
                sleep 0.3
            end
        end
    end
end

if test $dry_run -eq 0; and test -n "$rt_dir"
    if test -f "$rt_dir/rec.pid"
        set -l rpid (string trim < "$rt_dir/rec.pid" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$rpid"; and test -r "/proc/$rpid/cmdline"
            set -l rcmd (tr "\0" " " < "/proc/$rpid/cmdline" 2>/dev/null)
            if string match -q -- "*wf-recorder*" "$rcmd"
                kill -INT "$rpid" 2>/dev/null
                sleep 0.5
                if kill -0 "$rpid" 2>/dev/null
                    kill -TERM "$rpid" 2>/dev/null
                end
            end
        end
    end
    if test -f "$rt_dir/swayidle.pid"
        set -l spid (string trim < "$rt_dir/swayidle.pid" 2>/dev/null)
        if string match -qr '^[1-9][0-9]*$' -- "$spid"; and test -r "/proc/$spid/cmdline"
            set -l scmd (tr "\0" " " < "/proc/$spid/cmdline" 2>/dev/null)
            if string match -q -- "*swayidle*" "$scmd"
                kill -TERM "$spid" 2>/dev/null
                sleep 0.2
            end
        end
    end
end

# 0. Restaurar temas de aplicaciones respaldados por Evoker antes de borrar
if test $dry_run -eq 0; and test -x "$HOME/.local/bin/evoker"
    "$HOME/.local/bin/evoker" apps suspend >/dev/null 2>&1; or true
end
if test $dry_run -eq 0; and test -f "$cfg_dir/hooks/render-themes.py"; and command -q python3
    echo "Restaurando temas de aplicaciones respaldados por Evoker..."
    python3 "$cfg_dir/hooks/render-themes.py" --disable >/dev/null 2>&1; or true
end

# 1. Borrar archivos registrados en el manifiesto
set -l manifest_paths
if test -f "$manifest"
    for line in (cat "$manifest")
        set -l trimmed (string trim -- "$line")
        if test -z "$trimmed"
            continue
        end
        if string match -q -- "file:*" "$trimmed"
            set -l p (string sub -s 6 -- "$trimmed")
            set -a manifest_paths "$p"
            _safe_rm_file "$p" "$HOME" "$dry_run"
        else
            echo "ABORTADO: entrada de manifiesto no reconocida: $trimmed" >&2
            exit 1
        end
    end
end

# 2. Borrar archivos conocidos de datos, estado, cache y runtime (sin rm -rf)
_safe_rm_file "$HOME/.local/bin/evoker" "$HOME" "$dry_run"
_safe_rm_file "$data_dir/niri-binds.example.kdl" "$HOME" "$dry_run"
_safe_rm_file "$manifest" "$HOME" "$dry_run"
_safe_rm_file "$state_dir/state.toml" "$HOME" "$dry_run"
_safe_rm_file "$state_dir/crash.log" "$HOME" "$dry_run"
_safe_rm_file "$data_dir/swayidle-evoker.example" "$HOME" "$dry_run"
_safe_rm_file "$state_dir/80-layer-rules.kdl.bak" "$HOME" "$dry_run"
_safe_rm_file "$cache_dir/sddm-theme.conf" "$HOME" "$dry_run"
for csub in http lyrics
    if test -d "$cache_dir/$csub"
        for f in "$cache_dir/$csub/"*
            if test -f "$f"
                _safe_rm_file "$f" "$HOME" "$dry_run"
            end
        end
    end
end
if test -d "$cache_dir/thumbs"
    for f in "$cache_dir/thumbs/"*.png
        if test -e "$f"
            _safe_rm_file "$f" "$HOME" "$dry_run"
        end
    end
end
if test -n "$rt_dir"
    _safe_rm_file "$rt_dir/ipc.sock" "$rt_base" "$dry_run"
    _safe_rm_file "$rt_dir/pid" "$rt_base" "$dry_run"
    _safe_rm_file "$rt_dir/caffeine" "$rt_base" "$dry_run"
    _safe_rm_file "$rt_dir/rec.pid" "$rt_base" "$dry_run"
    _safe_rm_file "$rt_dir/swayidle.pid" "$rt_base" "$dry_run"
    _safe_rm_file "$rt_dir/session-locked" "$rt_base" "$dry_run"
    _safe_rmdir "$rt_dir" "$rt_base" "$dry_run"
end

if test $purge_config -eq 1
    _safe_rm_file "$cfg_dir/hooks/render-themes.py" "$HOME" "$dry_run"
    _safe_rm_file "$cfg_dir/hooks/on-palette-change.sh" "$HOME" "$dry_run"
    _safe_rm_file "$cfg_dir/hooks/on-palette-change.fish" "$HOME" "$dry_run"
    _safe_rmdir "$cfg_dir/hooks" "$HOME" "$dry_run"
    _safe_rm_file "$cfg_dir/config.toml" "$HOME" "$dry_run"
    _safe_rm_file "$cfg_dir/swayidle.conf" "$HOME" "$dry_run"
    _safe_rmdir "$cfg_dir" "$HOME" "$dry_run"
else
    _safe_rmdir "$cfg_dir/hooks" "$HOME" "$dry_run"
end

_safe_rmdir "$cache_dir/thumbs" "$HOME" "$dry_run"
_safe_rmdir "$cache_dir/http" "$HOME" "$dry_run"
_safe_rmdir "$cache_dir/lyrics" "$HOME" "$dry_run"
_safe_rmdir "$cache_dir" "$HOME" "$dry_run"
_safe_rmdir "$state_dir" "$HOME" "$dry_run"
_safe_rmdir "$data_dir" "$HOME" "$dry_run"

if test $dry_run -eq 1
    echo "[dry-run] Simulacion completa (sin borrar archivos)."
    exit 0
end

# 3. Verificacion de restos propios
set -l leftovers 0
for p in $manifest_paths "$HOME/.local/bin/evoker" "$data_dir" "$state_dir" "$cache_dir"
    if test -e "$p"; or test -L "$p"
        echo "Resto encontrado: $p"
        set leftovers (math $leftovers + 1)
    end
end
if test $purge_config -eq 1; and test -e "$cfg_dir"
    echo "Resto encontrado: $cfg_dir"
    set leftovers (math $leftovers + 1)
end
if test -n "$rt_dir"; and test -e "$rt_dir"
    echo "Resto encontrado: $rt_dir"
    set leftovers (math $leftovers + 1)
end
echo "Desinstalacion completa. Restos propios: $leftovers"
test $leftovers -eq 0
