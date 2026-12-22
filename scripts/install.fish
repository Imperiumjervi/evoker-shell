#!/usr/bin/env fish
# Instalador nivel usuario de Evoker Shell (sin sudo, guiado por manifiesto).

set -l skip_build 0
set -l install_switcher 1
set -l app_themes "ask"
set -l install_sddm 0
for arg in $argv
    switch "$arg"
        case "--skip-build"
            set skip_build 1
        case "--no-switcher"
            set install_switcher 0
        case "--with-app-themes"
            set app_themes "yes"
        case "--no-app-themes"
            set app_themes "no"
        case "--with-sddm"
            set install_sddm 1
        case "-h" "--help"
            echo "Uso: install.fish [--skip-build] [--no-switcher] [--with-app-themes | --no-app-themes] [--with-sddm]"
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

if test -z "$HOME"; or test (string sub -l 1 -- "$HOME") != "/"
    echo "Error: HOME invalido." >&2
    exit 1
end

set -l script_path (realpath (status filename))
set -l repo_root (dirname (dirname "$script_path"))

set -l cfg_base "$HOME/.config"
if set -q XDG_CONFIG_HOME; and test -n "$XDG_CONFIG_HOME"
    set cfg_base "$XDG_CONFIG_HOME"
end
set -l data_base "$HOME/.local/share"
if set -q XDG_DATA_HOME; and test -n "$XDG_DATA_HOME"
    set data_base "$XDG_DATA_HOME"
end

set -l bin_dir "$HOME/.local/bin"
set -l cfg_dir "$cfg_base/evoker"
set -l data_dir "$data_base/evoker"
set -l manifest "$data_dir/manifest.txt"

for p in "$bin_dir" "$cfg_dir" "$data_dir"
    if not _path_is_under_dir "$p" "$HOME"
        echo "Error: ruta fuera de HOME rechazada: $p" >&2
        exit 1
    end
end

set -l release_bin "$repo_root/target/release/evoker"
if test $skip_build -eq 0; or not test -x "$release_bin"
    echo "Compilando evoker (--release)..."
    cargo build --release --manifest-path "$repo_root/Cargo.toml" -p evoker
    or exit 1
end

if not test -x "$release_bin"
    echo "Error: no se encontro binario compilado en $release_bin" >&2
    exit 1
end

mkdir -p "$bin_dir" "$cfg_dir" "$data_dir"; or exit 1

set -l installed_files
install -m 0755 "$release_bin" "$bin_dir/evoker"; or exit 1
set -a installed_files "file:$bin_dir/evoker"

if test -f "$repo_root/config/niri-binds.example.kdl"
    install -m 0644 "$repo_root/config/niri-binds.example.kdl" "$data_dir/niri-binds.example.kdl"; or exit 1
    set -a installed_files "file:$data_dir/niri-binds.example.kdl"
end

if test -f "$repo_root/config/swayidle-evoker.example"
    install -m 0644 "$repo_root/config/swayidle-evoker.example" "$data_dir/swayidle-evoker.example"; or exit 1
    set -a installed_files "file:$data_dir/swayidle-evoker.example"
end

if not test -f "$cfg_dir/swayidle.conf"; and test -f "$repo_root/config/swayidle-evoker.example"
    install -m 0644 "$repo_root/config/swayidle-evoker.example" "$cfg_dir/swayidle.conf"; or exit 1
    echo "Configuracion swayidle inicial creada en $cfg_dir/swayidle.conf"
end

if not test -f "$cfg_dir/config.toml"; and test -f "$repo_root/config/config.example.toml"
    install -m 0644 "$repo_root/config/config.example.toml" "$cfg_dir/config.toml"; or exit 1
    echo "Configuracion inicial creada en $cfg_dir/config.toml"
else
    echo "Configuracion existente conservada en $cfg_dir/config.toml"
end

if test $install_switcher -eq 1; and test -f "$repo_root/config/niri-shell-switcher-evoker.fish"
    set -l sw_adapters ""
    if command -q niri-shell-switcher
        set -l sw_bin (realpath (command -s niri-shell-switcher) 2>/dev/null)
        if test -n "$sw_bin"
            set -l cand (dirname (dirname "$sw_bin"))"/adapters"
            if test -d "$cand"
                set sw_adapters "$cand"
            end
        end
    end
    if test -z "$sw_adapters"; and test -d "$HOME/workspace/proyectos/niri-shell-switcher/adapters"
        set sw_adapters "$HOME/workspace/proyectos/niri-shell-switcher/adapters"
    end
    if test -n "$sw_adapters"; and _path_is_under_dir "$sw_adapters/evoker.fish" "$HOME"
        install -m 0644 "$repo_root/config/niri-shell-switcher-evoker.fish" "$sw_adapters/evoker.fish"; or exit 1
        set -a installed_files "file:$sw_adapters/evoker.fish"
        echo "Adaptador instalado en $sw_adapters/evoker.fish"
    else
        echo "Aviso: no se detecto niri-shell-switcher bajo HOME; adaptador omitido."
    end
end

if test "$app_themes" = "ask"
    if isatty stdin
        echo ""
        echo "Personalizacion dinamica opcional de apps (Kitty, Foot, Alacritty, btop, GTK3/4, Qt, Vesktop, Spicetify):"
        echo "  Cambios contenidos bajo Evoker con respaldo automatico; al cambiar de shell (p. ej. niri-shell-switcher)"
        echo "  o desinstalar Evoker se restauran sin interferir con otras shells."
        read -l -P "¿Instalar hooks de tematizacion dinamica de apps? [s/N]: " reply
        if string match -qri '^(s|si|y|yes)$' -- "$reply"
            set app_themes "yes"
        else
            set app_themes "no"
        end
    else
        set app_themes "no"
    end
end

if test "$app_themes" = "yes"; and test -f "$repo_root/config/hooks/render-themes.py"
    mkdir -p "$cfg_dir/hooks"; or exit 1
    install -m 0755 "$repo_root/config/hooks/render-themes.py" "$cfg_dir/hooks/render-themes.py"; or exit 1
    install -m 0755 "$repo_root/config/hooks/on-palette-change.sh" "$cfg_dir/hooks/on-palette-change.sh"; or exit 1
    install -m 0755 "$repo_root/config/hooks/on-palette-change.fish" "$cfg_dir/hooks/on-palette-change.fish"; or exit 1
    set -a installed_files "file:$cfg_dir/hooks/render-themes.py"
    set -a installed_files "file:$cfg_dir/hooks/on-palette-change.sh"
    set -a installed_files "file:$cfg_dir/hooks/on-palette-change.fish"
    echo "Hooks de tematizacion aislada instalados en $cfg_dir/hooks"
end

if test $install_sddm -eq 1; and test -f "$repo_root/scripts/install-sddm.sh"
    echo "Instalando tema SDDM de Evoker..."
    sh "$repo_root/scripts/install-sddm.sh"
end

set -l tmp_manifest "$manifest.tmp."(echo %self)
printf "%s\n" $installed_files > "$tmp_manifest"; or exit 1
mv -f "$tmp_manifest" "$manifest"; or exit 1

echo "Evoker Shell instalado correctamente."
echo "Manifiesto: $manifest"
if not contains -- "$bin_dir" $PATH
    echo "Aviso: añade $bin_dir a tu PATH para invocar evoker directamente."
end
