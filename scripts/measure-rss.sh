#!/bin/sh
# Medición reproducible POSIX de RSS/PSS y voluntary_ctxt_switches para Evoker Shell
# (sin dependencia de fish; funciona en Gentoo, Arch, Fedora, Debian y Void).
set -eu

IDLE_SECS=60
CEIL_RSS_KB=71680
CEIL_PSS_KB=61440
BIN_PATH=""

usage() {
    cat <<USAGE
Uso: sh scripts/measure-rss.sh [OPCIONES]

Opciones:
  --idle-secs N     Segundos de reposo a medir (default: 60)
  --ceil-rss-kb N   Techo máximo de RSS en kB (default: 71680 = 70 MiB)
  --ceil-pss-kb N   Techo máximo de PSS en kB (default: 61440 = 60 MiB)
  --bin PATH        Ruta al binario release de evoker
  -h, --help        Muestra esta ayuda
USAGE
}

while [ $# -gt 0 ]; do
    case "$1" in
        --idle-secs)
            shift
            [ $# -gt 0 ] || { echo "Error: --idle-secs requiere un valor" >&2; exit 2; }
            IDLE_SECS=$1
            ;;
        --ceil-rss-kb)
            shift
            [ $# -gt 0 ] || { echo "Error: --ceil-rss-kb requiere un valor" >&2; exit 2; }
            CEIL_RSS_KB=$1
            ;;
        --ceil-pss-kb)
            shift
            [ $# -gt 0 ] || { echo "Error: --ceil-pss-kb requiere un valor" >&2; exit 2; }
            CEIL_PSS_KB=$1
            ;;
        --bin)
            shift
            [ $# -gt 0 ] || { echo "Error: --bin requiere una ruta" >&2; exit 2; }
            BIN_PATH=$1
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Argumento desconocido: $1" >&2
            exit 2
            ;;
    esac
    shift
done

case "$IDLE_SECS" in
    ''|*[!0-9]*) echo "Error: --idle-secs debe ser un entero >= 0" >&2; exit 2 ;;
esac
case "$CEIL_RSS_KB" in
    ''|*[!0-9]*) echo "Error: --ceil-rss-kb debe ser un entero >= 0" >&2; exit 2 ;;
esac
case "$CEIL_PSS_KB" in
    ''|*[!0-9]*) echo "Error: --ceil-pss-kb debe ser un entero >= 0" >&2; exit 2 ;;
esac

SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH='' cd -- "$SCRIPT_DIR/.." && pwd)

if [ -z "$BIN_PATH" ]; then
    if [ -x "$REPO_ROOT/target/release/evoker" ]; then
        BIN_PATH="$REPO_ROOT/target/release/evoker"
    elif [ -x "$HOME/.local/bin/evoker" ]; then
        BIN_PATH="$HOME/.local/bin/evoker"
    else
        echo "Error: no se encontró binario release de evoker." >&2
        exit 1
    fi
fi

if [ ! -x "$BIN_PATH" ]; then
    echo "Error: el binario no es ejecutable: $BIN_PATH" >&2
    exit 1
fi

for req in niri python3 awk grep; do
    if ! command -v "$req" >/dev/null 2>&1; then
        echo "Error: falta herramienta requerida: $req" >&2
        exit 1
    fi
done

WORK="/tmp/evoker-rss-$$"
# shellcheck disable=SC2329
cleanup() {
    case "$WORK" in
        /tmp/evoker-rss-*) rm -rf -- "$WORK" ;;
    esac
}
trap cleanup EXIT INT TERM

mkdir -p "$WORK/cfg/evoker" "$WORK/cache" "$WORK/state" "$WORK/wps"

python3 -c 'import struct, zlib, sys
d = sys.argv[1]
def mk(p, c1, c2):
    w, h = 1366, 768
    raw = (bytes([0]) + bytes(c1) * w) * (h // 2) + (bytes([0]) + bytes(c2) * w) * (h - h // 2)
    ck = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b) & 0xffffffff)
    sig = bytes([137, 80, 78, 71, 13, 10, 26, 10])
    with open(p, "wb") as f:
        f.write(sig + ck(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + ck(b"IDAT", zlib.compress(raw, 1)) + ck(b"IEND", b""))
mk(d + "/01-blue.png", (18, 36, 68), (64, 156, 196))
mk(d + "/02-amber.png", (160, 72, 28), (235, 195, 120))
mk(d + "/03-crimson.png", (90, 14, 24), (210, 42, 62))' "$WORK/wps"

cat >"$WORK/cfg/evoker/config.toml" <<EOF
[wallpaper]
dir = "$WORK/wps"

[modules]
metrics_mode = "off"
EOF

printf '%s\n' "// temp nested niri config for measure-rss" >"$WORK/niri.kdl"
if ! niri validate -c "$WORK/niri.kdl" >/dev/null 2>&1; then
    echo "Error: niri validate falló" >&2
    exit 1
fi

HALF_IDLE=$((IDLE_SECS / 2))
REST_IDLE=$((IDLE_SECS - HALF_IDLE))

cat >"$WORK/inner.sh" <<'INNER'
#!/bin/sh
set -u
ORIG_RUNTIME="${XDG_RUNTIME_DIR:-/tmp}"
mkdir -p "$EVOKER_MEASURE_WORK/run"
chmod 700 "$EVOKER_MEASURE_WORK/run"
if [ -n "${WAYLAND_DISPLAY:-}" ] && [ -S "$ORIG_RUNTIME/$WAYLAND_DISPLAY" ]; then
    ln -sf "$ORIG_RUNTIME/$WAYLAND_DISPLAY" "$EVOKER_MEASURE_WORK/run/$WAYLAND_DISPLAY"
fi
export XDG_RUNTIME_DIR="$EVOKER_MEASURE_WORK/run"
export XDG_CONFIG_HOME="$EVOKER_MEASURE_WORK/cfg"
export XDG_CACHE_HOME="$EVOKER_MEASURE_WORK/cache"
export XDG_STATE_HOME="$EVOKER_MEASURE_WORK/state"

"$EVOKER_MEASURE_BIN" daemon >"$EVOKER_MEASURE_WORK/daemon.out" 2>"$EVOKER_MEASURE_WORK/daemon.err" &
PID=$!

i=0
while [ "$i" -lt 40 ]; do
    [ -S "${XDG_RUNTIME_DIR:-/tmp}/evoker/ipc.sock" ] && break
    sleep 0.1
    i=$((i + 1))
done
sleep 4

{
    r0=$(awk '/^Rss:/{print $2}' "/proc/$PID/smaps_rollup")
    p0=$(awk '/^Pss:/{print $2}' "/proc/$PID/smaps_rollup")
    v0=$(awk '/^voluntary_ctxt_switches:/{print $2}' "/proc/$PID/status")
    nv0=$(awk '/^nonvoluntary_ctxt_switches:/{print $2}' "/proc/$PID/status")
    echo "IDLE_START_RSS_KB=$r0"
    echo "IDLE_START_PSS_KB=$p0"

    sleep "$EVOKER_MEASURE_HALF"
    rm_kb=$(awk '/^Rss:/{print $2}' "/proc/$PID/smaps_rollup")
    echo "IDLE_MID_RSS_KB=$rm_kb"

    sleep "$EVOKER_MEASURE_REST"
    r1=$(awk '/^Rss:/{print $2}' "/proc/$PID/smaps_rollup")
    p1=$(awk '/^Pss:/{print $2}' "/proc/$PID/smaps_rollup")
    v1=$(awk '/^voluntary_ctxt_switches:/{print $2}' "/proc/$PID/status")
    nv1=$(awk '/^nonvoluntary_ctxt_switches:/{print $2}' "/proc/$PID/status")
    echo "IDLE_END_RSS_KB=$r1"
    echo "IDLE_END_PSS_KB=$p1"
    echo "IDLE_RSS_DELTA_KB=$((r1 - r0))"
    echo "IDLE_STEADY_DELTA_KB=$((r1 - rm_kb))"
    echo "IDLE_VOLUNTARY_CS_DELTA=$((v1 - v0))"
    echo "IDLE_NONVOLUNTARY_CS_DELTA=$((nv1 - nv0))"

    "$EVOKER_MEASURE_BIN" ctl gallery toggle >/dev/null
    sleep 1.5
    r2=$(awk '/^Rss:/{print $2}' "/proc/$PID/smaps_rollup")
    p2=$(awk '/^Pss:/{print $2}' "/proc/$PID/smaps_rollup")
    echo "GALLERY_OPEN_RSS_KB=$r2"
    echo "GALLERY_OPEN_PSS_KB=$p2"

    "$EVOKER_MEASURE_BIN" ctl gallery toggle >/dev/null
    sleep 10
    r3=$(awk '/^Rss:/{print $2}' "/proc/$PID/smaps_rollup")
    p3=$(awk '/^Pss:/{print $2}' "/proc/$PID/smaps_rollup")
    echo "POST_GALLERY_10S_RSS_KB=$r3"
    echo "POST_GALLERY_10S_PSS_KB=$p3"

    "$EVOKER_MEASURE_BIN" ctl quit >/dev/null
    wait "$PID"
    echo "EVOKER_EXIT=$?"
} >"$EVOKER_MEASURE_WORK/report.txt" 2>&1

niri msg action quit --skip-confirmation >/dev/null 2>&1 || true
INNER
chmod +x "$WORK/inner.sh"

echo "Midiendo RSS/PSS (reposo=${IDLE_SECS}s + galería + 10s post-cierre)..."
EVOKER_MEASURE_WORK="$WORK" \
EVOKER_MEASURE_BIN="$BIN_PATH" \
EVOKER_MEASURE_HALF="$HALF_IDLE" \
EVOKER_MEASURE_REST="$REST_IDLE" \
    niri -c "$WORK/niri.kdl" -- sh "$WORK/inner.sh" >/dev/null 2>&1 || true

echo "=== REPORTE MEASURE-RSS ==="
cat "$WORK/report.txt" 2>/dev/null || true
echo "=== STDERR ==="
cat "$WORK/daemon.err" 2>/dev/null || true

IDLE_RSS=$(awk -F= '/^IDLE_END_RSS_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
GAL_RSS=$(awk -F= '/^GALLERY_OPEN_RSS_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
GAL_PSS=$(awk -F= '/^GALLERY_OPEN_PSS_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
POST_RSS=$(awk -F= '/^POST_GALLERY_10S_RSS_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
POST_PSS=$(awk -F= '/^POST_GALLERY_10S_PSS_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
EV_EXIT=$(awk -F= '/^EVOKER_EXIT=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)
IDLE_DELTA=$(awk -F= '/^IDLE_STEADY_DELTA_KB=/{print $2}' "$WORK/report.txt" 2>/dev/null || true)

OK=1
if [ -z "$EV_EXIT" ] || [ "$EV_EXIT" != "0" ]; then
    echo "FAIL: EVOKER_EXIT=$EV_EXIT"
    OK=0
fi
if [ -z "$IDLE_RSS" ] || [ "$IDLE_RSS" -gt "$CEIL_RSS_KB" ]; then
    echo "FAIL: IDLE_END_RSS_KB ($IDLE_RSS) > techo ($CEIL_RSS_KB)"
    OK=0
fi
if [ -z "$GAL_RSS" ] || [ "$GAL_RSS" -gt "$CEIL_RSS_KB" ]; then
    echo "FAIL: GALLERY_OPEN_RSS_KB ($GAL_RSS) > techo ($CEIL_RSS_KB)"
    OK=0
fi
if [ -z "$GAL_PSS" ] || [ "$GAL_PSS" -gt "$CEIL_PSS_KB" ]; then
    echo "FAIL: GALLERY_OPEN_PSS_KB ($GAL_PSS) > techo ($CEIL_PSS_KB)"
    OK=0
fi
if [ -z "$POST_RSS" ] || [ "$POST_RSS" -gt "$CEIL_RSS_KB" ]; then
    echo "FAIL: POST_GALLERY_10S_RSS_KB ($POST_RSS) > techo ($CEIL_RSS_KB)"
    OK=0
fi
if [ -z "$POST_PSS" ] || [ "$POST_PSS" -gt "$CEIL_PSS_KB" ]; then
    echo "FAIL: POST_GALLERY_10S_PSS_KB ($POST_PSS) > techo ($CEIL_PSS_KB)"
    OK=0
fi
if [ -n "$IDLE_RSS" ] && [ -n "$POST_RSS" ]; then
    POST_LIMIT=$((IDLE_RSS + 12288))
    if [ "$POST_LIMIT" -lt 43008 ]; then
        POST_LIMIT=43008
    fi
    if [ "$POST_RSS" -gt "$POST_LIMIT" ]; then
        echo "FAIL: retención post-galería excesiva: POST_GALLERY_10S_RSS_KB ($POST_RSS kB) > límite (${POST_LIMIT} kB)"
        OK=0
    fi
fi
if [ -n "$IDLE_DELTA" ] && [ "$IDLE_DELTA" -gt 4096 ]; then
    echo "FAIL: posible fuga lineal en reposo: IDLE_STEADY_DELTA_KB ($IDLE_DELTA kB) > 4096 kB"
    OK=0
fi

if [ "$OK" -eq 1 ]; then
    echo "PASS: estable en reposo (delta=${IDLE_DELTA} kB), pico galería=${GAL_RSS} kB RSS / ${GAL_PSS} kB PSS, post-galería=${POST_RSS} kB RSS (techo <= ${CEIL_RSS_KB} kB RSS / ${CEIL_PSS_KB} kB PSS)."
    exit 0
fi
exit 1
