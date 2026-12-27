#!/usr/bin/env python3
import colorsys
import json
import os
import pathlib
import shutil
import subprocess
import sys

HOME = pathlib.Path.home()
CONFIG_HOME = pathlib.Path(os.environ.get("XDG_CONFIG_HOME") or (HOME / ".config"))
CACHE_DIR = pathlib.Path(os.environ.get("XDG_CACHE_HOME") or (HOME / ".cache")) / "evoker"
STATE_DIR = pathlib.Path(os.environ.get("XDG_STATE_HOME") or (HOME / ".local/state")) / "evoker"
BACKUP_DIR = STATE_DIR / "backups/apps"
THEMES_DIR = STATE_DIR / "themes"
ACTIVE_FLAG = STATE_DIR / "theme-active"

VESKTOP_THEMES = HOME / ".config/vesktop/themes"
VESKTOP_SETTINGS = HOME / ".config/vesktop/settings/settings.json"
SPICETIFY_DIR = HOME / ".config/spicetify/Themes/EvokerTUI"
BTOP_CONF = HOME / ".config/btop/btop.conf"
BTOP_THEMES = HOME / ".config/btop/themes"
KITTY_THEME = HOME / ".config/kitty/current-theme.conf"
FOOT_COLORS = HOME / ".config/foot/evoker-colors.ini"
ALACRITTY_COLORS = HOME / ".config/alacritty/colors.toml"
GTK3_CSS = HOME / ".config/gtk-3.0/gtk.css"
GTK4_CSS = HOME / ".config/gtk-4.0/gtk.css"
BRAVE_POLICY = pathlib.Path("/etc/brave/policies/managed/ii-theme.json")
QT_SCHEME_EVOKER = HOME / ".local/share/color-schemes/Evoker-qtct.conf"
QT6CT_CONF = HOME / ".config/qt6ct/qt6ct.conf"
QT5CT_CONF = HOME / ".config/qt5ct/qt5ct.conf"
SDDM_THEME_CONF_USER = pathlib.Path("/usr/share/sddm/themes/evoker/theme.conf.user")
SDDM_CACHE_CONF = CACHE_DIR / "sddm-theme.conf"
RMPC_EVOKER_DIR = CONFIG_HOME / "evoker/rmpc"
RMPC_EVOKER_THEME = RMPC_EVOKER_DIR / "themes/evoker.ron"
RMPC_USER_OVERRIDES = RMPC_EVOKER_DIR / "user.json"
FASTFETCH_EVOKER_DIR = CONFIG_HOME / "evoker/fastfetch"
FASTFETCH_EVOKER_CONF = FASTFETCH_EVOKER_DIR / "config.jsonc"
FASTFETCH_USER_OVERRIDES = FASTFETCH_EVOKER_DIR / "user.json"
FASTFETCH_USER_GLOBAL = CONFIG_HOME / "fastfetch/config.jsonc"

Q = chr(34)
NL = chr(10)
ESC = chr(27)
ST = chr(27) + chr(92)
US = chr(95)
DASH = chr(45)

DEFAULT_PALETTE = {
    "bg": "#11161D",
    "surface": "#171F29",
    "chip_bg": "#0A0E14",
    "border": "#2C3B4B",
    "fg": "#E6EDF3",
    "muted": "#7D93A8",
    "accent1": "#5FC3D9",
    "accent2": "#5CC9A7",
}

def norm_hex(val, fallback):
    s = str(val or fallback).strip().lstrip("#")
    if len(s) != 6:
        s = fallback.lstrip("#")
    return "#" + s.upper()

def rgb_to_hex(r, g, b):
    return f"#{int(max(0, min(255, r))):02X}{int(max(0, min(255, g))):02X}{int(max(0, min(255, b))):02X}"

def hsv_hex(h, s, v):
    r, g, b = colorsys.hsv_to_rgb(h % 1.0, max(0.0, min(1.0, s)), max(0.0, min(1.0, v)))
    return rgb_to_hex(r * 255, g * 255, b * 255)

def extract_from_wallpaper():
    try:
        from PIL import Image
    except Exception:
        return dict(DEFAULT_PALETTE)
    try:
        out = subprocess.check_output(["evoker", "ctl", "status"], text=True, timeout=2)
        wp = json.loads(out).get("wallpaper", "")
        p = pathlib.Path(wp)
        if not wp or not p.is_file():
            return dict(DEFAULT_PALETTE)
        img = Image.open(p).convert("RGB").resize((48, 48))
        pixels = list(img.get_flattened_data() if hasattr(img, chr(103)+chr(101)+chr(116)+chr(95)+chr(102)+chr(108)+chr(97)+chr(116)+chr(116)+chr(101)+chr(110)+chr(101)+chr(100)+chr(95)+chr(100)+chr(97)+chr(116)+chr(97)) else img.getdata())
        best_h, best_score = 0.54, -1.0
        sec_h, sec_score = 0.45, -1.0
        for r, g, b in pixels:
            h, s, v = colorsys.rgb_to_hsv(r / 255.0, g / 255.0, b / 255.0)
            score = s * (0.3 + 0.7 * v)
            if score > best_score and v > 0.18:
                best_score, best_h = score, h
        for r, g, b in pixels:
            h, s, v = colorsys.rgb_to_hsv(r / 255.0, g / 255.0, b / 255.0)
            dist = min(abs(h - best_h), 1.0 - abs(h - best_h))
            score = s * (0.3 + 0.7 * v) * (1.0 if dist > 0.10 else 0.1)
            if score > sec_score and v > 0.18:
                sec_score, sec_h = score, h
        return {
            "bg": hsv_hex(best_h, 0.34, 0.11),
            "surface": hsv_hex(best_h, 0.32, 0.16),
            "chip_bg": hsv_hex(best_h, 0.38, 0.08),
            "border": hsv_hex(best_h, 0.30, 0.31),
            "fg": "#E6EDF3",
            "muted": hsv_hex(best_h, 0.22, 0.64),
            "accent1": hsv_hex(best_h, 0.56, 0.85),
            "accent2": hsv_hex(sec_h, 0.52, 0.80),
        }
    except Exception:
        return dict(DEFAULT_PALETTE)

def load_palette(force_wallpaper=False):
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    pjson = CACHE_DIR / "palette.json"
    if not force_wallpaper and pjson.is_file():
        try:
            raw = json.loads(pjson.read_text())
            return {k: norm_hex(raw.get(k), v) for k, v in DEFAULT_PALETTE.items()}
        except Exception:
            pass
    pal = extract_from_wallpaper()
    pjson.write_text(json.dumps(pal, indent=2) + NL)
    return pal

def backup_once(src_path, bak_name):
    if not src_path.is_file():
        return
    BACKUP_DIR.mkdir(parents=True, exist_ok=True)
    dst = BACKUP_DIR / bak_name
    if not dst.is_file():
        dst.write_bytes(src_path.read_bytes())

def restore_backup(dst_path, bak_name):
    src = BACKUP_DIR / bak_name
    if src.is_file():
        dst_path.parent.mkdir(parents=True, exist_ok=True)
        dst_path.write_bytes(src.read_bytes())
        src.unlink(missing_ok=True)

def qt_argb(hex_col):
    return "#ff" + hex_col.lstrip("#").lower()

def write_qt_scheme(pal):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    c = {k: qt_argb(v) for k, v in pal.items()}
    blk = "#ff000000"
    active = [
        c["fg"], c["surface"], c["border"], c["surface"], c["chip_bg"], c["bg"],
        c["fg"], c["fg"], c["fg"], c["chip_bg"], c["bg"], blk,
        c["accent1"], c["bg"], c["accent1"], c["accent2"], c["surface"], c["bg"],
        c["surface"], c["fg"], c["muted"], c["accent1"],
    ]
    disabled = [
        c["muted"], c["surface"], c["border"], c["surface"], c["chip_bg"], c["bg"],
        c["muted"], c["muted"], c["muted"], c["chip_bg"], c["bg"], blk,
        c["surface"], c["muted"], c["muted"], c["muted"], c["surface"], c["bg"],
        c["surface"], c["muted"], c["muted"], c["muted"],
    ]
    inactive = [
        c["fg"], c["surface"], c["border"], c["surface"], c["chip_bg"], c["bg"],
        c["fg"], c["fg"], c["fg"], c["chip_bg"], c["bg"], blk,
        c["border"], c["fg"], c["accent1"], c["accent2"], c["surface"], c["bg"],
        c["surface"], c["fg"], c["muted"], c["accent1"],
    ]
    QT_SCHEME_EVOKER.parent.mkdir(parents=True, exist_ok=True)
    QT_SCHEME_EVOKER.write_text(NL.join([
        "[ColorScheme]",
        "active_colors=" + ", ".join(active),
        "disabled_colors=" + ", ".join(disabled),
        "inactive_colors=" + ", ".join(inactive),
    ]) + NL)

def patch_qtct_conf(conf_path, scheme_path):
    out = []
    replaced = False
    for line in conf_path.read_text().splitlines():
        if line.lstrip().startswith("color_scheme_path="):
            out.append(f"color_scheme_path={scheme_path}")
            replaced = True
        else:
            out.append(line)
    if not replaced:
        out.append(f"color_scheme_path={scheme_path}")
    conf_path.write_text(NL.join(out) + NL)

def patch_btop_conf(txt, new_theme, new_round):
    out = []
    for line in txt.splitlines():
        st = line.lstrip()
        if st.startswith("color_theme") and "=" in st:
            out.append(f"color_theme = {new_theme}")
        elif st.startswith("rounded_corners") and "=" in st:
            out.append(f"rounded_corners = {new_round}")
        else:
            out.append(line)
    return NL.join(out) + NL

def unpack_pal(pal):
    return (
        pal["bg"], pal["surface"], pal["chip_bg"], pal["border"],
        pal["fg"], pal["muted"], pal["accent1"], pal["accent2"],
    )

def ansi_table(pal):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    return [
        chip, "#E06C75", acc2, "#E5C07B",
        acc1, "#C678DD", acc1, fg,
        brd,  "#F28B94", acc2, "#F0D18A",
        acc1, "#D493EB", acc1, "#FFFFFF",
    ]

def is_light_hex(hex_col):
    clean = hex_col.lstrip("#")
    if len(clean) != 6:
        return False
    r = int(clean[0:2], 16) / 255.0
    g = int(clean[2:4], 16) / 255.0
    b = int(clean[4:6], 16) / 255.0
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) > 0.5

def contrast_on_hex(hex_col):
    return "#11161D" if is_light_hex(hex_col) else "#F4F7FA"

def write_text_atomic(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp.{os.getpid()}")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)

def render_sddm_theme_conf(pal):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    light = is_light_hex(bg)
    err_border = "#B42318" if light else "#E5534B"
    err_fg = "#912018" if light else "#F28B94"
    lines = [
        "[General]",
        "# Sincronizado automáticamente desde la paleta activa de Evoker Shell",
        f"bg={bg}",
        f"surface={surf}",
        f"chip_bg={chip}",
        f"border={brd}",
        f"fg={fg}",
        f"muted={muted}",
        f"accent1={acc1}",
        f"accent2={acc2}",
        f"error_border={err_border}",
        f"error_fg={err_fg}",
        "font_family=JetBrains Mono",
        "font_size=11",
        "preferred_session=niri",
    ]
    return NL.join(lines) + NL

def sync_sddm_theme(pal):
    content = render_sddm_theme_conf(pal)
    SDDM_CACHE_CONF.parent.mkdir(parents=True, exist_ok=True)
    SDDM_CACHE_CONF.write_text(content)
    if SDDM_THEME_CONF_USER.is_file():
        try:
            SDDM_THEME_CONF_USER.write_text(content)
        except OSError:
            pass

def notify_evoker_rmpc(theme_path):
    target_dir = str(RMPC_EVOKER_DIR)
    proc_root = pathlib.Path("/proc")
    if not proc_root.is_dir():
        return
    for entry in proc_root.iterdir():
        if not entry.name.isdigit():
            continue
        try:
            parts = (entry / "cmdline").read_bytes().split(bytes([0]))
            args = [b.decode("utf-8", "ignore") for b in parts if b]
        except OSError:
            continue
        if not args or pathlib.Path(args[0]).name != "rmpc":
            continue
        if any(target_dir in a for a in args[1:]):
            subprocess.run(
                ["rmpc", "remote", "--pid", entry.name, "set", "theme", str(theme_path)],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

def load_rmpc_overrides():
    if not RMPC_USER_OVERRIDES.is_file():
        return {}
    try:
        data = json.loads(RMPC_USER_OVERRIDES.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except Exception:
        return {}

def write_rmpc_theme(pal):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    on_acc1 = contrast_on_hex(acc1)
    err_col = "#B42318" if is_light_hex(bg) else "#E06C75"
    ov = load_rmpc_overrides()
    borders_map = {"double": "Double", "plain": "Plain", "rounded": "Rounded", "thick": "Thick"}
    bord = borders_map.get(str(ov.get("borders", "double")).strip().lower(), "Double")
    prog_map = {
        "dotted": '["·", "·", "●", "·", "·"]',
        "pacman": '[" ", " ", "ᗧ", "·", "ᗣ"]',
        "dots": '["●", "●", "●", "○", "○"]',
        "line": '["━", "━", "●", "─", "─"]',
        "rounded": '["", "█", "█", "░", ""]',
        "plain": '["█", "█", "█", " ", "█"]',
    }
    prog_syms = prog_map.get(str(ov.get("progress", "dotted")).strip().lower(), prog_map["dotted"])
    sel_mode = str(ov.get("selection", "filled")).strip().lower()
    curr_item = (
        f'(fg: "{acc1}", bg: "{surf}", modifiers: "Bold")'
        if sel_mode == "soft"
        else f'(fg: "{on_acc1}", bg: "{acc1}", modifiers: "Bold")'
    )
    RMPC_EVOKER_THEME.parent.mkdir(parents=True, exist_ok=True)
    sq = chr(39)
    bars = ", ".join(f"{sq}{c}{sq}" for c in ["⡀", "⣀", "⣄", "⣤", "⣦", "⣶", "⣷", "⣿"])
    inv_bars = ", ".join(f"{sq}{c}{sq}" for c in ["⠁", "⠉", "⠋", "⠛", "⠟", "⠿", "⡿", "⣿"])
    theme_ron = f"""#![enable(implicit_some)]
#![enable(unwrap_newtypes)]
#![enable(unwrap_variant_newtypes)]
(
    background_color: "{bg}",
    text_color: "{fg}",
    header_background_color: "{bg}",
    modal_background_color: "{surf}",
    modal_backdrop: true,
    preview_label_style: (fg: "{acc2}"),
    preview_metadata_group_style: (fg: "{acc2}", modifiers: "Bold"),
    highlighted_item_style: (fg: "{acc1}", modifiers: "Bold"),
    current_item_style: {curr_item},
    borders_style: (fg: "{brd}"),
    highlight_border_style: (fg: "{acc1}"),
    level_styles: (
        info: (fg: "{acc1}", bg: "{bg}"),
        warn: (fg: "{acc2}", bg: "{bg}"),
        error: (fg: "{err_col}", bg: "{bg}"),
        debug: (fg: "{muted}", bg: "{bg}"),
        trace: (fg: "{muted}", bg: "{bg}"),
    ),
    progress_bar: (
        symbols: {prog_syms},
        track_style: (fg: "{brd}"),
        elapsed_style: (fg: "{acc1}"),
        thumb_style: (fg: "{acc1}"),
        use_track_when_empty: true,
    ),
    scrollbar: (
        symbols: ["│", "█", "▲", "▼"],
        track_style: (fg: "{brd}"),
        ends_style: (fg: "{brd}"),
        thumb_style: (fg: "{acc1}"),
    ),
    tab_bar: (
        active_style: (fg: "{on_acc1}", bg: "{acc1}", modifiers: "Bold"),
        inactive_style: (fg: "{fg}"),
    ),
    browser_column_widths: [18, 32, 50],
    symbols: (
        song: "├─ 󰎆 ",
        dir: " ",
        playlist: "P",
        marker: "M",
        ellipsis: "...",
        song_style: None,
        dir_style: (fg: "{muted}"),
        playlist_style: None,
    ),
    cava: (
        bg_color: "{bg}",
        orientation: Horizontal,
        bar_symbols: [{bars}],
        inverted_bar_symbols: [{inv_bars}],
        bar_color: Rows(["{muted}", "{acc1}", "{acc2}"]),
    ),
    layout: Split(
        direction: Horizontal,
        panes: [
            (
                size: "38",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "16", borders: "ALL", border_symbols: {bord}, pane: Pane(AlbumArt)),
                        (size: "5", borders: "ALL", border_symbols: {bord}, pane: Split(
                            direction: Vertical,
                            panes: [
                                (size: "1", pane: Component("title")),
                                (size: "1", pane: Component("artist_and_album")),
                                (size: "1", pane: Pane(Property(content: [(kind: Property(Status(QueueLength()))), (kind: Text(" songs / ")), (kind: Property(Status(QueueTimeTotal()))), (kind: Text(" total"))], align: Center))),
                            ],
                        )),
                        (size: "100%", borders: "ALL", border_symbols: {bord}, pane: Pane(Lyrics)),
                    ],
                ),
            ),
            (
                size: "100%",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "3", borders: "ALL", border_symbols: {bord}, border_title: [(kind: Text(" ")), (kind: Property(Status(Elapsed))), (kind: Text(" / ")), (kind: Property(Status(Duration))), (kind: Group([(kind: Text(" (")), (kind: Property(Status(Bitrate))), (kind: Text(" kbps)"))])), (kind: Text(" [")), (kind: Property(Status(RepeatV2(on_label: "R", off_label: "R", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"))))), (kind: Text(" ")), (kind: Property(Status(RandomV2(on_label: "z", off_label: "z", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"))))), (kind: Text(" ")), (kind: Property(Status(ConsumeV2(on_label: "c", off_label: "c", oneshot_label: "c", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"), oneshot_style: (fg: "{acc2}", modifiers: "Bold"))))), (kind: Text(" ")), (kind: Property(Status(SingleV2(on_label: "1", off_label: "1", oneshot_label: "1", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"), oneshot_style: (fg: "{acc2}", modifiers: "Bold"))))), (kind: Text("] "))], border_title_alignment: Left, pane: Pane(ProgressBar)),
                        (size: "1", pane: Pane(Tabs)),
                        (size: "100%", pane: Pane(TabContent)),
                        (size: "6", borders: "ALL", border_symbols: {bord}, pane: Pane(Cava)),
                    ],
                ),
            ),
        ],
    ),
)
"""
    write_text_atomic(RMPC_EVOKER_THEME, theme_ron)
    notify_evoker_rmpc(RMPC_EVOKER_THEME)

FASTFETCH_DEFAULT_MODULES = [
    "title",
    "separator",
    "os",
    "host",
    "kernel",
    "uptime",
    "packages",
    "shell",
    "wm",
    "terminal",
    "cpu",
    "memory",
]

FASTFETCH_KEY_LABELS = {
    "os": "OS",
    "host": "HOST",
    "kernel": "KER",
    "uptime": "UP",
    "packages": "PKG",
    "shell": "SH",
    "wm": "WM",
    "de": "DE",
    "terminal": "TERM",
    "cpu": "CPU",
    "gpu": "GPU",
    "memory": "MEM",
    "disk": "DISK",
    "battery": "BAT",
    "localip": "IP",
}

def _build_fastfetch_module(item, acc1, acc2, muted):
    if isinstance(item, dict):
        return item
    if not isinstance(item, str):
        return None
    name = item.strip().lower()
    if not name:
        return None
    if name == "title":
        return {"type": "title", "color": {"user": acc1, "at": muted, "host": acc2}}
    if name == "separator":
        return {"type": "separator", "string": "─"}
    if name == "colors":
        return {"type": "colors", "symbol": "square"}
    if name in FASTFETCH_KEY_LABELS:
        return {"type": name, "key": FASTFETCH_KEY_LABELS[name]}
    return name

def load_fastfetch_overrides():
    if not FASTFETCH_USER_OVERRIDES.is_file():
        return {}
    try:
        data = json.loads(FASTFETCH_USER_OVERRIDES.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except Exception:
        return {}

def render_fastfetch_config(pal, overrides=None):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    ov = overrides if isinstance(overrides, dict) else {}

    logo_type = ov.get("logo_type")
    if not isinstance(logo_type, str) or not logo_type.strip():
        logo_type = "auto"

    raw_pad = ov.get("padding") if isinstance(ov.get("padding"), dict) else {}
    pad = {
        "top": int(raw_pad.get("top", 1)),
        "left": int(raw_pad.get("left", 2)),
        "right": int(raw_pad.get("right", 3)),
    }

    logo_color = {"1": acc1, "2": acc2}
    if isinstance(ov.get("logo_color"), dict):
        for k, v in ov["logo_color"].items():
            if isinstance(k, str) and isinstance(v, str) and v.strip():
                logo_color[k] = v.strip()

    logo_cfg = {
        "type": logo_type.strip(),
        "color": logo_color,
        "padding": pad,
    }
    logo_source = ov.get("logo_source")
    if isinstance(logo_source, str) and logo_source.strip():
        logo_cfg["source"] = logo_source.strip()

    separator = ov.get("separator")
    if not isinstance(separator, str):
        separator = "  "

    key_width = ov.get("key_width", 8)
    try:
        key_width = max(0, int(key_width))
    except (TypeError, ValueError):
        key_width = 8

    display_colors = {
        "keys": acc1,
        "title": acc2,
        "separator": muted,
    }
    output_color = ov.get("output_color")
    if isinstance(output_color, str) and output_color.strip():
        display_colors["output"] = output_color.strip()

    raw_modules = ov.get("modules")
    if not isinstance(raw_modules, list) or not raw_modules:
        raw_modules = FASTFETCH_DEFAULT_MODULES

    modules = []
    for item in raw_modules:
        built = _build_fastfetch_module(item, acc1, acc2, muted)
        if built is not None:
            modules.append(built)

    cfg = {
        "$schema": "https://github.com/fastfetch-cli/fastfetch/raw/dev/doc/json_schema.json",
        "logo": logo_cfg,
        "display": {
            "separator": separator,
            "color": display_colors,
            "key": {"width": key_width},
        },
        "modules": modules,
    }
    return json.dumps(cfg, indent=2, ensure_ascii=False) + NL

def _hex_to_sgr(hex_col):
    c = hex_col.lstrip("#")
    return f"38;2;{int(c[0:2], 16)};{int(c[2:4], 16)};{int(c[4:6], 16)}"

def _strip_jsonc(raw):
    out, i, n, in_str, esc = [], 0, len(raw), False, False
    while i < n:
        ch = raw[i]
        if in_str:
            out.append(ch)
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            out.append(ch)
            i += 1
        elif ch == "/" and i + 1 < n and raw[i + 1] == "/":
            i += 2
            while i < n and raw[i] != "\n":
                i += 1
        elif ch == "/" and i + 1 < n and raw[i + 1] == "*":
            i += 2
            while i + 1 < n and not (raw[i] == "*" and raw[i + 1] == "/"):
                i += 1
            i = min(i + 2, n)
        else:
            out.append(ch)
            i += 1
    return "".join(out)

def _adapt_user_fastfetch(pal, overrides):
    if overrides.get("preserve_user_config") is False or not FASTFETCH_USER_GLOBAL.is_file():
        return None
    try:
        data = json.loads(_strip_jsonc(FASTFETCH_USER_GLOBAL.read_text(encoding="utf-8")))
    except Exception:
        return None
    if not isinstance(data, dict):
        return None
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    fg_s, acc1_s, acc2_s, muted_s = _hex_to_sgr(fg), _hex_to_sgr(acc1), _hex_to_sgr(acc2), _hex_to_sgr(muted)
    disp = data.setdefault("display", {})
    if isinstance(disp, dict):
        col = disp.setdefault("color", {})
        if isinstance(col, dict):
            col["keys"] = acc1_s
            col["title"] = acc2_s
            col["separator"] = muted_s
    logo = data.get("logo")
    if isinstance(logo, dict):
        ltype = str(logo.get("type", "")).strip().lower()
        if ltype not in {"kitty", "kitty-direct", "kitty-icat", "sixel", "iterm", "chafa", "raw", "file-raw", "data-raw"}:
            lcol = logo.setdefault("color", {})
            if isinstance(lcol, dict):
                lcol["1"] = acc1
                lcol["2"] = acc2
    cmap = {}
    def _remap(txt):
        res, rest = [], txt
        while "{#" in rest:
            idx = rest.index("{#")
            res.append(rest[:idx])
            after = rest[idx + 2:]
            if "}" not in after:
                res.append(rest[idx:])
                return "".join(res)
            end = after.index("}")
            tok, trail = after[:end], after[end + 1:]
            if tok == "":
                res.append("{#}")
            elif tok.startswith("1;38;2;"):
                res.append("{#1;" + fg_s + "}")
            elif tok.startswith("38;2;"):
                if tok not in cmap:
                    first = trail.lstrip()[:1]
                    if first in "├└│─╭╰╮╯┌┐┘┬┴┼":
                        cmap[tok] = muted_s
                    elif first and not first.isalnum() and not first.isascii():
                        cmap[tok] = acc2_s
                    else:
                        cmap[tok] = acc1_s
                res.append("{#" + cmap[tok] + "}")
            else:
                res.append("{#" + tok + "}")
            rest = trail
        res.append(rest)
        return "".join(res)
    if isinstance(data.get("modules"), list):
        for item in data["modules"]:
            if isinstance(item, dict):
                for field in ("key", "format"):
                    if isinstance(item.get(field), str) and "{#" in item[field]:
                        item[field] = _remap(item[field])
    return json.dumps(data, indent=2, ensure_ascii=False) + NL

def write_fastfetch_config(pal, force=False):
    if not force and not FASTFETCH_EVOKER_DIR.is_dir():
        return
    overrides = load_fastfetch_overrides()
    content = _adapt_user_fastfetch(pal, overrides) or render_fastfetch_config(pal, overrides)
    write_text_atomic(FASTFETCH_EVOKER_CONF, content)

def write_standalone_themes(pal):
    CACHE_DIR.mkdir(parents=True, exist_ok=True)
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    ansi = ansi_table(pal)

    # 0. Evoker SDDM (si theme.conf.user es escribible por el usuario, sincroniza sin sudo)
    sync_sddm_theme(pal)

    # 1. palette.fish y palette.css
    (CACHE_DIR / "palette.fish").write_text(
        NL.join([f"set -g EVOKER_{k.upper()} {v}" for k, v in pal.items()]) + NL
    )
    (CACHE_DIR / "palette.css").write_text(
        NL.join([":root {"] + [f"  --evoker-{k.replace(US, DASH)}: {v};" for k, v in pal.items()] + ["}"]) + NL
    )

    # 2. Secuencias OSC para Fish / terminales
    seq = [f"{ESC}]10;{fg}{ST}", f"{ESC}]11;{bg}{ST}", f"{ESC}]12;{acc1}{ST}"]
    for idx, col in enumerate(ansi):
        seq.append(f"{ESC}]4;{idx};{col}{ST}")
    (CACHE_DIR / "terminal-sequences.txt").write_text("".join(seq))

    # 3. Vesktop CSS
    VESKTOP_THEMES.mkdir(parents=True, exist_ok=True)
    vesktop_lines = [
        "/**",
        " * @name Evoker Dynamic TUI",
        " * @description Tema TUI cuadrado sincronizado con Evoker Shell",
        " * @version 1.0.0",
        " */",
        ":root, .theme-dark {",
        f"  --evoker-bg: {bg};",
        f"  --evoker-surface: {surf};",
        f"  --evoker-chip: {chip};",
        f"  --evoker-border: {brd};",
        f"  --evoker-fg: {fg};",
        f"  --evoker-muted: {muted};",
        f"  --evoker-accent1: {acc1};",
        f"  --evoker-accent2: {acc2};",
        "  --bg-base-primary: var(--evoker-bg);",
        "  --bg-base-secondary: var(--evoker-surface);",
        "  --bg-base-tertiary: var(--evoker-chip);",
        "  --background-primary: var(--evoker-bg);",
        "  --background-secondary: var(--evoker-surface);",
        "  --background-secondary-alt: var(--evoker-chip);",
        "  --background-tertiary: var(--evoker-chip);",
        "  --background-floating: var(--evoker-surface);",
        "  --background-modifier-hover: color-mix(in srgb, var(--evoker-accent1) 14%, var(--evoker-surface));",
        "  --background-modifier-active: color-mix(in srgb, var(--evoker-accent1) 22%, var(--evoker-surface));",
        "  --background-modifier-selected: color-mix(in srgb, var(--evoker-accent1) 20%, var(--evoker-surface));",
        "  --channeltextarea-background: var(--evoker-chip);",
        "  --text-normal: var(--evoker-fg);",
        "  --text-muted: var(--evoker-muted);",
        "  --header-primary: var(--evoker-fg);",
        "  --header-secondary: var(--evoker-muted);",
        "  --interactive-normal: var(--evoker-muted);",
        "  --interactive-hover: var(--evoker-fg);",
        "  --interactive-active: var(--evoker-accent1);",
        "  --brand-experiment: var(--evoker-accent1);",
        "  --brand-experiment-500: var(--evoker-accent1);",
        "  --brand-experiment-560: var(--evoker-accent2);",
        "  --status-positive: var(--evoker-accent2);",
        f"  --font-primary: {Q}JetBrains Mono{Q}, monospace;",
        f"  --font-display: {Q}JetBrains Mono{Q}, monospace;",
        "  --radius-xs: 0px; --radius-sm: 0px; --radius-md: 0px; --radius-lg: 0px; --radius-xl: 0px;",
        "}",
        "* { border-radius: 0px !important; }",
        f"[class*={Q}sidebar_{Q}], [class*={Q}chat_{Q}], [class*={Q}members_{Q}], [class*={Q}panels_{Q}], [class*={Q}modal_{Q}] {{ border-color: var(--evoker-border) !important; }}",
    ]
    (VESKTOP_THEMES / "evoker-dynamic.theme.css").write_text(NL.join(vesktop_lines) + NL)

    # 4. Spicetify EvokerTUI
    SPICETIFY_DIR.mkdir(parents=True, exist_ok=True)
    hb, hs, hc, hbr, hf, hm, ha1, ha2 = [x.lstrip("#") for x in (bg, surf, chip, brd, fg, muted, acc1, acc2)]
    sp_lines = [
        "[evoker]",
        f"text               = {hf}",
        f"subtext            = {hm}",
        f"main               = {hb}",
        f"main-elevated      = {hs}",
        f"highlight          = {hs}",
        f"highlight-elevated = {hbr}",
        f"sidebar            = {hc}",
        f"player             = {hc}",
        f"card               = {hs}",
        f"shadow             = {hc}",
        f"selected-row       = {ha1}",
        f"button             = {ha1}",
        f"button-active      = {ha2}",
        f"button-disabled    = {hbr}",
        f"tab-active         = {hbr}",
        f"notification       = {ha1}",
        "notification-error = E06C75",
        f"misc               = {hm}",
    ]
    (SPICETIFY_DIR / "color.ini").write_text(NL.join(sp_lines) + NL)
    (SPICETIFY_DIR / "user.css").write_text(NL.join([
        "* { border-radius: 0px !important; }",
        f"body, button, input {{ font-family: {Q}JetBrains Mono{Q}, monospace !important; }}",
        ".Root__nav-bar, .Root__main-view, .Root__now-playing-bar, .Root__right-sidebar { border: 1px solid var(--spice-tab-active) !important; }",
    ]) + NL)

    # 5. btop theme
    BTOP_THEMES.mkdir(parents=True, exist_ok=True)
    btop_lines = [
        f"theme[main_bg]={Q}{bg}{Q}",
        f"theme[main_fg]={Q}{fg}{Q}",
        f"theme[title]={Q}{fg}{Q}",
        f"theme[hi_fg]={Q}{acc1}{Q}",
        f"theme[selected_bg]={Q}{surf}{Q}",
        f"theme[selected_fg]={Q}{acc1}{Q}",
        f"theme[inactive_fg]={Q}{muted}{Q}",
        f"theme[graph_text]={Q}{muted}{Q}",
        f"theme[meter_bg]={Q}{chip}{Q}",
        f"theme[proc_misc]={Q}{acc2}{Q}",
        f"theme[cpu_box]={Q}{brd}{Q}",
        f"theme[mem_box]={Q}{brd}{Q}",
        f"theme[net_box]={Q}{brd}{Q}",
        f"theme[proc_box]={Q}{brd}{Q}",
        f"theme[div_line]={Q}{brd}{Q}",
        f"theme[temp_start]={Q}{acc2}{Q}",
        f"theme[temp_mid]={Q}#E5C07B{Q}",
        f"theme[temp_end]={Q}#E06C75{Q}",
        f"theme[cpu_start]={Q}{acc2}{Q}",
        f"theme[cpu_mid]={Q}{acc1}{Q}",
        f"theme[cpu_end]={Q}#E06C75{Q}",
        f"theme[free_start]={Q}{acc2}{Q}",
        f"theme[free_mid]={Q}{acc1}{Q}",
        f"theme[free_end]={Q}{fg}{Q}",
        f"theme[cached_start]={Q}{acc1}{Q}",
        f"theme[cached_mid]={Q}{acc2}{Q}",
        f"theme[cached_end]={Q}{fg}{Q}",
        f"theme[available_start]={Q}{acc2}{Q}",
        f"theme[available_mid]={Q}{acc1}{Q}",
        f"theme[available_end]={Q}{fg}{Q}",
        f"theme[used_start]={Q}{acc1}{Q}",
        f"theme[used_mid]={Q}#E5C07B{Q}",
        f"theme[used_end]={Q}#E06C75{Q}",
        f"theme[download_start]={Q}{acc1}{Q}",
        f"theme[download_mid]={Q}{acc2}{Q}",
        f"theme[download_end]={Q}{fg}{Q}",
        f"theme[upload_start]={Q}{acc2}{Q}",
        f"theme[upload_mid]={Q}{acc1}{Q}",
        f"theme[upload_end]={Q}#E06C75{Q}",
        f"theme[process_start]={Q}{acc2}{Q}",
        f"theme[process_mid]={Q}{acc1}{Q}",
        f"theme[process_end]={Q}#E06C75{Q}",
    ]
    (BTOP_THEMES / "evoker.theme").write_text(NL.join(btop_lines) + NL)
    write_rmpc_theme(pal)
    write_fastfetch_config(pal)

def broadcast_osc(seq_path):
    if not seq_path.is_file():
        return
    data = seq_path.read_bytes()
    uid = os.getuid()
    pts_dir = pathlib.Path("/dev/pts")
    if not pts_dir.is_dir():
        return
    for entry in pts_dir.iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if entry.stat().st_uid != uid:
                continue
            fd = os.open(str(entry), os.O_WRONLY | os.O_NONBLOCK)
            try:
                os.write(fd, data)
            finally:
                os.close(fd)
        except OSError:
            pass

def reload_running_apps(seq_path):
    broadcast_osc(seq_path)
    subprocess.run(["pkill", "-USR1", "kitty"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run(["pkill", "-USR2", "btop"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

def apply_live_shared_configs(pal):
    bg, surf, chip, brd, fg, muted, acc1, acc2 = unpack_pal(pal)
    ansi = ansi_table(pal)

    # Kitty
    if KITTY_THEME.parent.is_dir():
        backup_once(KITTY_THEME, "kitty-current-theme.conf")
        klines = [
            f"foreground {fg}",
            f"background {bg}",
            f"selection_foreground {bg}",
            f"selection_background {acc1}",
            f"cursor {acc1}",
            f"cursor_text_color {bg}",
            f"url_color {acc2}",
            f"active_border_color {acc1}",
            f"inactive_border_color {brd}",
            f"active_tab_foreground {bg}",
            f"active_tab_background {acc1}",
            f"inactive_tab_foreground {muted}",
            f"inactive_tab_background {surf}",
            f"tab_bar_background {chip}",
        ] + [f"color{i} {c}" for i, c in enumerate(ansi)]
        KITTY_THEME.write_text(NL.join(klines) + NL)
        subprocess.run(["pkill", "-USR1", "kitty"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    # Foot
    if FOOT_COLORS.parent.is_dir():
        backup_once(FOOT_COLORS, "foot-evoker-colors.ini")
        hb, hf, ha1 = bg.lstrip("#"), fg.lstrip("#"), acc1.lstrip("#")
        ah = [c.lstrip("#") for c in ansi]
        flines = [
            "[colors-dark]",
            f"foreground={hf}",
            f"background={hb}",
            f"cursor={hb} {ha1}",
            f"selection-foreground={hb}",
            f"selection-background={ha1}",
        ] + [f"regular{i}={ah[i]}" for i in range(8)] + [f"bright{i}={ah[i+8]}" for i in range(8)]
        FOOT_COLORS.write_text(NL.join(flines) + NL)

    # Alacritty
    if ALACRITTY_COLORS.parent.is_dir():
        backup_once(ALACRITTY_COLORS, "alacritty-colors.toml")
        alines = [
            "[colors.primary]",
            f"background = {Q}{bg}{Q}",
            f"foreground = {Q}{fg}{Q}",
            "",
            "[colors.cursor]",
            f"text = {Q}{bg}{Q}",
            f"cursor = {Q}{acc1}{Q}",
            "",
            "[colors.selection]",
            f"text = {Q}{bg}{Q}",
            f"background = {Q}{acc1}{Q}",
            "",
            "[colors.normal]",
            f"black = {Q}{ansi[0]}{Q}",
            f"red = {Q}{ansi[1]}{Q}",
            f"green = {Q}{ansi[2]}{Q}",
            f"yellow = {Q}{ansi[3]}{Q}",
            f"blue = {Q}{ansi[4]}{Q}",
            f"magenta = {Q}{ansi[5]}{Q}",
            f"cyan = {Q}{ansi[6]}{Q}",
            f"white = {Q}{ansi[7]}{Q}",
            "",
            "[colors.bright]",
            f"black = {Q}{ansi[8]}{Q}",
            f"red = {Q}{ansi[9]}{Q}",
            f"green = {Q}{ansi[10]}{Q}",
            f"yellow = {Q}{ansi[11]}{Q}",
            f"blue = {Q}{ansi[12]}{Q}",
            f"magenta = {Q}{ansi[13]}{Q}",
            f"cyan = {Q}{ansi[14]}{Q}",
            f"white = {Q}{ansi[15]}{Q}",
        ]
        ALACRITTY_COLORS.write_text(NL.join(alines) + NL)

    # btop.conf
    if BTOP_CONF.is_file():
        BACKUP_DIR.mkdir(parents=True, exist_ok=True)
        b_bak = BACKUP_DIR / "btop-prev.json"
        txt = BTOP_CONF.read_text()
        if not b_bak.is_file():
            prev_t = f"{Q}ii-auto{Q}"
            prev_r = "true"
            for line in txt.splitlines():
                st = line.lstrip()
                if st.startswith("color_theme") and "=" in st:
                    prev_t = st.split("=", 1)[1].strip()
                elif st.startswith("rounded_corners") and "=" in st:
                    prev_r = st.split("=", 1)[1].strip()
            b_bak.write_text(json.dumps({"color_theme": prev_t, "rounded_corners": prev_r}))
        BTOP_CONF.write_text(patch_btop_conf(txt, f"{Q}evoker{Q}", "false"))

    # GTK 3 y GTK 4
    gtk_lines = [
        "/* Evoker Shell TUI palette */",
        f"@define-color window_bg_color {bg};",
        f"@define-color window_fg_color {fg};",
        f"@define-color view_bg_color {chip};",
        f"@define-color view_fg_color {fg};",
        f"@define-color headerbar_bg_color {surf};",
        f"@define-color headerbar_fg_color {fg};",
        f"@define-color headerbar_border_color {brd};",
        f"@define-color headerbar_backdrop_color {bg};",
        f"@define-color card_bg_color {surf};",
        f"@define-color card_fg_color {fg};",
        f"@define-color dialog_bg_color {surf};",
        f"@define-color dialog_fg_color {fg};",
        f"@define-color popover_bg_color {surf};",
        f"@define-color popover_fg_color {fg};",
        f"@define-color sidebar_bg_color {chip};",
        f"@define-color sidebar_fg_color {fg};",
        f"@define-color sidebar_backdrop_color {bg};",
        f"@define-color accent_bg_color {acc1};",
        f"@define-color accent_color {acc1};",
        f"@define-color accent_fg_color {bg};",
        f"@define-color success_bg_color {acc2};",
        "@define-color destructive_bg_color #E06C75;",
        f"@define-color borders {brd};",
        f"@define-color theme_bg_color {bg};",
        f"@define-color theme_fg_color {fg};",
        f"@define-color theme_base_color {chip};",
        f"@define-color theme_text_color {fg};",
        f"@define-color theme_selected_bg_color {acc1};",
        f"@define-color theme_selected_fg_color {bg};",
        f"@define-color insensitive_fg_color {muted};",
        "window, headerbar, button, entry, popover, menu, notebook, frame, .card, .view { border-radius: 0px; }",
    ]
    gtk_css = NL.join(gtk_lines) + NL
    if GTK3_CSS.parent.is_dir():
        backup_once(GTK3_CSS, "gtk3.css")
        GTK3_CSS.write_text(gtk_css)
    if GTK4_CSS.parent.is_dir():
        backup_once(GTK4_CSS, "gtk4.css")
        GTK4_CSS.write_text(gtk_css)

    # Vesktop settings.json
    if VESKTOP_SETTINGS.is_file():
        BACKUP_DIR.mkdir(parents=True, exist_ok=True)
        v_bak = BACKUP_DIR / "vesktop-prev-themes.json"
        data = json.loads(VESKTOP_SETTINGS.read_text())
        cur = data.get("enabledThemes", [])
        if not v_bak.is_file() and cur != ["evoker-dynamic.theme.css"]:
            v_bak.write_text(json.dumps(cur))
        data["enabledThemes"] = ["evoker-dynamic.theme.css"]
        VESKTOP_SETTINGS.write_text(json.dumps(data, indent=4) + NL)
    # Brave managed policy
    if BRAVE_POLICY.is_file():
        try:
            backup_once(BRAVE_POLICY, "brave-ii-theme.json")
            bdata = json.loads(BRAVE_POLICY.read_text())
            bdata["BrowserThemeColor"] = bg
            BRAVE_POLICY.write_text(json.dumps(bdata) + NL)
        except PermissionError:
            pass

    # Qt6ct / Qt5ct
    for qt_conf, bak_name in ((QT6CT_CONF, "qt6ct.conf"), (QT5CT_CONF, "qt5ct.conf")):
        if qt_conf.is_file():
            backup_once(qt_conf, bak_name)
            patch_qtct_conf(qt_conf, str(QT_SCHEME_EVOKER))

    reload_running_apps(CACHE_DIR / "terminal-sequences.txt")

def disable_and_restore():
    restore_backup(KITTY_THEME, "kitty-current-theme.conf")
    subprocess.run(["pkill", "-USR1", "kitty"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    restore_backup(FOOT_COLORS, "foot-evoker-colors.ini")
    restore_backup(ALACRITTY_COLORS, "alacritty-colors.toml")
    restore_backup(GTK3_CSS, "gtk3.css")
    restore_backup(GTK4_CSS, "gtk4.css")
    if BRAVE_POLICY.is_file():
        try:
            restore_backup(BRAVE_POLICY, "brave-ii-theme.json")
        except PermissionError:
            pass
    restore_backup(QT6CT_CONF, "qt6ct.conf")
    restore_backup(QT5CT_CONF, "qt5ct.conf")
    if SDDM_THEME_CONF_USER.is_file():
        try:
            SDDM_THEME_CONF_USER.write_text(render_sddm_theme_conf(DEFAULT_PALETTE))
        except OSError:
            pass

    b_bak = BACKUP_DIR / "btop-prev.json"
    if b_bak.is_file() and BTOP_CONF.is_file():
        prev = json.loads(b_bak.read_text())
        BTOP_CONF.write_text(patch_btop_conf(BTOP_CONF.read_text(), prev["color_theme"], prev["rounded_corners"]))
        b_bak.unlink(missing_ok=True)

    v_bak = BACKUP_DIR / "vesktop-prev-themes.json"
    if v_bak.is_file() and VESKTOP_SETTINGS.is_file():
        data = json.loads(VESKTOP_SETTINGS.read_text())
        data["enabledThemes"] = json.loads(v_bak.read_text())
        VESKTOP_SETTINGS.write_text(json.dumps(data, indent=4) + NL)
        v_bak.unlink(missing_ok=True)

    reload_running_apps(HOME / ".local/state/quickshell/user/generated/terminal/sequences.txt")

def main():
    args = sys.argv[1:]
    if "--disable" in args:
        disable_and_restore()
        return
    force_wp = "--from-wallpaper" in args
    pal = load_palette(force_wallpaper=force_wp)
    if "--only-fastfetch" in args:
        write_fastfetch_config(pal, force=True)
        return
    if "--only-rmpc" in args:
        write_rmpc_theme(pal)
        return
    write_standalone_themes(pal)
    if "--enable" in args or ACTIVE_FLAG.is_file():
        apply_live_shared_configs(pal)

if __name__ == "__main__":
    main()
