#!/usr/bin/env fish
# Medicion reproducible de RSS/PSS y voluntary_ctxt_switches para Evoker Shell.

set -l idle_secs 60
set -l ceil_rss_kb 71680
set -l ceil_pss_kb 61440
set -l bin_path ""

set -l i 1
while test $i -le (count $argv)
    switch "$argv[$i]"
        case "--idle-secs"
            set i (math $i + 1)
            set idle_secs "$argv[$i]"
        case "--ceil-rss-kb"
            set i (math $i + 1)
            set ceil_rss_kb "$argv[$i]"
        case "--ceil-pss-kb"
            set i (math $i + 1)
            set ceil_pss_kb "$argv[$i]"
        case "--bin"
            set i (math $i + 1)
            set bin_path "$argv[$i]"
        case "-h" "--help"
            echo "Uso: measure-rss.fish [--idle-secs 60] [--ceil-rss-kb 71680] [--ceil-pss-kb 61440] [--bin PATH]"
            exit 0
        case "*"
            echo "Argumento desconocido: $argv[$i]" >&2
            exit 2
    end
    set i (math $i + 1)
end

set -l script_path (realpath (status filename))
set -l repo_root (dirname (dirname "$script_path"))
if test -z "$bin_path"
    if test -x "$repo_root/target/release/evoker"
        set bin_path "$repo_root/target/release/evoker"
    else if test -x "$HOME/.local/bin/evoker"
        set bin_path "$HOME/.local/bin/evoker"
    else
        echo "Error: no se encontro binario release de evoker." >&2
        exit 1
    end
end

for req in niri python3 awk grep
    if not command -q $req
        echo "Error: falta herramienta requerida: $req" >&2
        exit 1
    end
end

set -l work "/tmp/evoker-rss-"(echo %self)
mkdir -p "$work/cfg/evoker" "$work/cache" "$work/state" "$work/wps"; or exit 1

python3 -c 'import struct, zlib, sys
d = sys.argv[1]
def mk(p, c1, c2):
 w, h = 1366, 768
 raw = (bytes([0]) + bytes(c1)*w)*(h//2) + (bytes([0]) + bytes(c2)*w)*(h - h//2)
 ck = lambda t, b: struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b) & 0xffffffff)
 sig = bytes([137, 80, 78, 71, 13, 10, 26, 10])
 open(p, "wb").write(sig + ck(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + ck(b"IDAT", zlib.compress(raw, 1)) + ck(b"IEND", b""))
mk(d + "/01-blue.png", (18, 36, 68), (64, 156, 196))
mk(d + "/02-amber.png", (160, 72, 28), (235, 195, 120))
mk(d + "/03-crimson.png", (90, 14, 24), (210, 42, 62))' "$work/wps"; or exit 1

printf "%s\n" "[wallpaper]" "dir = \"$work/wps\"" "" "[modules]" "metrics_mode = \"off\"" > "$work/cfg/evoker/config.toml"
printf "%s\n" "// temp nested niri config for measure-rss" > "$work/niri.kdl"
niri validate -c "$work/niri.kdl" >/dev/null 2>&1; or begin; echo "niri validate fallo" >&2; exit 1; end

set -l half_idle (math "floor($idle_secs / 2)")
set -l rest_idle (math "$idle_secs - $half_idle")
echo "Midiendo RSS/PSS (reposo=$idle_secs s + galeria + 10 s post-cierre)..."
niri -c "$work/niri.kdl" -- fish -c "
    set -x XDG_CONFIG_HOME $work/cfg
    set -x XDG_CACHE_HOME $work/cache
    set -x XDG_STATE_HOME $work/state
    $bin_path daemon > $work/daemon.out 2> $work/daemon.err &
    set -l p \$last_pid
    for i in (seq 1 40); test -S \$XDG_RUNTIME_DIR/evoker/ipc.sock; and break; sleep 0.1; end
    sleep 4
    begin
        set -l r0 (awk '/^Rss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l p0 (awk '/^Pss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l v0 (awk '/^voluntary_ctxt_switches:/{print \$2}' /proc/\$p/status)
        set -l nv0 (awk '/^nonvoluntary_ctxt_switches:/{print \$2}' /proc/\$p/status)
        echo IDLE_START_RSS_KB=\$r0
        echo IDLE_START_PSS_KB=\$p0
        sleep $half_idle
        set -l rm (awk '/^Rss:/{print \$2}' /proc/\$p/smaps_rollup)
        echo IDLE_MID_RSS_KB=\$rm
        sleep $rest_idle
        set -l r1 (awk '/^Rss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l p1 (awk '/^Pss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l v1 (awk '/^voluntary_ctxt_switches:/{print \$2}' /proc/\$p/status)
        set -l nv1 (awk '/^nonvoluntary_ctxt_switches:/{print \$2}' /proc/\$p/status)
        echo IDLE_END_RSS_KB=\$r1
        echo IDLE_END_PSS_KB=\$p1
        echo IDLE_RSS_DELTA_KB=(math \$r1 - \$r0)
        echo IDLE_STEADY_DELTA_KB=(math \$r1 - \$rm)
        echo IDLE_VOLUNTARY_CS_DELTA=(math \$v1 - \$v0)
        echo IDLE_NONVOLUNTARY_CS_DELTA=(math \$nv1 - \$nv0)
        $bin_path ctl gallery toggle >/dev/null
        sleep 1.5
        set -l r2 (awk '/^Rss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l p2 (awk '/^Pss:/{print \$2}' /proc/\$p/smaps_rollup)
        echo GALLERY_OPEN_RSS_KB=\$r2
        echo GALLERY_OPEN_PSS_KB=\$p2
        $bin_path ctl gallery toggle >/dev/null
        sleep 10
        set -l r3 (awk '/^Rss:/{print \$2}' /proc/\$p/smaps_rollup)
        set -l p3 (awk '/^Pss:/{print \$2}' /proc/\$p/smaps_rollup)
        echo POST_GALLERY_10S_RSS_KB=\$r3
        echo POST_GALLERY_10S_PSS_KB=\$p3
        $bin_path ctl quit >/dev/null
        wait \$p
        echo EVOKER_EXIT=\$status
    end > $work/report.txt 2>&1
    niri msg action quit --skip-confirmation >/dev/null 2>&1
" >/dev/null 2>&1

echo "=== REPORTE MEASURE-RSS ==="
cat "$work/report.txt" 2>/dev/null
echo "=== STDERR ==="
cat "$work/daemon.err" 2>/dev/null

set -l idle_rss (awk -F= '/^IDLE_END_RSS_KB=/{print $2}' "$work/report.txt")
set -l gal_rss (awk -F= '/^GALLERY_OPEN_RSS_KB=/{print $2}' "$work/report.txt")
set -l gal_pss (awk -F= '/^GALLERY_OPEN_PSS_KB=/{print $2}' "$work/report.txt")
set -l post_rss (awk -F= '/^POST_GALLERY_10S_RSS_KB=/{print $2}' "$work/report.txt")
set -l post_pss (awk -F= '/^POST_GALLERY_10S_PSS_KB=/{print $2}' "$work/report.txt")
set -l ev_exit (awk -F= '/^EVOKER_EXIT=/{print $2}' "$work/report.txt")
set -l idle_delta (awk -F= '/^IDLE_STEADY_DELTA_KB=/{print $2}' "$work/report.txt")

# Limpieza acotada de /tmp/evoker-rss-*
if string match -q -- "/tmp/evoker-rss-*" "$work"
    rm -rf -- "$work"
end

set -l ok 1
if test -z "$ev_exit"; or test "$ev_exit" != "0"
    echo "FAIL: EVOKER_EXIT=$ev_exit"
    set ok 0
end
if test -z "$idle_rss"; or test "$idle_rss" -gt "$ceil_rss_kb"
    echo "FAIL: IDLE_END_RSS_KB ($idle_rss) > techo ($ceil_rss_kb)"
    set ok 0
end
if test -z "$gal_rss"; or test "$gal_rss" -gt "$ceil_rss_kb"
    echo "FAIL: GALLERY_OPEN_RSS_KB ($gal_rss) > techo ($ceil_rss_kb)"
    set ok 0
end
if test -z "$gal_pss"; or test "$gal_pss" -gt "$ceil_pss_kb"
    echo "FAIL: GALLERY_OPEN_PSS_KB ($gal_pss) > techo ($ceil_pss_kb)"
    set ok 0
end
if test -z "$post_rss"; or test "$post_rss" -gt "$ceil_rss_kb"
    echo "FAIL: POST_GALLERY_10S_RSS_KB ($post_rss) > techo ($ceil_rss_kb)"
    set ok 0
end
if test -z "$post_pss"; or test "$post_pss" -gt "$ceil_pss_kb"
    echo "FAIL: POST_GALLERY_10S_PSS_KB ($post_pss) > techo ($ceil_pss_kb)"
    set ok 0
end
if test -n "$idle_rss"; and test -n "$post_rss"
    set -l post_limit (math "$idle_rss + 12288")
    if test "$post_limit" -lt 43008
        set post_limit 43008
    end
    if test "$post_rss" -gt "$post_limit"
        echo "FAIL: retencion post-galeria excesiva: POST_GALLERY_10S_RSS_KB ($post_rss kB) > limite ($post_limit kB)"
        set ok 0
    end
end
if test -n "$idle_delta"; and test "$idle_delta" -gt 4096
    echo "FAIL: posible fuga lineal en reposo: IDLE_STEADY_DELTA_KB ($idle_delta kB) > 4096 kB"
    set ok 0
end
if test $ok -eq 1
    echo "PASS: estable en reposo (delta=$idle_delta kB), pico galeria=$gal_rss kB RSS / $gal_pss kB PSS, post-galeria=$post_rss kB RSS (techo <= $ceil_rss_kb kB RSS / $ceil_pss_kb kB PSS)."
    exit 0
else
    exit 1
end
