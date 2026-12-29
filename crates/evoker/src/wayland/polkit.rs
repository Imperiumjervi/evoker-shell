//! Standalone, zero-idle-UI D-Bus Polkit Authentication Agent (`evoker polkit-agent`).
//!
//! Registers `org.freedesktop.PolicyKit1.AuthenticationAgent` on the system bus and opens
//! an ephemeral centered `layer-shell` TUI modal (`polkit_modal`) only while an
//! authentication request is active.

use std::collections::HashMap;
use std::env;
use std::ffi::CStr;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

use calloop::EventLoop;
use calloop::channel::{self, Sender};
use calloop::signals::{Signal, Signals};
use zbus::{DBusError, OwnedObjectPath, OwnedVariant, Variant, interface};

use crate::modules::polkit::PolkitRequest;
use crate::sources::pam_auth::current_username;

#[path = "polkit_modal.rs"]
mod modal;
use self::modal::{ModalEvent, ModalOutcome, run_polkit_modal};

const AGENT_OBJECT_PATH: &str = "/org/evoker/PolkitAgent";
const POLKIT_DEST: &str = "org.freedesktop.PolicyKit1";
const POLKIT_AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const POLKIT_AUTHORITY_IFACE: &str = "org.freedesktop.PolicyKit1.Authority";

pub const POLKIT_AGENT_HELP: &str = "\
Evoker Shell Polkit TUI Authentication Agent

USAGE:
    evoker polkit-agent

OPTIONS:
    -h, --help  Show this help message
";

type ActiveSlot = Arc<Mutex<Option<(String, Sender<ModalEvent>)>>>;
type PolkitSubject = (&'static str, HashMap<&'static str, Variant<'static>>);

/// Minimal zero-dependency async oneshot future so `BeginAuthentication` yields cleanly while
/// `CancelAuthentication` remains responsive on the same D-Bus executor.
struct OneshotState<T> {
    value: Option<T>,
    waker: Option<Waker>,
}

struct OneshotRx<T>(Arc<Mutex<OneshotState<T>>>);

impl<T> Future for OneshotRx<T> {
    type Output = T;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let Ok(mut guard) = self.0.lock() else {
            return Poll::Pending;
        };
        if let Some(val) = guard.value.take() {
            return Poll::Ready(val);
        }
        guard.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

fn oneshot_pair<T>() -> (impl FnOnce(T), OneshotRx<T>) {
    let shared = Arc::new(Mutex::new(OneshotState {
        value: None,
        waker: None,
    }));
    let tx_state = Arc::clone(&shared);
    let send = move |val: T| {
        if let Ok(mut guard) = tx_state.lock() {
            guard.value = Some(val);
            if let Some(waker) = guard.waker.take() {
                waker.wake();
            }
        }
    };
    (send, OneshotRx(shared))
}

#[derive(DBusError, Debug)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum PolkitAgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Cancelled(String),
    Failed(String),
}

struct PolkitAgentIface {
    active: ActiveSlot,
}

#[interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl PolkitAgentIface {
    async fn begin_authentication(
        &self,
        action_id: String,
        message: String,
        _icon_name: String,
        _details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedVariant>)>,
    ) -> Result<(), PolkitAgentError> {
        let (identity_user, identity_uid) = resolve_identity(&identities);
        let req = PolkitRequest {
            action_id,
            message,
            cookie: cookie.clone(),
            identity_user,
            identity_uid,
        };
        let (ev_tx, ev_rx) = channel::channel::<ModalEvent>();
        if let Ok(mut guard) = self.active.lock() {
            if let Some((_, prev_tx)) = guard.take() {
                let _ = prev_tx.send(ModalEvent::ExternalCancel);
            }
            *guard = Some((cookie.clone(), ev_tx.clone()));
        }

        let (send_done, done_fut) = oneshot_pair::<ModalOutcome>();
        let active_slot = Arc::clone(&self.active);
        let cookie_clean = cookie.clone();
        let spawn_res = thread::Builder::new()
            .name("evoker-polkit-modal".to_owned())
            .spawn(move || {
                let outcome = run_polkit_modal(req, ev_tx, ev_rx);
                if let Ok(mut guard) = active_slot.lock()
                    && guard
                        .as_ref()
                        .is_some_and(|(active_cookie, _)| *active_cookie == cookie_clean)
                {
                    *guard = None;
                }
                send_done(outcome);
            });
        if spawn_res.is_err() {
            if let Ok(mut guard) = self.active.lock()
                && guard
                    .as_ref()
                    .is_some_and(|(active_cookie, _)| *active_cookie == cookie)
            {
                *guard = None;
            }
            return Err(PolkitAgentError::Failed(
                "failed to spawn polkit modal thread".to_owned(),
            ));
        }

        match done_fut.await {
            ModalOutcome::Authenticated => Ok(()),
            ModalOutcome::Cancelled => Err(PolkitAgentError::Cancelled(
                "authentication dialog was dismissed by the user".to_owned(),
            )),
        }
    }

    async fn cancel_authentication(&self, cookie: String) -> zbus::fdo::Result<()> {
        if let Ok(mut guard) = self.active.lock()
            && guard
                .as_ref()
                .is_some_and(|(active_cookie, _)| *active_cookie == cookie)
            && let Some((_, tx)) = guard.take()
        {
            let _ = tx.send(ModalEvent::ExternalCancel);
        }
        Ok(())
    }
}

/// Entrypoint for `evoker polkit-agent`.
pub fn run_polkit_agent(stderr: &mut dyn std::io::Write) -> u8 {
    // Install the signalfd mask BEFORE `zbus` spawns background threads so every thread inherits
    // blocked `SIGINT`/`SIGTERM` and shutdown always routes cleanly through `unregister_agent()`.
    let mut ev_loop: EventLoop<'static, bool> = match EventLoop::try_new() {
        Ok(l) => l,
        Err(err) => {
            let _ = writeln!(stderr, "evoker polkit-agent: event loop error: {err}");
            return 1;
        }
    };
    if let Ok(signals) = Signals::new(&[Signal::SIGINT, Signal::SIGTERM]) {
        let _ = ev_loop
            .handle()
            .insert_source(signals, |_ev, (), quit: &mut bool| {
                *quit = true;
            });
    }

    let active: ActiveSlot = Arc::new(Mutex::new(None));
    let conn = match zbus::block_on(async {
        let iface = PolkitAgentIface {
            active: Arc::clone(&active),
        };
        zbus::connection::Builder::system()
            .serve_at(AGENT_OBJECT_PATH, iface)
            .build()
            .await
    }) {
        Ok(c) => c,
        Err(err) => {
            let _ = writeln!(stderr, "evoker polkit-agent: system D-Bus error: {err}");
            return 1;
        }
    };

    let subject = build_session_subject(&conn);
    let locale = env::var("LANG").unwrap_or_else(|_| "en_US.UTF-8".to_owned());

    if let Err(err) = zbus::block_on(register_agent(&conn, &subject, &locale)) {
        let _ = writeln!(
            stderr,
            "evoker polkit-agent: RegisterAuthenticationAgent failed: {err}"
        );
        return 1;
    }

    // Sleep cleanly on SIGINT/SIGTERM with 0 % idle CPU.
    let mut stop = false;
    while !stop {
        if ev_loop.dispatch(None, &mut stop).is_err() {
            break;
        }
    }

    if let Ok(mut guard) = active.lock()
        && let Some((_, tx)) = guard.take()
    {
        let _ = tx.send(ModalEvent::ExternalCancel);
    }
    let _ = zbus::block_on(unregister_agent(&conn, &subject));
    0
}

fn build_session_subject(conn: &zbus::Connection) -> PolkitSubject {
    if let Ok(sid) = env::var("XDG_SESSION_ID")
        && !sid.trim().is_empty()
    {
        let mut map = HashMap::new();
        map.insert("session-id", Variant::from(sid));
        return ("unix-session", map);
    }
    if let Some(sid) = query_logind_session_id(conn) {
        let mut map = HashMap::new();
        map.insert("session-id", Variant::from(sid));
        return ("unix-session", map);
    }
    let mut map = HashMap::new();
    map.insert("pid", Variant::from(std::process::id()));
    map.insert("start-time", Variant::from(0u64));
    ("unix-process", map)
}

fn query_logind_session_id(conn: &zbus::Connection) -> Option<String> {
    zbus::block_on(async {
        let proxy = zbus::Proxy::new(
            conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )
        .await
        .ok()?;
        let session_path: OwnedObjectPath = proxy
            .call("GetSessionByPID", &(std::process::id(),))
            .await
            .ok()?;
        let sess_proxy = zbus::Proxy::new(
            conn,
            "org.freedesktop.login1",
            session_path.as_str(),
            "org.freedesktop.login1.Session",
        )
        .await
        .ok()?;
        sess_proxy.get_property::<String>("Id").await.ok()
    })
}

async fn register_agent(
    conn: &zbus::Connection,
    subject: &PolkitSubject,
    locale: &str,
) -> zbus::Result<()> {
    let proxy = zbus::Proxy::new(
        conn,
        POLKIT_DEST,
        POLKIT_AUTHORITY_PATH,
        POLKIT_AUTHORITY_IFACE,
    )
    .await?;
    proxy
        .call::<_, _, ()>(
            "RegisterAuthenticationAgent",
            &(subject, locale, AGENT_OBJECT_PATH),
        )
        .await
}

async fn unregister_agent(conn: &zbus::Connection, subject: &PolkitSubject) -> zbus::Result<()> {
    let proxy = zbus::Proxy::new(
        conn,
        POLKIT_DEST,
        POLKIT_AUTHORITY_PATH,
        POLKIT_AUTHORITY_IFACE,
    )
    .await?;
    proxy
        .call::<_, _, ()>(
            "UnregisterAuthenticationAgent",
            &(subject, AGENT_OBJECT_PATH),
        )
        .await
}

fn resolve_identity(identities: &[(String, HashMap<String, OwnedVariant>)]) -> (String, u32) {
    // SAFETY: `geteuid(2)` has no preconditions and always succeeds.
    #[allow(unsafe_code)]
    let self_uid = unsafe { libc::geteuid() };
    let mut fallback_uid: Option<u32> = None;
    for (kind, details) in identities {
        if kind == "unix-user"
            && let Some(val) = details.get("uid")
            && let Ok(uid) = u32::try_from(val)
        {
            if uid == self_uid {
                let name = username_for_uid(uid).unwrap_or_else(current_username);
                return (name, uid);
            }
            if fallback_uid.is_none() {
                fallback_uid = Some(uid);
            }
        }
    }
    if let Some(uid) = fallback_uid {
        let name = username_for_uid(uid).unwrap_or_else(current_username);
        return (name, uid);
    }
    (current_username(), self_uid)
}

fn username_for_uid(uid: u32) -> Option<String> {
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buf = [0_u8; 4096];
    let mut result: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: `getpwuid_r` is thread-safe and writes into caller-owned `pwd` and `buf`.
    // When `rc == 0 && !result.is_null()`, `pwd` is initialized and `pw_name` points to a
    // NUL-terminated C string inside `buf` for the lifetime of this stack frame.
    #[allow(unsafe_code)]
    unsafe {
        let rc = libc::getpwuid_r(
            uid,
            pwd.as_mut_ptr(),
            buf.as_mut_ptr().cast::<libc::c_char>(),
            buf.len(),
            &mut result,
        );
        if rc != 0 || result.is_null() {
            return None;
        }
        let pwd = pwd.assume_init();
        if pwd.pw_name.is_null() {
            return None;
        }
        CStr::from_ptr(pwd.pw_name).to_str().ok().map(str::to_owned)
    }
}
