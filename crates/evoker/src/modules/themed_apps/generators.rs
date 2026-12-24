//! Pure-Rust theme/config generators for Evoker opt-in themed apps.
//!
//! Covers `fastfetch`, `rmpc`, `lazygit`, `yazi`, `btop`, terminals (`foot`, `kitty`,
//! `alacritty`), `GTK 3/4`, and `Vesktop / Spicetify`, with automatic dark/light WCAG contrast.

use evoker_core::palette::{Palette, Rgb};
use serde_json::{Map, Value, json};

const FASTFETCH_DEFAULT_MODULES: &[&str] = &[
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
];

#[must_use]
pub fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

#[must_use]
pub fn is_light(c: Rgb) -> bool {
    (0.2126 * f64::from(c.r) + 0.7152 * f64::from(c.g) + 0.0722 * f64::from(c.b)) > 127.5
}

#[must_use]
pub fn contrast_on(c: Rgb) -> &'static str {
    if is_light(c) { "#11161D" } else { "#F4F7FA" }
}

fn err_hex(bg: Rgb) -> &'static str {
    if is_light(bg) { "#B42318" } else { "#E06C75" }
}

fn warn_hex(bg: Rgb) -> &'static str {
    if is_light(bg) { "#9A6700" } else { "#E5C07B" }
}

fn ansi_table(p: &Palette) -> [String; 16] {
    let chip = hex(p.chip_bg);
    let brd = hex(p.border);
    let fg = hex(p.fg);
    let acc1 = hex(p.accent1);
    let acc2 = hex(p.accent2);
    let red = err_hex(p.bg).to_owned();
    let yel = warn_hex(p.bg).to_owned();
    [
        chip,
        red,
        acc2.clone(),
        yel,
        acc1.clone(),
        "#C678DD".to_owned(),
        acc1.clone(),
        fg,
        brd,
        "#F28B94".to_owned(),
        acc2,
        "#F0D18A".to_owned(),
        acc1.clone(),
        "#D493EB".to_owned(),
        acc1,
        "#FFFFFF".to_owned(),
    ]
}

fn fastfetch_key_label(name: &str) -> Option<&'static str> {
    match name {
        "os" => Some("OS"),
        "host" => Some("HOST"),
        "kernel" => Some("KER"),
        "uptime" => Some("UP"),
        "packages" => Some("PKG"),
        "shell" => Some("SH"),
        "wm" => Some("WM"),
        "de" => Some("DE"),
        "terminal" => Some("TERM"),
        "cpu" => Some("CPU"),
        "gpu" => Some("GPU"),
        "memory" => Some("MEM"),
        "disk" => Some("DISK"),
        "battery" => Some("BAT"),
        "localip" => Some("IP"),
        _ => None,
    }
}

fn build_fastfetch_module(item: &Value, acc1: &str, acc2: &str, muted: &str) -> Option<Value> {
    if item.is_object() {
        return Some(item.clone());
    }
    let raw = item.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let name = raw.to_ascii_lowercase();
    match name.as_str() {
        "title" => Some(json!({
            "type": "title",
            "color": { "user": acc1, "at": muted, "host": acc2 }
        })),
        "separator" => Some(json!({ "type": "separator", "string": "─" })),
        "colors" => Some(json!({ "type": "colors", "symbol": "square" })),
        other => fastfetch_key_label(other)
            .map(|k| json!({ "type": other, "key": k }))
            .or_else(|| Some(Value::String(other.to_owned()))),
    }
}

/// Renders `~/.config/evoker/fastfetch/config.jsonc` from active palette + `user.json`.
#[must_use]
pub fn render_fastfetch_config(palette: &Palette, overrides: &Map<String, Value>) -> String {
    let acc1 = hex(palette.accent1);
    let acc2 = hex(palette.accent2);
    let muted = hex(palette.muted);

    let logo_type = overrides
        .get("logo_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("auto");

    let pad_obj = overrides.get("padding").and_then(Value::as_object);
    let pad_top = pad_obj
        .and_then(|p| p.get("top"))
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let pad_left = pad_obj
        .and_then(|p| p.get("left"))
        .and_then(Value::as_i64)
        .unwrap_or(2);
    let pad_right = pad_obj
        .and_then(|p| p.get("right"))
        .and_then(Value::as_i64)
        .unwrap_or(3);

    let mut logo_color = Map::new();
    logo_color.insert("1".to_owned(), Value::String(acc1.clone()));
    logo_color.insert("2".to_owned(), Value::String(acc2.clone()));
    if let Some(custom) = overrides.get("logo_color").and_then(Value::as_object) {
        for (k, v) in custom {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                logo_color.insert(k.clone(), Value::String(s.to_owned()));
            }
        }
    }

    let mut logo = Map::new();
    logo.insert("type".to_owned(), Value::String(logo_type.to_owned()));
    logo.insert("color".to_owned(), Value::Object(logo_color));
    logo.insert(
        "padding".to_owned(),
        json!({ "top": pad_top, "left": pad_left, "right": pad_right }),
    );
    if let Some(src) = overrides
        .get("logo_source")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        logo.insert("source".to_owned(), Value::String(src.to_owned()));
    }

    let separator = overrides
        .get("separator")
        .and_then(Value::as_str)
        .unwrap_or("  ");
    let key_width = overrides
        .get("key_width")
        .and_then(Value::as_u64)
        .unwrap_or(8);

    let mut display_colors = Map::new();
    display_colors.insert("keys".to_owned(), Value::String(acc1.clone()));
    display_colors.insert("title".to_owned(), Value::String(acc2.clone()));
    display_colors.insert("separator".to_owned(), Value::String(muted.clone()));
    if let Some(out_col) = overrides
        .get("output_color")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        display_colors.insert("output".to_owned(), Value::String(out_col.to_owned()));
    }

    let raw_modules: Vec<Value> = overrides
        .get("modules")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            FASTFETCH_DEFAULT_MODULES
                .iter()
                .map(|m| Value::String((*m).to_owned()))
                .collect()
        });
    let modules: Vec<Value> = raw_modules
        .iter()
        .filter_map(|item| build_fastfetch_module(item, &acc1, &acc2, &muted))
        .collect();

    let cfg = json!({
        "$schema": "https://github.com/fastfetch-cli/fastfetch/raw/dev/doc/json_schema.json",
        "logo": Value::Object(logo),
        "display": {
            "separator": separator,
            "color": Value::Object(display_colors),
            "key": { "width": key_width }
        },
        "modules": modules
    });
    let mut text = serde_json::to_string_pretty(&cfg).unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    text
}

/// Renders `~/.config/evoker/rmpc/themes/evoker.ron` with light/dark WCAG contrast.
#[must_use]
pub fn render_rmpc_theme(p: &Palette) -> String {
    let (bg, surf, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let err = err_hex(p.bg);
    format!(
        r#"#![enable(implicit_some)]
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
    current_item_style: (fg: "{on_acc1}", bg: "{acc1}", modifiers: "Bold"),
    borders_style: (fg: "{brd}"),
    highlight_border_style: (fg: "{acc1}"),
    level_styles: (
        info: (fg: "{acc1}", bg: "{bg}"),
        warn: (fg: "{acc2}", bg: "{bg}"),
        error: (fg: "{err}", bg: "{bg}"),
        debug: (fg: "{muted}", bg: "{bg}"),
        trace: (fg: "{muted}", bg: "{bg}"),
    ),
    progress_bar: (
        symbols: ["─", "─", "█", "─", "─"],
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
        inactive_style: (fg: "{muted}"),
    ),
    browser_column_widths: [18, 32, 50],
    cava: (
        bg_color: "{bg}",
        orientation: Horizontal,
        bar_color: Rows(["{muted}", "{acc1}", "{acc2}"]),
    ),
)
"#
    )
}

/// Renders `~/.config/evoker/lazygit/config.yml` (sharp TUI border + live palette).
#[must_use]
pub fn render_lazygit_config(p: &Palette) -> String {
    let (surf, brd, fg, muted, acc1, acc2) = (
        hex(p.surface),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let err = err_hex(p.bg);
    let on_acc1 = contrast_on(p.accent1);
    format!(
        r#"# Auto-generado por Evoker Shell (opt-in · evoker-lazygit)
gui:
  border: single
  theme:
    activeBorderColor:
      - "{acc1}"
      - bold
    inactiveBorderColor:
      - "{brd}"
    searchingActiveBorderColor:
      - "{acc2}"
      - bold
    optionsTextColor:
      - "{acc1}"
    selectedLineBgColor:
      - "{surf}"
    cherryPickedCommitFgColor:
      - "{on_acc1}"
    cherryPickedCommitBgColor:
      - "{acc1}"
    markedBaseCommitFgColor:
      - "{acc2}"
    unstagedChangesColor:
      - "{err}"
    defaultFgColor:
      - "{fg}"
    inactiveViewSelectedLineBgColor:
      - "{surf}"
  authorColors:
    "*": "{muted}"
"#
    )
}

/// Renders `~/.config/evoker/yazi/theme.toml` (sharp TUI file manager theme).
#[must_use]
pub fn render_yazi_theme(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let err = err_hex(p.bg);
    format!(
        r#"# Auto-generado por Evoker Shell (opt-in · evoker-yazi)
[mgr]
cwd = {{ fg = "{acc1}", bold = true }}
hovered = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
preview_hovered = {{ bg = "{surf}", underline = true }}
find_keyword = {{ fg = "{acc2}", bold = true }}
find_position = {{ fg = "{muted}", bg = "{chip}" }}
marker_copied = {{ fg = "{acc2}", bg = "{acc2}" }}
marker_cut = {{ fg = "{err}", bg = "{err}" }}
marker_selected = {{ fg = "{acc1}", bg = "{acc1}" }}
tab_active = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
tab_inactive = {{ fg = "{muted}", bg = "{surf}" }}
border_symbol = "│"
border_style = {{ fg = "{brd}" }}

[status]
overall = {{ fg = "{fg}", bg = "{bg}" }}
sep_left = {{ open = "", close = "" }}
sep_right = {{ open = "", close = "" }}
progress_label = {{ fg = "{fg}", bold = true }}
progress_normal = {{ fg = "{acc1}", bg = "{surf}" }}
progress_error = {{ fg = "{err}", bg = "{surf}" }}

[input]
border = {{ fg = "{acc1}" }}
title = {{ fg = "{acc1}", bold = true }}
value = {{ fg = "{fg}" }}
selected = {{ reversed = true }}

[which]
mask = {{ bg = "{chip}" }}
cand = {{ fg = "{acc1}" }}
rest = {{ fg = "{muted}" }}
desc = {{ fg = "{fg}" }}
separator_style = {{ fg = "{brd}" }}
"#
    )
}

/// Renders `~/.config/btop/themes/evoker.theme`.
#[must_use]
pub fn render_btop_theme(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let err = err_hex(p.bg);
    let warn = warn_hex(p.bg);
    format!(
        r#"theme[main_bg]="{bg}"
theme[main_fg]="{fg}"
theme[title]="{fg}"
theme[hi_fg]="{acc1}"
theme[selected_bg]="{surf}"
theme[selected_fg]="{acc1}"
theme[inactive_fg]="{muted}"
theme[graph_text]="{muted}"
theme[meter_bg]="{chip}"
theme[proc_misc]="{acc2}"
theme[cpu_box]="{brd}"
theme[mem_box]="{brd}"
theme[net_box]="{brd}"
theme[proc_box]="{brd}"
theme[div_line]="{brd}"
theme[temp_start]="{acc2}"
theme[temp_mid]="{warn}"
theme[temp_end]="{err}"
theme[cpu_start]="{acc2}"
theme[cpu_mid]="{acc1}"
theme[cpu_end]="{err}"
theme[free_start]="{acc2}"
theme[free_mid]="{acc1}"
theme[free_end]="{fg}"
theme[cached_start]="{acc1}"
theme[cached_mid]="{acc2}"
theme[cached_end]="{fg}"
theme[available_start]="{acc2}"
theme[available_mid]="{acc1}"
theme[available_end]="{fg}"
theme[used_start]="{acc1}"
theme[used_mid]="{warn}"
theme[used_end]="{err}"
theme[download_start]="{acc1}"
theme[download_mid]="{acc2}"
theme[download_end]="{fg}"
theme[upload_start]="{acc2}"
theme[upload_mid]="{acc1}"
theme[upload_end]="{err}"
theme[process_start]="{acc2}"
theme[process_mid]="{acc1}"
theme[process_end]="{err}"
"#
    )
}

#[must_use]
pub fn render_foot_colors(p: &Palette) -> String {
    let a = ansi_table(p);
    let hb = hex(p.bg).trim_start_matches('#').to_owned();
    let hf = hex(p.fg).trim_start_matches('#').to_owned();
    let ha1 = hex(p.accent1).trim_start_matches('#').to_owned();
    let mut out = format!(
        "[colors-dark]\nforeground={hf}\nbackground={hb}\ncursor={hb} {ha1}\nselection-foreground={hb}\nselection-background={ha1}\n"
    );
    for (i, c) in a.iter().take(8).enumerate() {
        out.push_str(&format!("regular{i}={}\n", c.trim_start_matches('#')));
    }
    for (i, c) in a.iter().skip(8).enumerate() {
        out.push_str(&format!("bright{i}={}\n", c.trim_start_matches('#')));
    }
    out
}

#[must_use]
pub fn render_kitty_theme(p: &Palette) -> String {
    let a = ansi_table(p);
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let mut out = format!(
        "foreground {fg}\nbackground {bg}\nselection_foreground {on_acc1}\nselection_background {acc1}\ncursor {acc1}\ncursor_text_color {on_acc1}\nurl_color {acc2}\nactive_border_color {acc1}\ninactive_border_color {brd}\nactive_tab_foreground {on_acc1}\nactive_tab_background {acc1}\ninactive_tab_foreground {muted}\ninactive_tab_background {surf}\ntab_bar_background {chip}\n"
    );
    for (i, c) in a.iter().enumerate() {
        out.push_str(&format!("color{i} {c}\n"));
    }
    out
}

#[must_use]
pub fn render_alacritty_colors(p: &Palette) -> String {
    let a = ansi_table(p);
    let (bg, fg, acc1) = (hex(p.bg), hex(p.fg), hex(p.accent1));
    let on_acc1 = contrast_on(p.accent1);
    format!(
        "[colors.primary]\nbackground = \"{bg}\"\nforeground = \"{fg}\"\n\n[colors.cursor]\ntext = \"{on_acc1}\"\ncursor = \"{acc1}\"\n\n[colors.selection]\ntext = \"{on_acc1}\"\nbackground = \"{acc1}\"\n\n[colors.normal]\nblack = \"{}\"\nred = \"{}\"\ngreen = \"{}\"\nyellow = \"{}\"\nblue = \"{}\"\nmagenta = \"{}\"\ncyan = \"{}\"\nwhite = \"{}\"\n\n[colors.bright]\nblack = \"{}\"\nred = \"{}\"\ngreen = \"{}\"\nyellow = \"{}\"\nblue = \"{}\"\nmagenta = \"{}\"\ncyan = \"{}\"\nwhite = \"{}\"\n",
        a[0],
        a[1],
        a[2],
        a[3],
        a[4],
        a[5],
        a[6],
        a[7],
        a[8],
        a[9],
        a[10],
        a[11],
        a[12],
        a[13],
        a[14],
        a[15]
    )
}

#[must_use]
pub fn render_gtk_css(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let err = err_hex(p.bg);
    format!(
        r#"/* Evoker Shell TUI palette */
@define-color window_bg_color {bg};
@define-color window_fg_color {fg};
@define-color view_bg_color {chip};
@define-color view_fg_color {fg};
@define-color headerbar_bg_color {surf};
@define-color headerbar_fg_color {fg};
@define-color headerbar_border_color {brd};
@define-color headerbar_backdrop_color {bg};
@define-color card_bg_color {surf};
@define-color card_fg_color {fg};
@define-color dialog_bg_color {surf};
@define-color dialog_fg_color {fg};
@define-color popover_bg_color {surf};
@define-color popover_fg_color {fg};
@define-color sidebar_bg_color {chip};
@define-color sidebar_fg_color {fg};
@define-color sidebar_backdrop_color {bg};
@define-color accent_bg_color {acc1};
@define-color accent_color {acc1};
@define-color accent_fg_color {on_acc1};
@define-color success_bg_color {acc2};
@define-color destructive_bg_color {err};
@define-color borders {brd};
@define-color theme_bg_color {bg};
@define-color theme_fg_color {fg};
@define-color theme_base_color {chip};
@define-color theme_text_color {fg};
@define-color theme_selected_bg_color {acc1};
@define-color theme_selected_fg_color {on_acc1};
@define-color insensitive_fg_color {muted};
window, headerbar, button, entry, popover, menu, notebook, frame, .card, .view {{ border-radius: 0px; }}
"#
    )
}

#[must_use]
pub fn render_vesktop_css(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    format!(
        r#"/**
 * @name Evoker Dynamic TUI
 * @description Tema TUI cuadrado sincronizado con Evoker Shell
 * @version 1.0.0
 */
:root, .theme-dark, .theme-light {{
  --evoker-bg: {bg};
  --evoker-surface: {surf};
  --evoker-chip: {chip};
  --evoker-border: {brd};
  --evoker-fg: {fg};
  --evoker-muted: {muted};
  --evoker-accent1: {acc1};
  --evoker-accent2: {acc2};
  --bg-base-primary: var(--evoker-bg);
  --bg-base-secondary: var(--evoker-surface);
  --bg-base-tertiary: var(--evoker-chip);
  --background-primary: var(--evoker-bg);
  --background-secondary: var(--evoker-surface);
  --background-secondary-alt: var(--evoker-chip);
  --background-tertiary: var(--evoker-chip);
  --background-floating: var(--evoker-surface);
  --channeltextarea-background: var(--evoker-chip);
  --text-normal: var(--evoker-fg);
  --text-muted: var(--evoker-muted);
  --header-primary: var(--evoker-fg);
  --header-secondary: var(--evoker-muted);
  --interactive-active: var(--evoker-accent1);
  --brand-experiment: var(--evoker-accent1);
  --status-positive: var(--evoker-accent2);
  --font-primary: "JetBrains Mono", monospace;
  --font-display: "JetBrains Mono", monospace;
  --radius-xs: 0px; --radius-sm: 0px; --radius-md: 0px; --radius-lg: 0px; --radius-xl: 0px;
}}
* {{ border-radius: 0px !important; }}
"#
    )
}

#[must_use]
pub fn render_spicetify_color_ini(p: &Palette) -> String {
    let strip = |c: Rgb| hex(c).trim_start_matches('#').to_owned();
    let (hb, hs, hc, hbr, hf, hm, ha1, ha2) = (
        strip(p.bg),
        strip(p.surface),
        strip(p.chip_bg),
        strip(p.border),
        strip(p.fg),
        strip(p.muted),
        strip(p.accent1),
        strip(p.accent2),
    );
    let err = err_hex(p.bg).trim_start_matches('#');
    format!(
        "[evoker]\ntext               = {hf}\nsubtext            = {hm}\nmain               = {hb}\nmain-elevated      = {hs}\nhighlight          = {hs}\nhighlight-elevated = {hbr}\nsidebar            = {hc}\nplayer             = {hc}\ncard               = {hs}\nshadow             = {hc}\nselected-row       = {ha1}\nbutton             = {ha1}\nbutton-active      = {ha2}\nbutton-disabled    = {hbr}\ntab-active         = {hbr}\nnotification       = {ha1}\nnotification-error = {err}\nmisc               = {hm}\n"
    )
}

#[must_use]
pub fn render_spicetify_user_css() -> &'static str {
    "* { border-radius: 0px !important; }\nbody, button, input { font-family: \"JetBrains Mono\", monospace !important; }\n.Root__nav-bar, .Root__main-view, .Root__now-playing-bar, .Root__right-sidebar { border: 1px solid var(--spice-tab-active) !important; }\n"
}
