//! Zero-dependency parser for all `binds { ... }` blocks across `~/.config/niri/config.kdl`
//! and its included `.kdl` files, plus safe KDL action formatter for custom user keybinds.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use evoker_core::config::EvokerPaths;

/// One keybind discovered from Niri's KDL configuration (`config.kdl` or included files).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredBind {
    pub key: String,
    pub label: String,
    pub action: String,
    /// Short origin tag (`"Niri"` or `"Evoker"`).
    pub source: &'static str,
}

/// Known Niri built-in action prefixes so plain commands like `"firefox"` auto-wrap in `spawn`.
const NIRI_BUILTIN_PREFIXES: &[&str] = &[
    "spawn",
    "close-window",
    "toggle-",
    "focus-",
    "move-",
    "maximize-",
    "fullscreen-",
    "expand-",
    "center-",
    "set-",
    "switch-",
    "consume-",
    "expel-",
    "reset-",
    "quit",
    "power-off-monitors",
    "power-on-monitors",
    "show-hotkey-overlay",
    "screenshot",
    "do-screen-transition",
    "suspend",
];

/// Formats a user-entered action or plain command into a valid Niri KDL bind body (`...;`).
///
/// - Native Niri actions (`close-window`, `focus-workspace 1`, `spawn "firefox"`) pass through cleanly.
/// - Plain commands (`firefox`, `flatpak run com.brave.Origin`, `foot -e btop`) auto-wrap in `spawn`.
/// - Shell expressions containing pipes/redirections/chaining (`&&`, `|`, `$`, `;`) wrap in `spawn "sh" "-c" "..."`.
#[must_use]
pub fn format_niri_bind_kdl_action(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(';').trim();
    if trimmed.is_empty()
        || trimmed.chars().any(char::is_control)
        || trimmed.contains('{')
        || trimmed.contains('}')
        || trimmed.contains("//")
        || trimmed.contains("/*")
    {
        return String::new();
    }
    if NIRI_BUILTIN_PREFIXES.iter().any(|p| {
        if p.ends_with('-') {
            trimmed.starts_with(p)
        } else {
            trimmed == *p || trimmed.starts_with(&format!("{p} "))
        }
    }) {
        if trimmed.contains(';') {
            return String::new();
        }
        return format!("{trimmed};");
    }
    let needs_shell = trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.contains('|')
        || trimmed.contains('$')
        || trimmed.contains('>')
        || trimmed.contains('<')
        || trimmed.contains(';');
    if needs_shell {
        let escaped = trimmed.replace('\\', "\\\\").replace('"', "\\\"");
        return format!("spawn \"sh\" \"-c\" \"{escaped}\";");
    }
    let args = split_simple_args(trimmed);
    if args.is_empty() {
        return String::new();
    }
    let mut out = String::from("spawn");
    for arg in args {
        let escaped = arg.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(" \"");
        out.push_str(&escaped);
        out.push('"');
    }
    out.push(';');
    out
}

fn split_simple_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

const MAX_INCLUDE_DEPTH: usize = 16;
const MAX_KDL_FILE_BYTES: u64 = 1024 * 1024;

/// Discovers ALL active keybinds from `~/.config/niri/config.kdl` and its included `.kdl` files
/// (excluding `niri-system.kdl`, which is already managed directly in `config.toml`).
#[must_use]
pub fn discover_niri_binds(paths: Option<&EvokerPaths>) -> Vec<DiscoveredBind> {
    let niri_cfg = paths
        .and_then(|p| p.config_dir.parent())
        .map(|base| base.join("niri/config.kdl"))
        .or_else(|| {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(|v| PathBuf::from(v).join("niri/config.kdl"))
        })
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/niri/config.kdl"))
        });

    let Some(root_cfg) = niri_cfg else {
        return Vec::new();
    };
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    collect_from_kdl_file(&root_cfg, 0, &mut visited, &mut out);
    out
}

/// Discovers lowercased user keybind combos from `niri_cfg` and its included `.kdl` files
/// (excluding `niri-system.kdl`) so Evoker never silently overrides existing user binds.
#[must_use]
pub fn discover_user_niri_bind_keys(niri_cfg: &Path) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut binds = Vec::new();
    collect_from_kdl_file(niri_cfg, 0, &mut visited, &mut binds);
    binds
        .into_iter()
        .map(|b| b.key.trim().to_ascii_lowercase())
        .filter(|k| !k.is_empty())
        .collect()
}

fn extract_include_path(trimmed_line: &str) -> Option<&str> {
    let rest = trimmed_line.strip_prefix("include")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let q_start = rest.find('"')? + 1;
    let after = &rest[q_start..];
    let q_end = after.find('"')?;
    let inc = after[..q_end].trim();
    (!inc.is_empty()).then_some(inc)
}

fn collect_from_kdl_file(
    path: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    out: &mut Vec<DiscoveredBind>,
) {
    if depth > MAX_INCLUDE_DEPTH {
        return;
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
        return;
    }
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_KDL_FILE_BYTES {
        return;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return;
    };
    let is_evoker_file = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains("evoker") || n.contains("niri-binds"));
    let source = if is_evoker_file { "Evoker" } else { "Niri" };
    out.extend(parse_binds_from_kdl(&content, source));

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for line in content.lines() {
        let trimmed = strip_line_comment(line).trim();
        if trimmed.starts_with("/-") {
            continue;
        }
        if let Some(inc) = extract_include_path(trimmed) {
            if inc.contains("niri-system.kdl") {
                continue;
            }
            let target = parent.join(inc);
            collect_from_kdl_file(&target, depth + 1, visited, out);
        }
    }
}

/// Strips `/* ... */` block comments outside quoted strings, preserving UTF-8 boundaries.
fn strip_block_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_str = false;
    let mut escape = false;
    let mut block_depth = 0_u32;

    while let Some(ch) = chars.next() {
        if block_depth > 0 {
            if ch == '/' && chars.peek() == Some(&'*') {
                chars.next();
                block_depth = block_depth.saturating_add(1);
            } else if ch == '*' && chars.peek() == Some(&'/') {
                chars.next();
                block_depth -= 1;
            } else if ch == '\n' {
                out.push('\n');
            }
            continue;
        }
        if in_str {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            block_depth = 1;
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses every entry inside every `binds { ... }` block of a KDL document.
#[must_use]
pub fn parse_binds_from_kdl(kdl: &str, source: &'static str) -> Vec<DiscoveredBind> {
    let no_blocks = strip_block_comments(kdl);
    let mut cleaned = String::with_capacity(no_blocks.len());
    for line in no_blocks.lines() {
        cleaned.push_str(strip_line_comment(line));
        cleaned.push('\n');
    }

    let mut out = Vec::new();
    let bytes = cleaned.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if let Some(pos) = find_binds_block(&cleaned[i..]) {
            let block_open = i + pos;
            if let Some(block_close) = find_matching_brace(&cleaned, block_open) {
                let inner = &cleaned[block_open + 1..block_close];
                parse_binds_inner(inner, source, &mut out);
                i = block_close + 1;
                continue;
            }
            // Malformed/unclosed `binds {` block: still salvage valid entries before the error.
            if block_open + 1 < cleaned.len() {
                parse_binds_inner(&cleaned[block_open + 1..], source, &mut out);
            }
        }
        break;
    }
    out
}

fn find_binds_block(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(idx) = s[offset..].find("binds") {
        let abs = offset + idx;
        let before_ok = abs == 0
            || s.as_bytes()[abs - 1].is_ascii_whitespace()
            || s.as_bytes()[abs - 1] == b'}';
        let after = &s[abs + 5..];
        let trimmed = after.trim_start();
        if before_ok && trimmed.starts_with('{') {
            let brace_delta = after.len() - trimmed.len();
            return Some(abs + 5 + brace_delta);
        }
        offset = abs + 5;
    }
    None
}

fn find_matching_brace(s: &str, open_idx: usize) -> Option<usize> {
    let mut depth = 0_i32;
    let mut in_str = false;
    let mut escape = false;
    for (rel, ch) in s[open_idx..].char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open_idx + rel);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_binds_inner(inner: &str, source: &'static str, out: &mut Vec<DiscoveredBind>) {
    let mut i = 0;
    let len = inner.len();
    while i < len {
        let rest = &inner[i..];
        let ws = rest.len() - rest.trim_start().len();
        i += ws;
        if i >= len {
            break;
        }
        // Find opening `{` of this bind entry (outside quotes)
        let Some(open_rel) = find_next_unquoted(&inner[i..], '{') else {
            break;
        };
        let open_idx = i + open_rel;
        let Some(close_idx) = find_matching_brace(inner, open_idx) else {
            break;
        };
        let header = inner[i..open_idx].trim();
        let body = inner[open_idx + 1..close_idx].trim();
        i = close_idx + 1;

        if header.starts_with("/-") {
            continue;
        }
        let Some(key) = header.split_whitespace().next() else {
            continue;
        };
        let action = body
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .trim_end_matches(';')
            .trim()
            .to_owned();
        if action.is_empty() {
            continue;
        }
        let label = extract_overlay_title(header).unwrap_or_else(|| humanize_action(&action));
        out.push(DiscoveredBind {
            key: key.to_owned(),
            label,
            action,
            source,
        });
    }
}

fn find_next_unquoted(s: &str, needle: char) -> Option<usize> {
    let mut in_str = false;
    let mut escape = false;
    for (idx, ch) in s.char_indices() {
        if in_str {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == needle {
            return Some(idx);
        }
    }
    None
}

fn strip_line_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escape = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn extract_overlay_title(header: &str) -> Option<String> {
    let needle = "hotkey-overlay-title=\"";
    let start = header.find(needle)? + needle.len();
    let rest = &header[start..];
    let mut out = String::new();
    let mut escape = false;
    for ch in rest.chars() {
        if escape {
            out.push(ch);
            escape = false;
        } else if ch == '\\' {
            escape = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn humanize_action(action: &str) -> String {
    match action {
        "show-hotkey-overlay" => "Ayuda de atajos".to_owned(),
        "toggle-overview" => "Vista general (Overview)".to_owned(),
        "close-window" => "Cerrar ventana".to_owned(),
        "focus-column-left" => "Foco izquierda".to_owned(),
        "focus-column-right" => "Foco derecha".to_owned(),
        "focus-window-up" => "Foco arriba".to_owned(),
        "focus-window-down" => "Foco abajo".to_owned(),
        "move-column-left" => "Mover columna izq.".to_owned(),
        "move-column-right" => "Mover columna der.".to_owned(),
        "move-window-up" => "Mover ventana arriba".to_owned(),
        "move-window-down" => "Mover ventana abajo".to_owned(),
        "focus-column-first" => "Primera columna".to_owned(),
        "focus-column-last" => "Última columna".to_owned(),
        "move-column-to-first" => "Mover al inicio".to_owned(),
        "move-column-to-last" => "Mover al final".to_owned(),
        "focus-monitor-left" => "Monitor izquierda".to_owned(),
        "focus-monitor-right" => "Monitor derecha".to_owned(),
        "focus-monitor-up" => "Monitor arriba".to_owned(),
        "focus-monitor-down" => "Monitor abajo".to_owned(),
        "move-column-to-monitor-left" => "Enviar a monitor izq.".to_owned(),
        "move-column-to-monitor-right" => "Enviar a monitor der.".to_owned(),
        "focus-workspace-up" => "Espacio arriba".to_owned(),
        "focus-workspace-down" => "Espacio abajo".to_owned(),
        "move-column-to-workspace-up" => "Mover a espacio arriba".to_owned(),
        "move-column-to-workspace-down" => "Mover a espacio abajo".to_owned(),
        "consume-or-expel-window-left" => "Agrupar/expulsar izq.".to_owned(),
        "consume-or-expel-window-right" => "Agrupar/expulsar der.".to_owned(),
        "toggle-column-tabbed-display" => "Pestañas de columna".to_owned(),
        "switch-preset-column-width" => "Ancho predefinido".to_owned(),
        "maximize-column" => "Maximizar columna".to_owned(),
        "fullscreen-window" => "Pantalla completa".to_owned(),
        "expand-column-to-available-width" => "Expandir columna".to_owned(),
        "center-column" => "Centrar columna".to_owned(),
        "toggle-window-floating" => "Ventana flotante".to_owned(),
        "switch-focus-between-floating-and-tiling" => "Cambiar flotante/mosaico".to_owned(),
        "quit" => "Salir de Niri".to_owned(),
        other => {
            if let Some(n) = other.strip_prefix("focus-workspace ") {
                format!("Ir al espacio {n}")
            } else if let Some(n) = other.strip_prefix("move-column-to-workspace ") {
                format!("Mover al espacio {n}")
            } else if let Some(d) = other.strip_prefix("set-column-width ") {
                format!("Ancho columna {}", d.trim_matches('"'))
            } else if let Some(d) = other.strip_prefix("set-window-height ") {
                format!("Alto ventana {}", d.trim_matches('"'))
            } else if other.starts_with("spawn ") {
                let first = other
                    .trim_start_matches("spawn ")
                    .split_whitespace()
                    .next()
                    .unwrap_or("app")
                    .trim_matches('"');
                format!("Ejecutar {first}")
            } else {
                other.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_multiline_niri_binds_with_titles() {
        let sample = r#"
// comment binds { fake { close-window; } }
binds {
    Mod+Q repeat=false { close-window; }
    Mod+Shift+B hotkey-overlay-title="Abrir navegador" {
        spawn "flatpak" "run" "com.brave.Origin";
    }
    Mod+1 { focus-workspace 1; }
}
"#;
        let binds = parse_binds_from_kdl(sample, "Niri");
        assert_eq!(binds.len(), 3);
        assert_eq!(binds[0].key, "Mod+Q");
        assert_eq!(binds[0].label, "Cerrar ventana");
        assert_eq!(binds[1].key, "Mod+Shift+B");
        assert_eq!(binds[1].label, "Abrir navegador");
        assert!(binds[1].action.contains("com.brave.Origin"));
        assert_eq!(binds[2].label, "Ir al espacio 1");
    }

    #[test]
    fn formats_plain_commands_and_niri_actions() {
        assert_eq!(format_niri_bind_kdl_action("close-window"), "close-window;");
        assert_eq!(
            format_niri_bind_kdl_action("focus-workspace 3"),
            "focus-workspace 3;"
        );
        assert_eq!(
            format_niri_bind_kdl_action("firefox --private-window"),
            "spawn \"firefox\" \"--private-window\";"
        );
        assert_eq!(
            format_niri_bind_kdl_action("wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+ && echo ok"),
            "spawn \"sh\" \"-c\" \"wpctl set-volume @DEFAULT_AUDIO_SINK@ 5%+ && echo ok\";"
        );
    }
}
