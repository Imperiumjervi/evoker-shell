//! Non-destructive `fastfetch` color adaptation and fallback config generator.
//!
//! When the user already has `~/.config/fastfetch/config.jsonc` (or `.json`), Evoker
//! preserves its entire structure (logo, modules, separators, icons, custom headers) and
//! adapts ONLY the internal color layer from Evoker's active `Palette`, writing the result
//! exclusively to Evoker's isolated config path (`~/.config/evoker/fastfetch/config.jsonc`).

use std::collections::HashMap;
use std::fs;

use evoker_core::config::TuiFrameStyle;
use evoker_core::palette::{Palette, Rgb};
use serde_json::{Map, Value, json};

use super::backend::ThemedAppsPaths;
use super::generators::hex;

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

fn rgb_sgr(c: Rgb) -> String {
    format!("38;2;{};{};{}", c.r, c.g, c.b)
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

/// Maps Evoker's `[tui].frame_style` to a subtle `fastfetch` separator glyph
/// used only in Evoker's generated fallback config (never mutating user `config.jsonc`).
#[must_use]
pub const fn fastfetch_separator_for_tui(style: TuiFrameStyle) -> &'static str {
    match style {
        TuiFrameStyle::Double => "═",
        TuiFrameStyle::Thick | TuiFrameStyle::Block => "━",
        TuiFrameStyle::Dashed => "┄",
        TuiFrameStyle::Ascii => "-",
        TuiFrameStyle::Rounded | TuiFrameStyle::Thin | TuiFrameStyle::None => "─",
    }
}

fn build_fastfetch_module(
    item: &Value,
    acc1: &str,
    acc2: &str,
    muted: &str,
    sep_glyph: &str,
) -> Option<Value> {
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
        "separator" => Some(json!({ "type": "separator", "string": sep_glyph })),
        "colors" => Some(json!({ "type": "colors", "symbol": "square" })),
        other => fastfetch_key_label(other)
            .map(|k| json!({ "type": other, "key": k }))
            .or_else(|| Some(Value::String(other.to_owned()))),
    }
}

/// Strips JSONC `//` line comments, `/* ... */` block comments, and trailing commas
/// while keeping UTF-8 string literals intact.
#[must_use]
pub fn strip_jsonc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut no_comments = Vec::with_capacity(len);
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;

    while i < len {
        let ch = chars[i];
        if in_string {
            no_comments.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        no_comments.push(ch);
        i += 1;
    }

    // Remove trailing commas before `}` or `]` outside strings.
    let mut out = String::with_capacity(input.len());
    let mut idx = 0;
    in_string = false;
    escaped = false;
    while idx < no_comments.len() {
        let ch = no_comments[idx];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            idx += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            idx += 1;
            continue;
        }
        if ch == ',' {
            let mut look = idx + 1;
            while look < no_comments.len() && no_comments[look].is_whitespace() {
                look += 1;
            }
            if look < no_comments.len() && matches!(no_comments[look], '}' | ']') {
                idx += 1;
                continue;
            }
        }
        out.push(ch);
        idx += 1;
    }
    out
}

fn is_box_drawing_prefix(after: &str) -> bool {
    after.trim_start().chars().next().is_some_and(|c| {
        matches!(
            c,
            '├' | '└'
                | '│'
                | '─'
                | '╭'
                | '╰'
                | '╮'
                | '╯'
                | '┌'
                | '┐'
                | '┘'
                | '┬'
                | '┴'
                | '┼'
        )
    })
}

fn is_symbol_prefix(after: &str) -> bool {
    after
        .trim_start()
        .chars()
        .next()
        .is_some_and(|c| !c.is_alphanumeric() && !c.is_ascii_punctuation())
}

fn remap_inline_fastfetch_colors(
    text: &str,
    palette: &Palette,
    color_map: &mut HashMap<String, String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let fg_sgr = rgb_sgr(palette.fg);
    let acc1_sgr = rgb_sgr(palette.accent1);
    let acc2_sgr = rgb_sgr(palette.accent2);
    let muted_sgr = rgb_sgr(palette.muted);

    while let Some(start) = rest.find("{#") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after_open[..end];
        let trailing = &after_open[end + 1..];

        if token.is_empty() {
            // Preserve `{#}` color reset verbatim.
            out.push_str("{#}");
        } else if let Some(base) = token.strip_prefix("1;38;2;") {
            let _ = base;
            out.push_str("{#1;");
            out.push_str(&fg_sgr);
            out.push('}');
        } else if token.starts_with("38;2;") {
            let mapped = color_map
                .entry(token.to_owned())
                .or_insert_with(|| {
                    if is_box_drawing_prefix(trailing) {
                        muted_sgr.clone()
                    } else if is_symbol_prefix(trailing) {
                        acc2_sgr.clone()
                    } else {
                        acc1_sgr.clone()
                    }
                })
                .clone();
            out.push_str("{#");
            out.push_str(&mapped);
            out.push('}');
        } else {
            // Leave unknown/non-RGB fastfetch directives untouched.
            out.push_str("{#");
            out.push_str(token);
            out.push('}');
        }
        rest = trailing;
    }
    out.push_str(rest);
    out
}

fn is_image_logo_type(logo_type: &str) -> bool {
    matches!(
        logo_type.trim().to_ascii_lowercase().as_str(),
        "kitty"
            | "kitty-direct"
            | "kitty-icat"
            | "sixel"
            | "iterm"
            | "chafa"
            | "raw"
            | "file-raw"
            | "data-raw"
    )
}

/// Non-destructively adapts an existing user `config.jsonc` by updating only its colors.
#[must_use]
pub fn adapt_user_fastfetch_config(
    raw_jsonc: &str,
    palette: &Palette,
    overrides: &Map<String, Value>,
) -> Option<String> {
    let cleaned = strip_jsonc(raw_jsonc);
    let mut root = serde_json::from_str::<Value>(&cleaned).ok()?;
    let obj = root.as_object_mut()?;

    let acc1_sgr = rgb_sgr(palette.accent1);
    let acc2_sgr = rgb_sgr(palette.accent2);
    let muted_sgr = rgb_sgr(palette.muted);
    let acc1_hex = hex(palette.accent1);
    let acc2_hex = hex(palette.accent2);

    // 1. Adapt `display.color` without altering separator, key width, or other display fields.
    let display = obj
        .entry("display".to_owned())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(disp_obj) = display.as_object_mut() {
        let colors = disp_obj
            .entry("color".to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(col_obj) = colors.as_object_mut() {
            col_obj.insert("keys".to_owned(), Value::String(acc1_sgr.clone()));
            col_obj.insert("title".to_owned(), Value::String(acc2_sgr.clone()));
            col_obj.insert("separator".to_owned(), Value::String(muted_sgr));
            if let Some(out_col) = overrides
                .get("output_color")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                col_obj.insert("output".to_owned(), Value::String(out_col.to_owned()));
            }
        }
    }

    // 2. Adapt `logo.color` ONLY for non-image logos (preserving image logos verbatim).
    if let Some(logo_obj) = obj.get_mut("logo").and_then(Value::as_object_mut) {
        let is_img = logo_obj
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(is_image_logo_type);
        if !is_img {
            let lcol = logo_obj
                .entry("color".to_owned())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(lcol_obj) = lcol.as_object_mut() {
                lcol_obj.insert("1".to_owned(), Value::String(acc1_hex));
                lcol_obj.insert("2".to_owned(), Value::String(acc2_hex));
            }
        }
    }

    // 3. Adapt inline `{#38;2;...}` color escapes inside module `key`/`format` without touching
    //    module list, ordering, icons, or custom text.
    let mut color_map = HashMap::new();
    if let Some(mods) = obj.get_mut("modules").and_then(Value::as_array_mut) {
        for item in mods {
            let Some(mobj) = item.as_object_mut() else {
                continue;
            };
            for field in ["key", "format"] {
                if let Some(raw) = mobj.get(field).and_then(Value::as_str)
                    && raw.contains("{#")
                {
                    let adapted = remap_inline_fastfetch_colors(raw, palette, &mut color_map);
                    mobj.insert(field.to_owned(), Value::String(adapted));
                }
            }
            if mobj.get("type").and_then(Value::as_str) == Some("title")
                && let Some(tcol) = mobj.get_mut("color").and_then(Value::as_object_mut)
            {
                tcol.insert("user".to_owned(), Value::String(acc1_sgr.clone()));
                tcol.insert("at".to_owned(), Value::String(rgb_sgr(palette.muted)));
                tcol.insert("host".to_owned(), Value::String(acc2_sgr.clone()));
            }
        }
    }

    let mut out = serde_json::to_string_pretty(&root).ok()?;
    out.push('\n');
    Some(out)
}

/// Renders `~/.config/evoker/fastfetch/config.jsonc` from active palette + `user.json`
/// with optional `[tui].frame_style` separator adaptation.
#[must_use]
pub fn render_fastfetch_config_with_tui(
    palette: &Palette,
    overrides: &Map<String, Value>,
    frame_style: Option<TuiFrameStyle>,
) -> String {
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
    let sep_glyph = frame_style.map_or("─", fastfetch_separator_for_tui);
    let modules: Vec<Value> = raw_modules
        .iter()
        .filter_map(|item| build_fastfetch_module(item, &acc1, &acc2, &muted, sep_glyph))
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

/// Renders Evoker's isolated `fastfetch` config, preferring non-destructive color adaptation
/// of `~/.config/fastfetch/config.jsonc` whenever it exists (unless `preserve_user_config` is
/// explicitly set to `false` in `user.json`).
#[must_use]
pub fn render_fastfetch_for_paths(
    paths: &ThemedAppsPaths,
    palette: &Palette,
    overrides: &Map<String, Value>,
) -> String {
    render_fastfetch_for_paths_with_tui(paths, palette, overrides, None)
}

/// Same as [`render_fastfetch_for_paths`] with optional `[tui].frame_style` separator adaptation
/// for Evoker's generated fallback config (user `config.jsonc` is preserved intact).
#[must_use]
pub fn render_fastfetch_for_paths_with_tui(
    paths: &ThemedAppsPaths,
    palette: &Palette,
    overrides: &Map<String, Value>,
    frame_style: Option<TuiFrameStyle>,
) -> String {
    let preserve = overrides
        .get("preserve_user_config")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if preserve {
        for candidate in [
            paths.user_fastfetch_conf(),
            paths.config_home.join("fastfetch/config.json"),
        ] {
            if let Ok(raw) = fs::read_to_string(&candidate)
                && let Some(adapted) = adapt_user_fastfetch_config(&raw, palette, overrides)
            {
                return adapted;
            }
        }
    }
    render_fastfetch_config_with_tui(palette, overrides, frame_style)
}
