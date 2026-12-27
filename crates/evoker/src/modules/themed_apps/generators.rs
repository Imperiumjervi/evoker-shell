//! Pure-Rust theme/config generators for Evoker opt-in themed apps.
//!
//! Covers `lazygit`, `yazi`, `btop`, `fish`, terminals (`foot`, `kitty`, `alacritty`),
//! `GTK 3/4`, and `Vesktop / Spicetify`, with automatic dark/light WCAG contrast and
//! lightweight CSS rules tuned for modest hardware (Intel N100).

use evoker_core::palette::{Palette, Rgb};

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

pub(super) fn err_hex(bg: Rgb) -> &'static str {
    if is_light(bg) { "#B42318" } else { "#E06C75" }
}

pub(super) fn warn_hex(bg: Rgb) -> &'static str {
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

/// Renders `~/.local/state/evoker/themes/fish/palette.fish` (`set -g` only, zero universal leaks).
#[must_use]
pub fn render_fish_palette(p: &Palette) -> String {
    format!(
        "# Auto-generado por Evoker Shell (aislado, solo set -g)\n\
set -g EVOKER_BG {}\n\
set -g EVOKER_SURFACE {}\n\
set -g EVOKER_CHIP_BG {}\n\
set -g EVOKER_BORDER {}\n\
set -g EVOKER_FG {}\n\
set -g EVOKER_MUTED {}\n\
set -g EVOKER_ACCENT1 {}\n\
set -g EVOKER_ACCENT2 {}\n",
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    )
}

/// Renders OSC 10/11/12/4 escape sequences for live terminals while Evoker is active.
#[must_use]
pub fn render_terminal_sequences(p: &Palette) -> String {
    let a = ansi_table(p);
    let mut out = format!(
        "\x1b]10;{}\x1b\\\x1b]11;{}\x1b\\\x1b]12;{}\x1b\\",
        hex(p.fg),
        hex(p.bg),
        hex(p.accent1),
    );
    for (idx, col) in a.iter().enumerate() {
        out.push_str(&format!("\x1b]4;{idx};{col}\x1b\\"));
    }
    out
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

/// Renders `~/.config/evoker/yazi/theme.toml` (clean, lightweight TUI file manager theme).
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
    let on_acc2 = contrast_on(p.accent2);
    let err = err_hex(p.bg);
    let warn = warn_hex(p.bg);
    format!(
        r#"# Auto-generado por Evoker Shell (aislado · evoker-yazi)
[mgr]
cwd = {{ fg = "{acc1}", bold = true }}
hovered = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
preview_hovered = {{ bg = "{surf}", underline = true }}
find_keyword = {{ fg = "{acc2}", bold = true }}
find_position = {{ fg = "{muted}", bg = "{chip}" }}
marker_copied = {{ fg = "{acc2}", bg = "{acc2}" }}
marker_cut = {{ fg = "{err}", bg = "{err}" }}
marker_marked = {{ fg = "{warn}", bg = "{warn}" }}
marker_selected = {{ fg = "{acc1}", bg = "{acc1}" }}
count_copied = {{ fg = "{on_acc2}", bg = "{acc2}" }}
count_cut = {{ fg = "{bg}", bg = "{err}" }}
count_selected = {{ fg = "{on_acc1}", bg = "{acc1}" }}
border_symbol = "│"
border_style = {{ fg = "{brd}" }}

[tabs]
active = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
inactive = {{ fg = "{muted}", bg = "{surf}" }}
sep_inner = {{ open = "", close = "" }}
sep_outer = {{ open = "", close = "" }}

[mode]
normal_main = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
normal_alt = {{ fg = "{fg}", bg = "{surf}" }}
select_main = {{ fg = "{on_acc2}", bg = "{acc2}", bold = true }}
select_alt = {{ fg = "{fg}", bg = "{surf}" }}
unset_main = {{ fg = "{bg}", bg = "{warn}", bold = true }}
unset_alt = {{ fg = "{fg}", bg = "{surf}" }}

[status]
overall = {{ fg = "{fg}", bg = "{bg}" }}
sep_left = {{ open = "", close = "" }}
sep_right = {{ open = "", close = "" }}
perm_type = {{ fg = "{acc1}" }}
perm_read = {{ fg = "{acc2}" }}
perm_write = {{ fg = "{warn}" }}
perm_exec = {{ fg = "{err}" }}
perm_sep = {{ fg = "{muted}" }}
progress_label = {{ fg = "{fg}", bold = true }}
progress_normal = {{ fg = "{acc1}", bg = "{surf}" }}
progress_error = {{ fg = "{err}", bg = "{surf}" }}

[input]
border = {{ fg = "{acc1}" }}
title = {{ fg = "{acc1}", bold = true }}
value = {{ fg = "{fg}" }}
selected = {{ reversed = true }}

[confirm]
border = {{ fg = "{acc1}" }}
title = {{ fg = "{acc1}", bold = true }}
body = {{ fg = "{fg}" }}
btn_yes = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
btn_no = {{ fg = "{muted}", bg = "{surf}" }}

[pick]
border = {{ fg = "{acc1}" }}
active = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
inactive = {{ fg = "{fg}" }}

[which]
mask = {{ bg = "{chip}" }}
cand = {{ fg = "{acc1}" }}
rest = {{ fg = "{muted}" }}
desc = {{ fg = "{fg}" }}
separator_style = {{ fg = "{brd}" }}

[notify]
title_info = {{ fg = "{acc1}" }}
title_warn = {{ fg = "{warn}" }}
title_error = {{ fg = "{err}" }}

[help]
on = {{ fg = "{acc1}" }}
run = {{ fg = "{acc2}" }}
desc = {{ fg = "{fg}" }}
hovered = {{ fg = "{on_acc1}", bg = "{acc1}", bold = true }}
footer = {{ fg = "{muted}", bg = "{surf}" }}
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

/// Lightweight Vesktop/Discord CSS (scoped tokens + targeted radii, zero backdrop blur for N100).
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
    let on_acc1 = contrast_on(p.accent1);
    let err = err_hex(p.bg);
    format!(
        r#"/**
 * @name Evoker Dynamic TUI
 * @description Tema TUI ligero y cuadrado sincronizado con Evoker Shell
 * @version 1.1.0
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
  --evoker-on-accent: {on_acc1};
  --bg-base-primary: var(--evoker-bg);
  --bg-base-secondary: var(--evoker-surface);
  --bg-base-tertiary: var(--evoker-chip);
  --background-primary: var(--evoker-bg);
  --background-secondary: var(--evoker-surface);
  --background-secondary-alt: var(--evoker-chip);
  --background-tertiary: var(--evoker-chip);
  --background-floating: var(--evoker-surface);
  --background-modifier-accent: var(--evoker-border);
  --channeltextarea-background: var(--evoker-chip);
  --text-normal: var(--evoker-fg);
  --text-muted: var(--evoker-muted);
  --header-primary: var(--evoker-fg);
  --header-secondary: var(--evoker-muted);
  --interactive-normal: var(--evoker-muted);
  --interactive-hover: var(--evoker-fg);
  --interactive-active: var(--evoker-accent1);
  --brand-experiment: var(--evoker-accent1);
  --brand-experiment-500: var(--evoker-accent1);
  --brand-experiment-560: var(--evoker-accent2);
  --status-positive: var(--evoker-accent2);
  --status-danger: {err};
  --font-primary: "JetBrains Mono", monospace;
  --font-display: "JetBrains Mono", monospace;
  --radius-xs: 0px;
  --radius-sm: 0px;
  --radius-md: 0px;
  --radius-lg: 0px;
  --radius-xl: 0px;
}}
button, input, textarea, [role="dialog"], [role="menu"], [class*="panel_"], [class*="card_"], [class*="modal_"] {{
  border-radius: 0px !important;
}}
[class*="sidebar_"], [class*="chat_"], [class*="members_"], [class*="panels_"], [class*="modal_"] {{
  border-color: var(--evoker-border) !important;
}}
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

/// Lightweight Spicetify CSS (no universal `*` selector, crisp 1px TUI layout for Intel N100).
#[must_use]
pub fn render_spicetify_user_css() -> &'static str {
    concat!(
        ":root { --border-radius: 0px; }\n",
        "body, button, input { font-family: \"JetBrains Mono\", monospace !important; }\n",
        ".Root__nav-bar, .Root__main-view, .Root__now-playing-bar, .Root__right-sidebar {\n",
        "  border: 1px solid var(--spice-tab-active) !important;\n",
        "  border-radius: 0px !important;\n",
        "}\n",
        "button, input, .main-card-card, .main-contextMenu-menu, .x-searchInput-searchInputInput {\n",
        "  border-radius: 0px !important;\n",
        "}\n",
    )
}
