//! D-Bus `org.freedesktop.Notifications` server (Desktop Notifications Spec v1.2).
//!
//! Exposes `Notify`, `CloseNotification`, `GetCapabilities`, `GetServerInformation` and
//! the `NotificationClosed` / `ActionInvoked` signals on the shared session bus.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use calloop::channel::Sender;
use zbus::Variant;
use zbus::interface;
use zbus::object_server::SignalEmitter;

use super::session_bus::SessionBusEvent;

/// Well-known D-Bus bus name for the freedesktop notifications daemon.
pub const NOTIFICATIONS_BUS_NAME: &str = "org.freedesktop.Notifications";

/// Object path for the freedesktop notifications server.
pub const NOTIFICATIONS_OBJECT_PATH: &str = "/org/freedesktop/Notifications";

/// Default timeout for low-urgency notifications when the caller passes `-1` or `0`.
pub const DEFAULT_LOW_TIMEOUT: Duration = Duration::from_millis(4_000);

/// Default timeout for normal-urgency notifications without actions.
pub const DEFAULT_NORMAL_TIMEOUT: Duration = Duration::from_millis(5_000);

/// Default timeout for normal-urgency notifications that include action buttons.
pub const DEFAULT_ACTION_TIMEOUT: Duration = Duration::from_millis(8_000);

/// Minimum client-requested timeout accepted for non-critical notifications.
pub const MIN_CLIENT_TIMEOUT: Duration = Duration::from_millis(1_000);

/// Maximum client-requested timeout accepted for non-critical notifications.
pub const MAX_CLIENT_TIMEOUT: Duration = Duration::from_millis(30_000);

/// Maximum number of action buttons kept per notification.
pub const MAX_NOTIFICATION_ACTIONS: usize = 4;

/// Maximum Unicode scalar characters retained for summary/app_name fields.
const MAX_SUMMARY_CHARS: usize = 160;

/// Maximum Unicode scalar characters retained for body text.
const MAX_BODY_CHARS: usize = 400;

/// Maximum Unicode scalar characters retained for an action button label.
const MAX_ACTION_LABEL_CHARS: usize = 32;

/// Notification urgency level per freedesktop Notifications specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotificationUrgency {
    Low = 0,
    #[default]
    Normal = 1,
    Critical = 2,
}

impl NotificationUrgency {
    /// Parses a numeric urgency byte (`0` = low, `1` = normal, `2` = critical).
    #[must_use]
    pub const fn from_u8(value: u8) -> Self {
        match value {
            0 => Self::Low,
            2 => Self::Critical,
            _ => Self::Normal,
        }
    }
}

/// Standardized reason codes for the `NotificationClosed(id, reason)` D-Bus signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CloseReason {
    /// The notification expired automatically.
    Expired = 1,
    /// The notification was dismissed by the user (click or action).
    DismissedByUser = 2,
    /// The notification was closed via `CloseNotification` or IPC `notifications clear`.
    ClosedByCall = 3,
}

impl CloseReason {
    #[must_use]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }
}

/// Interactive action button `(key, label)` attached to a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    pub key: String,
    pub label: String,
}

/// Normalized notification payload delivered from the D-Bus thread into `calloop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingNotification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<NotificationAction>,
    pub urgency: NotificationUrgency,
    /// `None` means no automatic expiration (always `None` for [`NotificationUrgency::Critical`]).
    pub timeout: Option<Duration>,
}

/// Events emitted by the `org.freedesktop.Notifications` server into `calloop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationEvent {
    Notify(IncomingNotification),
    CloseRequested { id: u32 },
}

/// Commands sent from `calloop` back to the session bus thread to emit D-Bus signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationCommand {
    EmitClosed { id: u32, reason: CloseReason },
    EmitActionInvoked { id: u32, action_key: String },
}

/// `zbus` object server implementation of `org.freedesktop.Notifications`.
pub struct NotificationsServer {
    tx: Sender<SessionBusEvent>,
    next_id: AtomicU32,
}

impl NotificationsServer {
    /// Creates a new server forwarding incoming notifications to `tx`.
    #[must_use]
    pub const fn new(tx: Sender<SessionBusEvent>) -> Self {
        Self {
            tx,
            next_id: AtomicU32::new(1),
        }
    }

    fn allocate_id(&self, replaces_id: u32) -> u32 {
        if replaces_id != 0 {
            return replaces_id;
        }
        loop {
            let current = self.next_id.fetch_add(1, Ordering::Relaxed);
            if current != 0 {
                return current;
            }
        }
    }
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationsServer {
    #[allow(clippy::too_many_arguments)]
    #[zbus(name = "Notify")]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        _app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, Variant<'_>>,
        expire_timeout: i32,
    ) -> u32 {
        let id = self.allocate_id(replaces_id);
        let urgency = extract_urgency(&hints);
        let parsed_actions = parse_actions(&actions);
        let timeout = resolve_timeout(urgency, expire_timeout, !parsed_actions.is_empty());

        let clean_app = sanitize_text(app_name, MAX_SUMMARY_CHARS);
        let clean_summary = sanitize_text(summary, MAX_SUMMARY_CHARS);
        let clean_body = sanitize_text(body, MAX_BODY_CHARS);

        let display_summary = if clean_summary.is_empty() {
            if clean_app.is_empty() {
                "Notificación".to_owned()
            } else {
                clean_app.clone()
            }
        } else {
            clean_summary
        };

        let incoming = IncomingNotification {
            id,
            app_name: clean_app,
            summary: display_summary,
            body: clean_body,
            actions: parsed_actions,
            urgency,
            timeout,
        };

        let _ = self
            .tx
            .send(SessionBusEvent::Notification(NotificationEvent::Notify(
                incoming,
            )));
        id
    }

    #[zbus(name = "CloseNotification")]
    fn close_notification(&self, id: u32) {
        if id == 0 {
            return;
        }
        let _ = self.tx.send(SessionBusEvent::Notification(
            NotificationEvent::CloseRequested { id },
        ));
    }

    #[zbus(name = "GetCapabilities")]
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".to_owned(),
            "actions".to_owned(),
            "persistence".to_owned(),
        ]
    }

    #[zbus(name = "GetServerInformation")]
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "evoker".to_owned(),
            "evoker".to_owned(),
            env!("CARGO_PKG_VERSION").to_owned(),
            "1.2".to_owned(),
        )
    }

    #[zbus(signal, name = "NotificationClosed")]
    pub async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "ActionInvoked")]
    pub async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

/// Returns `true` when a notification with `urgency` should be displayed as a toast.
///
/// When Do Not Disturb (`dnd_enabled`) is active, low and normal notifications are suppressed,
/// and critical notifications are shown only if `dnd_show_critical` is `true`.
#[must_use]
pub const fn should_show_toast(
    urgency: NotificationUrgency,
    dnd_enabled: bool,
    dnd_show_critical: bool,
) -> bool {
    if !dnd_enabled {
        return true;
    }
    matches!(urgency, NotificationUrgency::Critical) && dnd_show_critical
}

/// Extracts notification urgency from D-Bus `hints["urgency"]`, accepting byte or integer variants.
#[must_use]
pub fn extract_urgency(hints: &HashMap<&str, Variant<'_>>) -> NotificationUrgency {
    let Some(val) = hints.get("urgency") else {
        return NotificationUrgency::Normal;
    };
    let raw = match val {
        Variant::U8(v) => Some(*v),
        Variant::I16(v) => u8::try_from(*v).ok(),
        Variant::U16(v) => u8::try_from(*v).ok(),
        Variant::I32(v) => u8::try_from(*v).ok(),
        Variant::U32(v) => u8::try_from(*v).ok(),
        Variant::I64(v) => u8::try_from(*v).ok(),
        Variant::U64(v) => u8::try_from(*v).ok(),
        _ => None,
    };
    raw.map_or(NotificationUrgency::Normal, NotificationUrgency::from_u8)
}

/// Parses freedesktop `(key, label)` action pairs, skipping empty entries and bounding count.
#[must_use]
pub fn parse_actions(raw: &[&str]) -> Vec<NotificationAction> {
    let mut actions = Vec::new();
    for &[raw_key, raw_label] in raw.as_chunks::<2>().0 {
        if actions.len() >= MAX_NOTIFICATION_ACTIONS {
            break;
        }
        let key = raw_key.trim();
        let label = sanitize_text(raw_label, MAX_ACTION_LABEL_CHARS);
        if key.is_empty() || label.is_empty() {
            continue;
        }
        actions.push(NotificationAction {
            key: key.to_owned(),
            label,
        });
    }
    actions
}

/// Resolves bounded auto-expiration timeout; critical notifications never auto-expire.
#[must_use]
pub fn resolve_timeout(
    urgency: NotificationUrgency,
    expire_timeout_ms: i32,
    has_actions: bool,
) -> Option<Duration> {
    if urgency == NotificationUrgency::Critical {
        return None;
    }
    if expire_timeout_ms > 0 {
        let ms = u64::try_from(expire_timeout_ms).unwrap_or(5_000);
        let clamped = Duration::from_millis(ms).clamp(MIN_CLIENT_TIMEOUT, MAX_CLIENT_TIMEOUT);
        return Some(clamped);
    }
    let default = match urgency {
        NotificationUrgency::Low => DEFAULT_LOW_TIMEOUT,
        NotificationUrgency::Normal => {
            if has_actions {
                DEFAULT_ACTION_TIMEOUT
            } else {
                DEFAULT_NORMAL_TIMEOUT
            }
        }
        NotificationUrgency::Critical => return None,
    };
    Some(default)
}

/// Strips basic Pango/HTML markup tags, decodes common XML entities, normalizes newlines/whitespace,
/// and caps total Unicode characters.
#[must_use]
pub fn sanitize_text(input: &str, max_chars: usize) -> String {
    let stripped = strip_basic_markup(input);
    let decoded = decode_xml_entities(&stripped);

    let mut out = String::with_capacity(decoded.len().min(max_chars.saturating_mul(4)));
    let mut prev_space = true;
    let mut count = 0usize;

    for ch in decoded.chars() {
        let mapped = if ch == '\n' || ch == '\r' || ch == '\t' {
            ' '
        } else if ch.is_control() {
            continue;
        } else {
            ch
        };

        if mapped.is_whitespace() {
            if !prev_space {
                if count >= max_chars {
                    break;
                }
                out.push(' ');
                count += 1;
                prev_space = true;
            }
        } else {
            if count >= max_chars {
                break;
            }
            out.push(mapped);
            count += 1;
            prev_space = false;
        }
    }

    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn strip_basic_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<'
            && let Some(&next) = chars.peek()
            && (next == '/' || next.is_ascii_alphabetic())
        {
            let mut tag_buf = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '>' {
                    closed = true;
                    break;
                }
                tag_buf.push(inner);
            }
            if closed {
                let lower = tag_buf.trim().to_ascii_lowercase();
                if lower == "br" || lower == "br/" || lower == "br /" {
                    out.push(' ');
                }
                continue;
            }
            // Unclosed `<...`: keep literal text rather than silently dropping the rest.
            out.push('<');
            out.push_str(&tag_buf);
            continue;
        }
        out.push(ch);
    }
    out
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after = &rest[amp_idx..];
        if let Some(stripped) = after.strip_prefix("&amp;") {
            out.push('&');
            rest = stripped;
        } else if let Some(stripped) = after.strip_prefix("&lt;") {
            out.push('<');
            rest = stripped;
        } else if let Some(stripped) = after.strip_prefix("&gt;") {
            out.push('>');
            rest = stripped;
        } else if let Some(stripped) = after.strip_prefix("&quot;") {
            out.push('"');
            rest = stripped;
        } else if let Some(stripped) = after.strip_prefix("&apos;") {
            out.push('\'');
            rest = stripped;
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::Variant;

    use super::{
        DEFAULT_ACTION_TIMEOUT, DEFAULT_LOW_TIMEOUT, DEFAULT_NORMAL_TIMEOUT, MAX_CLIENT_TIMEOUT,
        MAX_NOTIFICATION_ACTIONS, MIN_CLIENT_TIMEOUT, NotificationAction, NotificationUrgency,
        extract_urgency, parse_actions, resolve_timeout, sanitize_text,
    };

    #[test]
    fn extract_urgency_parses_byte_and_integer_hints_with_normal_default() {
        let empty = HashMap::new();
        assert_eq!(extract_urgency(&empty), NotificationUrgency::Normal);

        let mut low = HashMap::new();
        low.insert("urgency", Variant::U8(0));
        assert_eq!(extract_urgency(&low), NotificationUrgency::Low);

        let mut normal = HashMap::new();
        normal.insert("urgency", Variant::U8(1));
        assert_eq!(extract_urgency(&normal), NotificationUrgency::Normal);

        let mut critical = HashMap::new();
        critical.insert("urgency", Variant::U8(2));
        assert_eq!(extract_urgency(&critical), NotificationUrgency::Critical);

        let mut critical_i32 = HashMap::new();
        critical_i32.insert("urgency", Variant::I32(2));
        assert_eq!(
            extract_urgency(&critical_i32),
            NotificationUrgency::Critical
        );

        let mut invalid = HashMap::new();
        invalid.insert("urgency", Variant::from("high"));
        assert_eq!(extract_urgency(&invalid), NotificationUrgency::Normal);
    }

    #[test]
    fn resolve_timeout_keeps_critical_persistent_and_bounds_non_critical() {
        assert_eq!(
            resolve_timeout(NotificationUrgency::Critical, -1, false),
            None
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Critical, 2000, true),
            None
        );

        assert_eq!(
            resolve_timeout(NotificationUrgency::Low, -1, false),
            Some(DEFAULT_LOW_TIMEOUT)
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Normal, -1, false),
            Some(DEFAULT_NORMAL_TIMEOUT)
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Normal, 0, true),
            Some(DEFAULT_ACTION_TIMEOUT)
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Normal, 100, false),
            Some(MIN_CLIENT_TIMEOUT)
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Normal, 999_999, false),
            Some(MAX_CLIENT_TIMEOUT)
        );
        assert_eq!(
            resolve_timeout(NotificationUrgency::Normal, 6_500, false),
            Some(Duration::from_millis(6_500))
        );
    }

    #[test]
    fn parse_actions_reads_pairs_skips_empty_and_caps_count() {
        let raw = [
            "default",
            "",
            "open",
            "Abrir",
            "reply",
            "<b>Responder</b>",
            "a3",
            "Tres",
            "a4",
            "Cuatro",
            "a5",
            "Cinco",
            "dangling_key",
        ];
        let parsed = parse_actions(&raw);
        assert_eq!(parsed.len(), MAX_NOTIFICATION_ACTIONS);
        assert_eq!(
            parsed[0],
            NotificationAction {
                key: "open".to_owned(),
                label: "Abrir".to_owned(),
            }
        );
        assert_eq!(
            parsed[1],
            NotificationAction {
                key: "reply".to_owned(),
                label: "Responder".to_owned(),
            }
        );
    }

    #[test]
    fn sanitize_text_strips_markup_decodes_entities_and_collapses_newlines() {
        let input = "  <b>Hola</b> &amp; <i>mundo</i><br/>linea 2\n\tlinea 3 &lt;ok&gt;  ";
        assert_eq!(
            sanitize_text(input, 200),
            "Hola & mundo linea 2 linea 3 <ok>"
        );

        // Plain comparison `<` without tag name is preserved.
        assert_eq!(sanitize_text("a < b & c > d", 200), "a < b & c > d");

        // Unclosed tag does not swallow trailing text.
        assert_eq!(sanitize_text("hello <unclosed", 200), "hello <unclosed");
    }

    #[test]
    fn dnd_filters_low_and_normal_and_respects_show_critical_flag() {
        use super::should_show_toast;

        // DND disabled: every urgency is displayed.
        assert!(should_show_toast(NotificationUrgency::Low, false, false));
        assert!(should_show_toast(NotificationUrgency::Normal, false, false));
        assert!(should_show_toast(
            NotificationUrgency::Critical,
            false,
            false
        ));

        // DND enabled with `dnd_show_critical = true`: only Critical passes.
        assert!(!should_show_toast(NotificationUrgency::Low, true, true));
        assert!(!should_show_toast(NotificationUrgency::Normal, true, true));
        assert!(should_show_toast(NotificationUrgency::Critical, true, true));

        // DND enabled with `dnd_show_critical = false`: all suppressed.
        assert!(!should_show_toast(NotificationUrgency::Low, true, false));
        assert!(!should_show_toast(NotificationUrgency::Normal, true, false));
        assert!(!should_show_toast(
            NotificationUrgency::Critical,
            true,
            false
        ));
    }
}
