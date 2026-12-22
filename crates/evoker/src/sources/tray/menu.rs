//! `com.canonical.dbusmenu` parsing, flattening, and text sanitization.

use super::*;

/// Flattens a `com.canonical.dbusmenu` root node into a bounded list of popup entries.
///
/// Filters out invisible nodes (`visible == false`), preserves disabled entries and separators,
/// strips mnemonic underscores from labels, and collapses redundant separators.
#[must_use]
pub fn flatten_dbusmenu(root: &RawMenuNode) -> Vec<TrayMenuEntry> {
    let mut out = Vec::new();
    for child in &root.children {
        flatten_node(child, 0, &mut out);
        if out.len() >= DBUSMENU_MAX_ENTRIES {
            break;
        }
    }
    trim_redundant_separators(&mut out);
    out
}

fn flatten_node(node: &RawMenuNode, depth: u8, out: &mut Vec<TrayMenuEntry>) {
    if out.len() >= DBUSMENU_MAX_ENTRIES || depth > DBUSMENU_MAX_DEPTH {
        return;
    }
    let visible = prop_bool(&node.properties, "visible").unwrap_or(true);
    if !visible {
        return;
    }
    let is_separator = prop_str(&node.properties, "type").is_some_and(|t| t == "separator");
    let enabled = prop_bool(&node.properties, "enabled").unwrap_or(true);
    let raw_label = prop_str(&node.properties, "label").unwrap_or_default();
    let label = clean_menu_label(raw_label);

    let toggle_kind = match prop_str(&node.properties, "toggle-type") {
        Some("checkmark") => Some(ToggleKind::Checkmark),
        Some("radio") => Some(ToggleKind::Radio),
        _ => None,
    };
    let toggle_state = match prop_i32(&node.properties, "toggle-state") {
        Some(1) => Some(true),
        Some(0) => Some(false),
        _ => None,
    };

    if is_separator || !label.is_empty() {
        out.push(TrayMenuEntry {
            id: node.id,
            label,
            enabled: enabled && !is_separator,
            is_separator,
            toggle_kind,
            toggle_state,
            depth,
        });
    }

    if !is_separator && depth < DBUSMENU_MAX_DEPTH {
        for child in &node.children {
            flatten_node(child, depth + 1, out);
            if out.len() >= DBUSMENU_MAX_ENTRIES {
                break;
            }
        }
    }
}

fn trim_redundant_separators(entries: &mut Vec<TrayMenuEntry>) {
    let mut cleaned: Vec<TrayMenuEntry> = Vec::with_capacity(entries.len());
    for entry in entries.drain(..) {
        if entry.is_separator
            && (cleaned.is_empty() || cleaned.last().is_some_and(|prev| prev.is_separator))
        {
            continue;
        }
        cleaned.push(entry);
    }
    while cleaned.last().is_some_and(|last| last.is_separator) {
        cleaned.pop();
    }
    *entries = cleaned;
}

/// Strips DBusMenu mnemonic underscores (`"_Quit"` -> `"Quit"`, `"A__B"` -> `"A_B"`),
/// collapses whitespace/control chars, and caps length to [`MAX_LABEL_CHARS`].
#[must_use]
pub fn clean_menu_label(raw: &str) -> String {
    let mut unescaped = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '_' {
            if chars.peek() == Some(&'_') {
                let _ = chars.next();
                unescaped.push('_');
            }
            continue;
        }
        if ch.is_control() {
            unescaped.push(' ');
        } else {
            unescaped.push(ch);
        }
    }
    let collapsed: String = unescaped.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, MAX_LABEL_CHARS)
}

/// Sanitizes an arbitrary SNI title/id string for safe single-line TUI display.
#[must_use]
pub fn sanitize_tray_text(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&collapsed, MAX_LABEL_CHARS)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_owned();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(take).collect();
    out.push('…');
    out
}

fn prop_bool(props: &HashMap<String, OwnedVariant>, key: &str) -> Option<bool> {
    let val = props.get(key)?;
    bool::try_from(val).ok()
}

fn prop_i32(props: &HashMap<String, OwnedVariant>, key: &str) -> Option<i32> {
    let val = props.get(key)?;
    i32::try_from(val).ok()
}

fn prop_str<'a>(props: &'a HashMap<String, OwnedVariant>, key: &str) -> Option<&'a str> {
    let val = props.get(key)?;
    <&str>::try_from(val).ok()
}

/// Decodes a `zbus` `OwnedVariant` representing a DBusMenu layout tuple `(i, a{sv}, av)` into
/// a [`RawMenuNode`], with strict depth guarding so malformed D-Bus payloads never panic.
#[must_use]
pub fn parse_raw_menu_value(value: OwnedVariant, depth: u8) -> Option<RawMenuNode> {
    if depth > DBUSMENU_MAX_DEPTH + 1 {
        return None;
    }
    let (id, properties, raw_children): (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>) =
        value.try_into().ok()?;
    let mut children = Vec::new();
    for child_val in raw_children {
        if let Some(child) = parse_raw_menu_value(child_val, depth + 1) {
            children.push(child);
        }
    }
    Some(RawMenuNode {
        id,
        properties,
        children,
    })
}
