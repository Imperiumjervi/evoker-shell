#!/bin/sh
# Instalador, sincronizador, vista previa y desinstalador POSIX para el tema SDDM de Evoker Shell.
# Compatible con Arch/CachyOS, Gentoo, Fedora, Debian/Ubuntu y openSUSE.
set -eu

THEME_NAME="evoker"
THEME_DST="/usr/share/sddm/themes/$THEME_NAME"
SDDM_CONF_DIR="/etc/sddm.conf.d"
SDDM_DROPIN="$SDDM_CONF_DIR/10-evoker.conf"

MODE="install"
SET_DEFAULT=1
ENABLE_SERVICE=0

usage() {
    cat <<USAGE
Uso: sh scripts/install-sddm.sh [OPCIONES]

Opciones:
  (sin opciones)     Instala el tema en $THEME_DST, activa $SDDM_DROPIN y
                     sincroniza la paleta activa de Evoker en theme.conf.user
  --enable-service   Además activa sddm.service como display manager predeterminado (systemd)
  --no-set-default   Instala el tema sin crear $SDDM_DROPIN
  --sync-only        Sincroniza la paleta actual de Evoker a theme.conf.user (sin sudo)
  --preview          Abre vista previa interactiva (sddm-greeter-qt6/sddm-greeter o qml6)
  --test             Ejecuta pruebas automatizadas QtTest en modo offscreen
  --uninstall        Elimina $SDDM_DROPIN y $THEME_DST de forma limpia
  -h, --help         Muestra esta ayuda
USAGE
}

while [ $# -gt 0 ]; do
    case "$1" in
        --enable-service) ENABLE_SERVICE=1 ;;
        --no-set-default) SET_DEFAULT=0 ;;
        --sync-only)      MODE="sync" ;;
        --preview)        MODE="preview" ;;
        --test)           MODE="test" ;;
        --uninstall)      MODE="uninstall" ;;
        -h|--help)        usage; exit 0 ;;
        *) echo "error: opción desconocida: $1" >&2; usage >&2; exit 1 ;;
    esac
    shift
done

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)
THEME_SRC="$REPO_ROOT/sddm/$THEME_NAME"
PREVIEW_DIR="$REPO_ROOT/sddm/preview"

TARGET_USER="${SUDO_USER:-$(id -un)}"
if [ -n "${SUDO_USER:-}" ] && command -v getent >/dev/null 2>&1; then
    USER_HOME=$(getent passwd "$SUDO_USER" | cut -d: -f6)
else
    USER_HOME="${HOME:-}"
fi
[ -n "$USER_HOME" ] || { echo "error: no se pudo resolver HOME del usuario." >&2; exit 1; }

CACHE_HOME="${XDG_CACHE_HOME:-$USER_HOME/.cache}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$USER_HOME/.config}"
PALETTE_JSON="$CACHE_HOME/evoker/palette.json"
SDDM_CACHE_CONF="$CACHE_HOME/evoker/sddm-theme.conf"
USER_HOOKS_DIR="$CONFIG_HOME/evoker/hooks"

run_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    elif command -v doas >/dev/null 2>&1; then
        doas "$@"
    else
        echo "error: se requieren permisos de administrador (root, sudo o doas) para modificar $THEME_DST y $SDDM_CONF_DIR." >&2
        exit 1
    fi
}

generate_sddm_conf() {
    OUT_FILE="$1"
    if command -v python3 >/dev/null 2>&1; then
        python3 - "$PALETTE_JSON" "$OUT_FILE" <<'PYEOF'
import json
import pathlib
import re
import sys

pjson = pathlib.Path(sys.argv[1])
out_path = pathlib.Path(sys.argv[2])

defaults = {
    "bg": "#11161D",
    "surface": "#171F29",
    "chip_bg": "#0A0E14",
    "border": "#2C3B4B",
    "fg": "#E6EDF3",
    "muted": "#7D93A8",
    "accent1": "#5FC3D9",
    "accent2": "#5CC9A7",
}

pal = dict(defaults)
if pjson.is_file():
    try:
        raw = json.loads(pjson.read_text(encoding="utf-8"))
        for key, fallback in defaults.items():
            val = str(raw.get(key, fallback)).strip()
            if re.fullmatch(r"#[0-9A-Fa-f]{6}", val):
                pal[key] = val.upper()
    except Exception:
        pass

bg_hex = pal["bg"].lstrip("#")
r, g, b = int(bg_hex[0:2], 16) / 255.0, int(bg_hex[2:4], 16) / 255.0, int(bg_hex[4:6], 16) / 255.0
is_light = (0.2126 * r + 0.7152 * g + 0.0722 * b) > 0.5
error_border = "#B42318" if is_light else "#E5534B"
error_fg = "#912018" if is_light else "#F28B94"

lines = [
    "[General]",
    "# Generado automáticamente desde la paleta activa de Evoker Shell",
    f"bg={pal['bg']}",
    f"surface={pal['surface']}",
    f"chip_bg={pal['chip_bg']}",
    f"border={pal['border']}",
    f"fg={pal['fg']}",
    f"muted={pal['muted']}",
    f"accent1={pal['accent1']}",
    f"accent2={pal['accent2']}",
    f"error_border={error_border}",
    f"error_fg={error_fg}",
    "font_family=JetBrains Mono",
    "font_size=11",
    "preferred_session=niri",
]
out_path.parent.mkdir(parents=True, exist_ok=True)
out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
PYEOF
    else
        mkdir -p "$(dirname -- "$OUT_FILE")"
        cp "$THEME_SRC/theme.conf" "$OUT_FILE"
    fi
}

if [ "$MODE" = "test" ]; then
    RUNNER=""
    for cand in \
        /usr/lib64/qt6/bin/qmltestrunner \
        /usr/lib/qt6/bin/qmltestrunner \
        /usr/bin/qmltestrunner-qt6 \
        /usr/bin/qmltestrunner; do
        if [ -x "$cand" ]; then
            RUNNER="$cand"
            break
        fi
    done
    if [ -z "$RUNNER" ]; then
        echo "error: no se encontró qmltestrunner (Qt6 QtTest)." >&2
        exit 1
    fi
    echo "==> Ejecutando pruebas QtTest de Evoker SDDM (offscreen)..."
    QT_QPA_PLATFORM=offscreen "$RUNNER" -input "$PREVIEW_DIR/tst_evoker_sddm.qml" -import "$THEME_SRC"
    exit 0
fi

if [ "$MODE" = "preview" ]; then
    generate_sddm_conf "$SDDM_CACHE_CONF"
    GREETER=""
    if command -v sddm-greeter-qt6 >/dev/null 2>&1; then
        GREETER="sddm-greeter-qt6"
    elif command -v sddm-greeter >/dev/null 2>&1; then
        GREETER="sddm-greeter"
    fi

    if [ -n "$GREETER" ]; then
        # En compositores Wayland (como Niri), sddm-greeter-qt6 --test-mode con
        # QT_QPA_PLATFORM=wayland puede no mapear ventana visible; usar xcb si hay XWayland.
        USE_GREETER=1
        GREETER_PLATFORM=""
        if [ -n "${WAYLAND_DISPLAY:-}" ]; then
            if [ -n "${DISPLAY:-}" ]; then
                GREETER_PLATFORM="xcb"
            else
                USE_GREETER=0
            fi
        fi

        if [ "$USE_GREETER" -eq 1 ]; then
            TMP_THEME=$(mktemp -d /tmp/evoker-sddm-preview-XXXXXX)
            trap 'rm -rf "$TMP_THEME"' EXIT
            cp "$THEME_SRC/metadata.desktop" "$THEME_SRC/Main.qml" "$THEME_SRC/theme.conf" "$TMP_THEME/"
            cp "$SDDM_CACHE_CONF" "$TMP_THEME/theme.conf.user"
            echo "==> Abriendo vista previa con $GREETER --test-mode..."
            echo "    (Nota: el mensaje 'Socket error' es normal en --test-mode; cierra la ventana o pulsa Ctrl+C para salir)"
            if [ -n "$GREETER_PLATFORM" ]; then
                QT_QPA_PLATFORM="$GREETER_PLATFORM" "$GREETER" --test-mode --theme "$TMP_THEME"
            else
                "$GREETER" --test-mode --theme "$TMP_THEME"
            fi
            exit 0
        fi
    fi

    QML_BIN=""
    if command -v qml6 >/dev/null 2>&1; then
        QML_BIN="qml6"
    elif [ -x /usr/lib64/qt6/bin/qml ]; then
        QML_BIN="/usr/lib64/qt6/bin/qml"
    elif [ -x /usr/lib/qt6/bin/qml ]; then
        QML_BIN="/usr/lib/qt6/bin/qml"
    fi
    [ -n "$QML_BIN" ] || { echo "error: instala sddm-greeter-qt6 o qt6-declarative (qml6) para vista previa." >&2; exit 1; }
    [ -f "$PREVIEW_DIR/Preview.qml" ] || { echo "error: no se encontró $PREVIEW_DIR/Preview.qml (instala sddm-greeter-qt6 o clona el repo completo)." >&2; exit 1; }

    PREVIEW_JSON="$PREVIEW_DIR/preview-palette.json"
    trap 'rm -f "$PREVIEW_JSON"' EXIT
    if [ -f "$PALETTE_JSON" ]; then
        cp "$PALETTE_JSON" "$PREVIEW_JSON"
    else
        printf '{"bg":"#11161D","surface":"#171F29","chip_bg":"#0A0E14","border":"#2C3B4B","fg":"#E6EDF3","muted":"#7D93A8","accent1":"#5FC3D9","accent2":"#5CC9A7"}\n' > "$PREVIEW_JSON"
    fi
    echo "==> Abriendo vista previa interactiva Qt6 (clave demo: evoker)..."
    QML_XHR_ALLOW_FILE_READ=1 "$QML_BIN" "$PREVIEW_DIR/Preview.qml"
    exit 0
fi

if [ "$MODE" = "sync" ]; then
    generate_sddm_conf "$SDDM_CACHE_CONF"
    echo "==> Paleta SDDM generada en $SDDM_CACHE_CONF"
    if [ -w "$THEME_DST/theme.conf.user" ]; then
        cp "$SDDM_CACHE_CONF" "$THEME_DST/theme.conf.user"
        echo "==> Paleta sincronizada en $THEME_DST/theme.conf.user"
    elif [ -d "$THEME_DST" ]; then
        echo "aviso: $THEME_DST/theme.conf.user no tiene permiso de escritura para $(id -un)." >&2
        echo "       Ejecuta 'sh scripts/install-sddm.sh' una vez para habilitar sincronización sin sudo." >&2
        exit 1
    else
        echo "==> Tema aún no instalado en $THEME_DST (solo se actualizó caché local)."
    fi
    exit 0
fi

if [ "$MODE" = "uninstall" ]; then
    echo "==> Desinstalando tema SDDM de Evoker..."
    if [ -f "$SDDM_DROPIN" ]; then
        run_root rm -f "$SDDM_DROPIN"
        echo "==> Eliminado $SDDM_DROPIN"
    fi
    if [ -d "$THEME_DST" ]; then
        run_root rm -f \
            "$THEME_DST/Main.qml" \
            "$THEME_DST/metadata.desktop" \
            "$THEME_DST/theme.conf" \
            "$THEME_DST/theme.conf.user" \
            "$THEME_DST/preview.png"
        run_root rmdir "$THEME_DST" 2>/dev/null || true
        echo "==> Eliminado $THEME_DST"
    fi
    rm -f "$SDDM_CACHE_CONF"
    echo "==> Tema SDDM de Evoker desinstalado limpiamente."
    exit 0
fi

# Modo instalación por defecto
for req_file in metadata.desktop theme.conf Main.qml; do
    [ -f "$THEME_SRC/$req_file" ] || { echo "error: falta $THEME_SRC/$req_file" >&2; exit 1; }
done

TMP_USER_CONF=$(mktemp /tmp/evoker-sddm-userconf-XXXXXX)
trap 'rm -f "$TMP_USER_CONF"' EXIT
generate_sddm_conf "$TMP_USER_CONF"

echo "==> Instalando tema SDDM de Evoker en $THEME_DST..."
run_root mkdir -p "$THEME_DST"
run_root install -m 644 "$THEME_SRC/metadata.desktop" "$THEME_DST/metadata.desktop"
run_root install -m 644 "$THEME_SRC/theme.conf" "$THEME_DST/theme.conf"
run_root install -m 644 "$THEME_SRC/Main.qml" "$THEME_DST/Main.qml"
if [ -f "$THEME_SRC/preview.png" ]; then
    run_root install -m 644 "$THEME_SRC/preview.png" "$THEME_DST/preview.png"
fi
run_root install -m 644 "$TMP_USER_CONF" "$THEME_DST/theme.conf.user"
run_root chown "$TARGET_USER" "$THEME_DST/theme.conf.user"

# Asegurar hooks de sincronización de paleta para que SDDM siga los cambios de wallpaper
# sin modificar temas de otras apps si el usuario no activó theme-active.
if [ -f "$REPO_ROOT/config/hooks/render-themes.py" ] && [ -f "$REPO_ROOT/config/hooks/on-palette-change.sh" ]; then
    if [ "$(id -u)" -eq 0 ]; then
        mkdir -p "$USER_HOOKS_DIR"
        install -m 755 "$REPO_ROOT/config/hooks/render-themes.py" "$USER_HOOKS_DIR/render-themes.py"
        if [ ! -f "$USER_HOOKS_DIR/on-palette-change.sh" ]; then
            install -m 755 "$REPO_ROOT/config/hooks/on-palette-change.sh" "$USER_HOOKS_DIR/on-palette-change.sh"
        fi
        chown -R "$TARGET_USER" "$USER_HOOKS_DIR"
    else
        mkdir -p "$USER_HOOKS_DIR"
        install -m 755 "$REPO_ROOT/config/hooks/render-themes.py" "$USER_HOOKS_DIR/render-themes.py"
        if [ ! -f "$USER_HOOKS_DIR/on-palette-change.sh" ]; then
            install -m 755 "$REPO_ROOT/config/hooks/on-palette-change.sh" "$USER_HOOKS_DIR/on-palette-change.sh"
        fi
    fi
fi

# Guardar copia local de caché si estamos en contexto de usuario
if [ "$(id -u)" -ne 0 ]; then
    mkdir -p "$(dirname -- "$SDDM_CACHE_CONF")"
    cp "$TMP_USER_CONF" "$SDDM_CACHE_CONF"
fi

if ! command -v sddm >/dev/null 2>&1; then
    echo "aviso: no se detectó el binario 'sddm' instalado todavía; el tema ya quedó preparado en $THEME_DST."
fi

if [ "$SET_DEFAULT" -eq 1 ]; then
    echo "==> Configurando SDDM predeterminado en $SDDM_DROPIN..."
    TMP_DROPIN=$(mktemp /tmp/evoker-sddm-dropin-XXXXXX)
    cat > "$TMP_DROPIN" <<EOF
# Generado por Evoker Shell (scripts/install-sddm.sh)
[Theme]
Current=$THEME_NAME
Font=JetBrains Mono
EOF
    run_root mkdir -p "$SDDM_CONF_DIR"
    run_root install -m 644 "$TMP_DROPIN" "$SDDM_DROPIN"
    rm -f "$TMP_DROPIN"
fi

if [ "$ENABLE_SERVICE" -eq 1 ]; then
    if command -v systemctl >/dev/null 2>&1; then
        echo "==> Activando sddm.service como display manager predeterminado..."
        run_root systemctl enable --force sddm.service
    else
        echo "aviso: no se encontró systemctl; activa el servicio sddm manualmente en tu init." >&2
    fi
fi

echo "==> Tema SDDM 'evoker' instalado correctamente."
echo "    - Tema:         $THEME_DST"
echo "    - Paleta viva:  $THEME_DST/theme.conf.user (propiedad de $TARGET_USER para sync automático sin sudo)"
if [ "$SET_DEFAULT" -eq 1 ]; then
    echo "    - Drop-in SDDM: $SDDM_DROPIN"
fi
echo "    - Vista previa: sh scripts/install-sddm.sh --preview"
echo "    - Desinstalar:  sh scripts/install-sddm.sh --uninstall"
