use std::time::{Duration, Instant};

use evoker_core::i18n::ResolvedLang;
use evoker_core::palette::Palette;

use super::{
    MAX_QUEUED_NOTIFICATIONS, MAX_VISIBLE_NOTIFICATIONS, NOTIF_WIDTH, NotificationHitTarget,
    NotificationStack, NotificationStyle, NotificationStyleKind, wrap_body_lines,
};
use crate::sources::notifications::{
    CloseReason, IncomingNotification, NotificationAction, NotificationUrgency,
};

fn sample_notif(
    id: u32,
    urgency: NotificationUrgency,
    actions: Vec<(&str, &str)>,
) -> IncomingNotification {
    let timeout = if urgency == NotificationUrgency::Critical {
        None
    } else {
        Some(Duration::from_millis(5_000))
    };
    IncomingNotification {
        id,
        app_name: "notify-send".to_owned(),
        summary: format!("Title {id}"),
        body: format!("Body for notification {id}"),
        actions: actions
            .into_iter()
            .map(|(k, l)| NotificationAction {
                key: k.to_owned(),
                label: l.to_owned(),
            })
            .collect(),
        urgency,
        timeout,
    }
}

#[test]
fn stack_bounds_visible_count_promotes_queue_and_evicts_on_overflow() {
    let t0 = Instant::now();
    let mut stack = NotificationStack::new();

    for id in 1..=(MAX_VISIBLE_NOTIFICATIONS as u32 + 2) {
        let evicted = stack.push_or_replace(
            sample_notif(id, NotificationUrgency::Normal, Vec::new()),
            t0,
        );
        assert!(evicted.is_empty());
    }

    assert_eq!(stack.visible().len(), MAX_VISIBLE_NOTIFICATIONS);
    assert_eq!(stack.queued_len(), 2);

    // Removing a visible toast promotes the oldest queued item and starts its timer.
    let t1 = t0 + Duration::from_secs(2);
    assert!(stack.remove_by_id(1, t1));
    assert_eq!(stack.visible().len(), MAX_VISIBLE_NOTIFICATIONS);
    assert_eq!(stack.queued_len(), 1);
    let promoted = stack.visible().last();
    assert_eq!(promoted.map(|t| t.id), Some(5));
    assert_eq!(
        promoted.and_then(|t| t.expires_at),
        Some(t1 + Duration::from_millis(5_000))
    );

    // Overflowing the bounded queue evicts the oldest queued item cleanly.
    let mut evicted_total = Vec::new();
    for id in 100..=(100 + MAX_QUEUED_NOTIFICATIONS as u32 + 5) {
        evicted_total.extend(stack.push_or_replace(
            sample_notif(id, NotificationUrgency::Normal, Vec::new()),
            t1,
        ));
    }
    assert!(!evicted_total.is_empty());
    assert_eq!(stack.queued_len(), MAX_QUEUED_NOTIFICATIONS);
    assert!(
        evicted_total
            .iter()
            .all(|(_, r)| *r == CloseReason::ClosedByCall)
    );
}

#[test]
fn replaces_id_updates_existing_visible_or_queued_notification_in_place() {
    let t0 = Instant::now();
    let mut stack = NotificationStack::new();
    stack.push_or_replace(
        sample_notif(42, NotificationUrgency::Normal, Vec::new()),
        t0,
    );
    assert_eq!(stack.visible().len(), 1);
    assert_eq!(stack.visible()[0].summary, "Title 42");

    let t1 = t0 + Duration::from_secs(3);
    let mut updated = sample_notif(42, NotificationUrgency::Critical, vec![("open", "Abrir")]);
    updated.summary = "Updated 42".to_owned();
    stack.push_or_replace(updated, t1);

    assert_eq!(stack.visible().len(), 1);
    assert_eq!(stack.visible()[0].summary, "Updated 42");
    assert_eq!(stack.visible()[0].urgency, NotificationUrgency::Critical);
    assert_eq!(stack.visible()[0].expires_at, None);
    assert_eq!(
        stack.visible()[0].style_kind(),
        NotificationStyleKind::Urgent
    );
    assert_eq!(stack.action_key(42, 0), Some("open"));
}

#[test]
fn critical_notifications_do_not_expire_while_normal_ones_do() {
    let t0 = Instant::now();
    let mut stack = NotificationStack::new();
    stack.push_or_replace(sample_notif(1, NotificationUrgency::Normal, Vec::new()), t0);
    stack.push_or_replace(
        sample_notif(2, NotificationUrgency::Critical, Vec::new()),
        t0,
    );

    assert_eq!(stack.next_expiry(), Some(t0 + Duration::from_millis(5_000)));
    assert!(
        stack
            .drain_expired(t0 + Duration::from_millis(4_999))
            .is_empty()
    );

    let expired = stack.drain_expired(t0 + Duration::from_millis(5_000));
    assert_eq!(expired, vec![1]);
    assert_eq!(stack.visible().len(), 1);
    assert_eq!(stack.visible()[0].id, 2);
    assert_eq!(stack.next_expiry(), None);

    let cleared = stack.clear_all();
    assert_eq!(cleared, vec![2]);
    assert!(stack.is_empty());
    assert_eq!(stack.logical_size(), (0, 0));
}

#[test]
fn styles_distinguish_normal_action_and_urgent_variants() {
    let palette = Palette::default_fixed();
    let normal = NotificationStyle::for_kind(NotificationStyleKind::Normal, &palette);
    let action = NotificationStyle::for_kind(NotificationStyleKind::Action, &palette);
    let urgent = NotificationStyle::for_kind(NotificationStyleKind::Urgent, &palette);

    assert_eq!(normal.accent, palette.accent1);
    assert_eq!(action.accent, palette.accent2);
    assert_ne!(urgent.border, palette.border);
    assert_eq!(urgent.border, urgent.accent);

    assert_eq!(
        NotificationStyleKind::Normal.header_label(ResolvedLang::Es),
        "NOTIF · NORMAL"
    );
    assert_eq!(
        NotificationStyleKind::Action.header_label(ResolvedLang::Es),
        "NOTIF · ACCIÓN"
    );
    assert_eq!(
        NotificationStyleKind::Urgent.header_label(ResolvedLang::Es),
        "NOTIF · URGENTE"
    );
    assert_eq!(
        NotificationStyleKind::Normal.header_label(ResolvedLang::En),
        "NOTIF · NORMAL"
    );
    assert_eq!(
        NotificationStyleKind::Action.header_label(ResolvedLang::En),
        "NOTIF · ACTION"
    );
    assert_eq!(
        NotificationStyleKind::Urgent.header_label(ResolvedLang::En),
        "NOTIF · URGENT"
    );
}

#[test]
fn logical_size_and_body_wrapping_are_bounded_and_clean() {
    let t0 = Instant::now();
    let mut stack = NotificationStack::new();
    stack.push_or_replace(
        sample_notif(1, NotificationUrgency::Normal, vec![("ok", "Aceptar")]),
        t0,
    );
    let (w, h1) = stack.logical_size();
    assert_eq!(w, NOTIF_WIDTH);
    assert!(h1 >= 80);

    stack.set_hovered(Some(NotificationHitTarget::Action {
        id: 1,
        action_idx: 0,
    }));
    assert!(stack.remove_by_id(1, t0));
    assert_eq!(stack.hovered(), None);

    let lines = wrap_body_lines(
        "Uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince",
        20,
        2,
    );
    assert_eq!(lines.len(), 2);
    assert!(lines[1].ends_with('…'));
}

#[test]
fn close_button_sits_below_secondary_title_band_without_overlap() {
    use evoker_core::config::TuiConfig;

    use super::draw_notifications;
    use crate::render::{Pixmap, TextEngine};
    use crate::wayland::output::ScaleFactor;

    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let palette = Palette::default_fixed();
    let scale = ScaleFactor::from_integer(1);
    let tui = TuiConfig::default();

    let mut incoming = sample_notif(
        7,
        NotificationUrgency::Critical,
        vec![("open", "Abrir"), ("dismiss", "Cerrar")],
    );
    incoming.app_name = "Brave".to_owned();
    incoming.summary = "Nueva alerta urgente con texto largo para probar recorte".to_owned();

    let mut stack = NotificationStack::new();
    stack.push_or_replace(incoming, Instant::now());
    let (w, h) = stack.logical_size();
    let mut pixmap = Pixmap::new(w, h).expect("alloc notif pixmap");

    let layout = draw_notifications(
        &mut pixmap,
        &mut engine,
        &stack,
        &palette,
        scale,
        &tui,
        ResolvedLang::En,
    );
    let title_band_h = i32::try_from(engine.shape_line("Ag").height_px.max(12) + 2).unwrap_or(16);

    let (close_rect, close_id) = layout
        .closes
        .iter()
        .copied()
        .find(|(_, id)| *id == 7)
        .expect("close_rect recorded");
    assert_eq!(close_id, 7);
    assert!(
        close_rect.y > title_band_h,
        "close_rect.y ({}) must sit strictly below top title band ({title_band_h}) so [ × ] never overlaps secondary title",
        close_rect.y
    );
    assert_eq!(
        layout.hit_test(close_rect.x + 2, close_rect.y + 2),
        Some(NotificationHitTarget::Close { id: 7 })
    );

    // Action buttons must remain inside the card height without clipping.
    assert_eq!(layout.actions.len(), 2);
    for &(act_rect, _, _) in &layout.actions {
        assert!(
            act_rect.y + i32::try_from(act_rect.h).unwrap_or(0) <= i32::try_from(h).unwrap_or(0),
            "action button bottom must fit within card height {h}"
        );
    }
}

#[test]
fn notif_history_scroll_keeps_selected_inside_visible_window() {
    use super::history::NotifHistoryPopupState;

    let mut state = NotifHistoryPopupState::default();
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll, 0);

    // Scroll down past the initial visible page (7 rows) in a 15-item history.
    assert!(state.scroll_by(5, 15));
    assert_eq!(state.scroll, 5);
    assert!(
        state.selected >= state.scroll && state.selected < state.scroll + 7,
        "selected ({}) must stay inside visible window [{}..{})",
        state.selected,
        state.scroll,
        state.scroll + 7
    );

    // Subsequent clamp (e.g. on dismiss or new notification) must not snap scroll back to 0.
    state.clamp(15);
    assert_eq!(state.scroll, 5);
}
