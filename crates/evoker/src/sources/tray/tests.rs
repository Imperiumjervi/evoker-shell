use std::collections::HashMap;

use zbus::{OwnedVariant, Variant};

use super::{
    RawMenuNode, TRAY_ICON_SIZE, TRAY_MAX_VISIBLE, ToggleKind, TrayIconCache, TrayItem, TrayState,
    TrayStatus, argb32_to_mask, clean_menu_label, fallback_badge, flatten_dbusmenu,
    parse_sni_service, pixmaps_to_mask,
};

fn dummy_item(idx: usize, status: TrayStatus) -> TrayItem {
    TrayItem {
        key: format!(":1.{idx}/StatusNotifierItem"),
        bus_name: format!(":1.{idx}"),
        object_path: "/StatusNotifierItem".to_owned(),
        id: format!("app-{idx}"),
        title: format!("App {idx}"),
        badge: format!("A{idx}"),
        status,
        icon: None,
        menu_path: Some("/MenuBar".to_owned()),
        item_is_menu: false,
    }
}

#[test]
fn fallback_badge_produces_two_letter_uppercase_codes() {
    assert_eq!(fallback_badge("obs", "OBS Studio"), "OB");
    assert_eq!(fallback_badge("steam", "Steam"), "ST");
    assert_eq!(fallback_badge("keepassxc", "KeePassXC"), "KP");
    assert_eq!(fallback_badge("syncthing", "Syncthing"), "SY");
    assert_eq!(fallback_badge("org.obsproject.Studio", ""), "ST");
    assert_eq!(fallback_badge("", "   "), "??");
    assert_eq!(fallback_badge("x", ""), "X");
}

#[test]
fn parse_sni_service_handles_all_three_registration_conventions() {
    assert_eq!(
        parse_sni_service("/org/ayatana/NotificationItem/obs", Some(":1.42")),
        Some((
            ":1.42".to_owned(),
            "/org/ayatana/NotificationItem/obs".to_owned()
        ))
    );
    assert_eq!(
        parse_sni_service(":1.55", None),
        Some((":1.55".to_owned(), "/StatusNotifierItem".to_owned()))
    );
    assert_eq!(
        parse_sni_service(":1.77/MenuItem", None),
        Some((":1.77".to_owned(), "/MenuItem".to_owned()))
    );
    assert_eq!(parse_sni_service("/StatusNotifierItem", None), None);
    assert_eq!(parse_sni_service("   ", Some(":1.42")), None);
}

#[test]
fn argb32_pixmap_converts_to_16x16_monochrome_mask_and_rejects_malformed() {
    // 32x32 ARGB32 with top-left quadrant opaque white and the rest transparent.
    let (w, h) = (32usize, 32usize);
    let mut bytes = vec![0u8; w * h * 4];
    for y in 0..16 {
        for x in 0..16 {
            let off = (y * w + x) * 4;
            bytes[off] = 0xFF; // A
            bytes[off + 1] = 0xFF; // R
            bytes[off + 2] = 0xFF; // G
            bytes[off + 3] = 0xFF; // B
        }
    }
    let mask = argb32_to_mask(w, h, &bytes).expect("valid 32x32 ARGB32 mask");
    assert_eq!(mask.alpha.len(), TRAY_ICON_SIZE * TRAY_ICON_SIZE);
    assert_eq!(mask.alpha_at(0, 0), 0xFF);
    assert_eq!(mask.alpha_at(7, 7), 0xFF);
    assert_eq!(mask.alpha_at(8, 8), 0x00);
    assert_eq!(mask.alpha_at(15, 15), 0x00);

    // Malformed inputs return None without panicking.
    assert_eq!(argb32_to_mask(0, 16, &[]), None);
    assert_eq!(argb32_to_mask(16, 16, &[0u8; 10]), None);
    assert_eq!(
        pixmaps_to_mask(&[(-4, 16, vec![0; 64]), (16, 16, vec![0; 16 * 16 * 4])]),
        None
    );
}

#[test]
fn icon_cache_is_strictly_bounded() {
    let mut cache = TrayIconCache::new(3);
    let mask = super::IconMask { alpha: [0xFF; 256] };
    cache.insert("a".to_owned(), Some(mask));
    cache.insert("b".to_owned(), Some(mask));
    cache.insert("c".to_owned(), None);
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.get("a"), Some(Some(mask)));
    assert_eq!(cache.get("c"), Some(None));

    // Inserting a 4th key evicts the oldest ("a").
    cache.insert("d".to_owned(), Some(mask));
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.get("a"), None);
    assert_eq!(cache.get("b"), Some(Some(mask)));
    assert_eq!(cache.get("d"), Some(Some(mask)));
}

fn node(
    id: i32,
    label: Option<&str>,
    enabled: Option<bool>,
    visible: Option<bool>,
    kind: Option<&str>,
    toggle: Option<(&str, i32)>,
    children: Vec<RawMenuNode>,
) -> RawMenuNode {
    let mut props: HashMap<String, OwnedVariant> = HashMap::new();
    if let Some(l) = label
        && let Ok(v) = OwnedVariant::try_from(Variant::from(l))
    {
        props.insert("label".to_owned(), v);
    }
    if let Some(e) = enabled {
        props.insert("enabled".to_owned(), OwnedVariant::from(e));
    }
    if let Some(v) = visible {
        props.insert("visible".to_owned(), OwnedVariant::from(v));
    }
    if let Some(k) = kind
        && let Ok(v) = OwnedVariant::try_from(Variant::from(k))
    {
        props.insert("type".to_owned(), v);
    }
    if let Some((tt, ts)) = toggle
        && let Ok(v) = OwnedVariant::try_from(Variant::from(tt))
    {
        props.insert("toggle-type".to_owned(), v);
        props.insert("toggle-state".to_owned(), OwnedVariant::from(ts));
    }
    RawMenuNode {
        id,
        properties: props,
        children,
    }
}

#[test]
fn flatten_dbusmenu_filters_hidden_and_collapses_separators() {
    let root = node(
        0,
        None,
        None,
        None,
        None,
        None,
        vec![
            // Leading separator must be dropped.
            node(1, None, None, None, Some("separator"), None, vec![]),
            node(
                2,
                Some("_Show Window"),
                Some(true),
                Some(true),
                None,
                None,
                vec![],
            ),
            // Hidden item (and its child) must be skipped.
            node(
                3,
                Some("Hidden"),
                Some(true),
                Some(false),
                None,
                None,
                vec![node(
                    4,
                    Some("Hidden Child"),
                    None,
                    None,
                    None,
                    None,
                    vec![],
                )],
            ),
            // Duplicate separators collapse to one.
            node(5, None, None, None, Some("separator"), None, vec![]),
            node(6, None, None, None, Some("separator"), None, vec![]),
            node(
                7,
                Some("Auto__Start"),
                Some(true),
                None,
                None,
                Some(("checkmark", 1)),
                vec![],
            ),
            node(
                8,
                Some("Disabled Action"),
                Some(false),
                None,
                None,
                None,
                vec![],
            ),
            // Trailing separator must be dropped.
            node(9, None, None, None, Some("separator"), None, vec![]),
        ],
    );

    let flat = flatten_dbusmenu(&root);
    assert_eq!(flat.len(), 4);
    assert_eq!(flat[0].label, "Show Window");
    assert!(flat[0].is_selectable());
    assert!(flat[1].is_separator);
    assert!(!flat[1].is_selectable());
    assert_eq!(flat[2].label, "Auto_Start");
    assert_eq!(flat[2].toggle_kind, Some(ToggleKind::Checkmark));
    assert_eq!(flat[2].toggle_state, Some(true));
    assert_eq!(flat[3].label, "Disabled Action");
    assert!(!flat[3].enabled);
    assert!(!flat[3].is_selectable());
    assert_eq!(clean_menu_label("_File  __Test\n"), "File _Test");
}

#[test]
fn tray_state_visible_limit_hidden_count_and_needs_attention() {
    let mut state = TrayState::default();
    assert!(state.is_empty());
    assert_eq!(state.hidden_count(), 0);

    for i in 0..(TRAY_MAX_VISIBLE + 2) {
        let status = if i == 1 {
            TrayStatus::NeedsAttention
        } else {
            TrayStatus::Active
        };
        assert!(state.upsert(dummy_item(i, status)));
    }
    assert_eq!(state.visible_items().len(), TRAY_MAX_VISIBLE);
    assert_eq!(state.hidden_items().len(), 2);
    assert_eq!(state.hidden_count(), 2);
    assert!(state.visible_items()[1].status.needs_attention());
    assert!(!state.visible_items()[0].status.needs_attention());

    // Removing an item updates counts cleanly.
    assert!(state.remove(":1.0/StatusNotifierItem"));
    assert_eq!(state.hidden_count(), 1);
}
