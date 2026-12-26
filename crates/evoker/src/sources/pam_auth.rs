//! Dedicated-thread Linux-PAM authentication worker with volatile zeroization of password buffers.
//!
//! Communicates results back to the `calloop` event loop via `calloop::channel` so PAM delays
//! never block Wayland rendering or the minute-aligned lockscreen clock.

use std::env;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt;
use std::fs;
use std::mem::size_of;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{Ordering, compiler_fence};
use std::sync::mpsc;
use std::thread;

use calloop::channel::{self, Channel};

/// PAM status codes from `/usr/include/security/_pam_types.h`.
const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_PERM_DENIED: c_int = 6;
const PAM_AUTH_ERR: c_int = 7;
const PAM_CRED_INSUFFICIENT: c_int = 8;
const PAM_USER_UNKNOWN: c_int = 10;
const PAM_MAXTRIES: c_int = 11;
const PAM_NEW_AUTHTOK_REQD: c_int = 12;
const PAM_ACCT_EXPIRED: c_int = 13;
const PAM_CONV_ERR: c_int = 19;

/// PAM flags & conversation message styles.
const PAM_SILENT: c_int = 0x8000;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
const PAM_ERROR_MSG: c_int = 3;
const PAM_TEXT_INFO: c_int = 4;
const PAM_MAX_NUM_MSG: c_int = 32;

const PAM_DIR: &str = "/etc/pam.d";
const PAM_SERVICE_EVOKER: &str = "evoker";
const PAM_SERVICE_FALLBACK: &str = "login";

#[repr(C)]
struct PamHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

type PamConvFn = unsafe extern "C" fn(
    num_msg: c_int,
    msg: *const *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int;

#[repr(C)]
struct PamConv {
    conv: Option<PamConvFn>,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(
        service_name: *const c_char,
        user: *const c_char,
        pam_conversation: *const PamConv,
        pamh: *mut *mut PamHandle,
    ) -> c_int;
    fn pam_authenticate(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(pamh: *mut PamHandle, flags: c_int) -> c_int;
    fn pam_end(pamh: *mut PamHandle, pam_status: c_int) -> c_int;
}

/// Overwrites every byte of `buf` with `0` using volatile writes so the compiler cannot elide it.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, exclusively borrowed `&mut u8`.
        unsafe {
            ptr::write_volatile(byte, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned password buffer that automatically zeroizes its memory on `Drop` and redacts `Debug`.
pub struct SecretBuffer {
    bytes: Vec<u8>,
}

impl SecretBuffer {
    /// Copies `secret` bytes into an owned, zeroized-on-drop buffer.
    #[must_use]
    pub fn from_bytes(secret: &[u8]) -> Self {
        Self {
            bytes: secret.to_vec(),
        }
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for SecretBuffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretBuffer([REDACTED])")
    }
}

impl Drop for SecretBuffer {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.bytes);
        self.bytes.clear();
    }
}

/// Outcome of a single PAM verification attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PamAuthResult {
    Authenticated,
    InvalidCredentials,
    MaxTries,
    /// Account rejected by OS-level PAM lockout (`pam_faillock`), with optional remaining seconds.
    SystemLocked(Option<u64>),
    Error(String),
}

/// Event delivered from the PAM worker thread back to `calloop`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PamAuthEvent {
    pub request_id: u64,
    pub result: PamAuthResult,
}

/// Selects `"evoker"` when `<pam_dir>/evoker` exists, otherwise falls back to `"login"`.
#[must_use]
pub fn resolve_pam_service_in(pam_dir: &Path) -> &'static str {
    if pam_dir.join(PAM_SERVICE_EVOKER).is_file() {
        PAM_SERVICE_EVOKER
    } else {
        PAM_SERVICE_FALLBACK
    }
}

/// Selects `"evoker"` if `/etc/pam.d/evoker` exists, otherwise `"login"`.
#[must_use]
pub fn resolve_pam_service() -> &'static str {
    resolve_pam_service_in(Path::new(PAM_DIR))
}

/// Resolves the current effective user name via `getpwuid_r` with env fallback (never panics).
#[must_use]
pub fn current_username() -> String {
    if let Some(name) = username_from_passwd() {
        return name;
    }
    for key in ["USER", "LOGNAME"] {
        if let Ok(val) = env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    "user".to_owned()
}

fn username_from_passwd() -> Option<String> {
    // SAFETY: `geteuid` has no preconditions and always succeeds.
    let uid = unsafe { libc::geteuid() };
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::zeroed();
    let mut buf = vec![0_u8; 4096];
    let mut result: *mut libc::passwd = ptr::null_mut();

    // SAFETY: `pwd`, `buf`, and `result` are valid pointers with matching buffer length.
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            pwd.as_mut_ptr(),
            buf.as_mut_ptr().cast::<c_char>(),
            buf.len(),
            &raw mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    // SAFETY: `result` is non-null and `getpwuid_r` succeeded, so `pwd` is initialized.
    let pwd = unsafe { pwd.assume_init() };
    if pwd.pw_name.is_null() {
        return None;
    }
    // SAFETY: `pw_name` is a NUL-terminated C string inside `buf`.
    let cstr = unsafe { CStr::from_ptr(pwd.pw_name) };
    let name = cstr.to_string_lossy().trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// Resolves the local hostname via `gethostname` with `/etc/hostname` fallback (never panics).
#[must_use]
pub fn current_hostname() -> String {
    let mut buf = [0_u8; 256];
    // SAFETY: `buf` is a writable buffer of length `buf.len() - 1` so trailing NUL is guaranteed.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast::<c_char>(), buf.len() - 1) };
    if rc == 0
        && let Ok(cstr) = CStr::from_bytes_until_nul(&buf)
    {
        let host = cstr.to_string_lossy().trim().to_owned();
        if !host.is_empty() {
            return host;
        }
    }
    if let Ok(raw) = fs::read_to_string("/etc/hostname") {
        let host = raw.trim();
        if !host.is_empty() {
            return host.to_owned();
        }
    }
    "localhost".to_owned()
}

/// Maps a Linux-PAM return code to [`PamAuthResult`].
#[must_use]
pub fn map_pam_status(status: c_int) -> PamAuthResult {
    match status {
        PAM_SUCCESS | PAM_NEW_AUTHTOK_REQD => PamAuthResult::Authenticated,
        PAM_MAXTRIES => PamAuthResult::MaxTries,
        PAM_AUTH_ERR
        | PAM_CRED_INSUFFICIENT
        | PAM_USER_UNKNOWN
        | PAM_ACCT_EXPIRED
        | PAM_PERM_DENIED => PamAuthResult::InvalidCredentials,
        other => PamAuthResult::Error(format!("PAM error ({other})")),
    }
}

/// Parses optional remaining lockout seconds from PAM error/info messages such as
/// `"(10 minutes left to unlock)"` or `"(45 seconds left to unlock)"`.
#[must_use]
pub fn parse_pam_lockout_secs(messages: &[String]) -> Option<u64> {
    for msg in messages {
        let lower = msg.to_ascii_lowercase();
        let tokens: Vec<&str> = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        for pair in tokens.windows(2) {
            let Ok(val) = pair[0].parse::<u64>() else {
                continue;
            };
            if val == 0 {
                continue;
            }
            if pair[1].starts_with("min") {
                return Some(val.saturating_mul(60));
            }
            if pair[1].starts_with("sec") || pair[1].starts_with("seg") {
                return Some(val);
            }
        }
    }
    None
}

/// Classifies a PAM failure code combined with any `PAM_ERROR_MSG` / `PAM_TEXT_INFO` notices.
#[must_use]
pub fn classify_pam_failure(status: c_int, messages: &[String]) -> PamAuthResult {
    let base = map_pam_status(status);
    if matches!(base, PamAuthResult::Authenticated) {
        return base;
    }
    let locked_hint = messages.iter().any(|m| {
        let lower = m.to_ascii_lowercase();
        lower.contains("account is locked")
            || lower.contains("temporarily locked")
            || lower.contains("faillock")
            || lower.contains("failed logins")
            || lower.contains("bloquead")
    });
    if locked_hint {
        return PamAuthResult::SystemLocked(parse_pam_lockout_secs(messages));
    }
    base
}

struct ConvContext {
    secret: Option<SecretBuffer>,
    messages: Vec<String>,
}

const MAX_CAPTURED_PAM_MESSAGES: usize = 8;

unsafe extern "C" fn pam_conversation(
    num_msg: c_int,
    msg: *const *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata_ptr: *mut c_void,
) -> c_int {
    if num_msg <= 0
        || num_msg > PAM_MAX_NUM_MSG
        || msg.is_null()
        || resp.is_null()
        || appdata_ptr.is_null()
    {
        return PAM_CONV_ERR;
    }

    let Ok(count) = usize::try_from(num_msg) else {
        return PAM_CONV_ERR;
    };

    // SAFETY: `appdata_ptr` points to a live `&mut ConvContext` for the lifetime of `pamh`.
    let ctx = unsafe { &mut *appdata_ptr.cast::<ConvContext>() };

    // SAFETY: Linux-PAM frees the returned `pam_response` array via `free()`.
    let responses = unsafe { libc::calloc(count, size_of::<PamResponse>()).cast::<PamResponse>() };
    if responses.is_null() {
        return PAM_BUF_ERR;
    }

    for i in 0..count {
        // SAFETY: `msg` has `count` elements per the PAM conversation contract.
        let message_ptr = unsafe { *msg.add(i) };
        if message_ptr.is_null() {
            // SAFETY: `responses` was allocated via `calloc` with `count` slots and `i <= count` initialized.
            unsafe { free_responses(responses, i) };
            return PAM_CONV_ERR;
        }
        // SAFETY: `message_ptr` is non-null.
        let style = unsafe { (*message_ptr).msg_style };
        match style {
            PAM_PROMPT_ECHO_OFF | PAM_PROMPT_ECHO_ON => {
                let Some(secret_bytes) = ctx.secret.as_ref().map(SecretBuffer::as_bytes) else {
                    // SAFETY: `responses` has `i <= count` initialized entries from `calloc`.
                    unsafe { free_responses(responses, i) };
                    return PAM_CONV_ERR;
                };
                let Some(alloc_len) = secret_bytes.len().checked_add(1) else {
                    // SAFETY: `responses` has `i <= count` initialized entries from `calloc`.
                    unsafe { free_responses(responses, i) };
                    return PAM_BUF_ERR;
                };
                // SAFETY: Linux-PAM frees each `resp` string via `free()`.
                let buf = unsafe { libc::malloc(alloc_len).cast::<u8>() };
                if buf.is_null() {
                    // SAFETY: `responses` has `i <= count` initialized entries from `calloc`.
                    unsafe { free_responses(responses, i) };
                    return PAM_BUF_ERR;
                }
                // SAFETY: `buf` is freshly allocated with `secret_bytes.len() + 1` bytes.
                unsafe {
                    if !secret_bytes.is_empty() {
                        ptr::copy_nonoverlapping(secret_bytes.as_ptr(), buf, secret_bytes.len());
                    }
                    *buf.add(secret_bytes.len()) = 0;
                    (*responses.add(i)).resp = buf.cast::<c_char>();
                    (*responses.add(i)).resp_retcode = 0;
                }
            }
            PAM_TEXT_INFO | PAM_ERROR_MSG => {
                // SAFETY: `message_ptr` is non-null; capture PAM notice if present.
                let msg_cstr = unsafe { (*message_ptr).msg };
                if !msg_cstr.is_null() && ctx.messages.len() < MAX_CAPTURED_PAM_MESSAGES {
                    // SAFETY: PAM guarantees NUL-terminated C strings in `pam_message.msg`.
                    let text = unsafe { CStr::from_ptr(msg_cstr) }
                        .to_string_lossy()
                        .trim()
                        .chars()
                        .take(256)
                        .collect::<String>();
                    if !text.is_empty() {
                        ctx.messages.push(text);
                    }
                }
                // SAFETY: `responses` was zero-initialized by `calloc`.
                unsafe {
                    (*responses.add(i)).resp = ptr::null_mut();
                    (*responses.add(i)).resp_retcode = 0;
                }
            }
            _ => {
                // SAFETY: `responses` has `i <= count` initialized entries from `calloc`.
                unsafe { free_responses(responses, i) };
                return PAM_CONV_ERR;
            }
        }
    }

    // SAFETY: `resp` was verified non-null above.
    unsafe {
        *resp = responses;
    }
    PAM_SUCCESS
}

/// Zeroizes and frees `initialized` response entries and the `responses` array.
///
/// # Safety
/// `responses` must be a non-null pointer returned by `libc::calloc` with at least `initialized`
/// entries, where each non-null `.resp` was allocated via `libc::malloc` as a NUL-terminated string.
unsafe fn free_responses(responses: *mut PamResponse, initialized: usize) {
    for j in 0..initialized {
        // SAFETY: `responses` has at least `initialized` entries allocated by `calloc`.
        let r = unsafe { (*responses.add(j)).resp };
        if !r.is_null() {
            // SAFETY: `r` is a NUL-terminated C string allocated with `malloc`.
            unsafe {
                let len = libc::strlen(r);
                let slice = std::slice::from_raw_parts_mut(r.cast::<u8>(), len);
                zeroize_bytes(slice);
                libc::free(r.cast::<c_void>());
            }
        }
    }
    // SAFETY: `responses` was allocated by `calloc`.
    unsafe {
        libc::free(responses.cast::<c_void>());
    }
}

/// Runs PAM authentication, invokes `on_result` immediately after `pam_authenticate` (so screen
/// unlock never waits on slow `account` modules), and then performs best-effort `pam_acct_mgmt`
/// so `pam_faillock.so` resets the OS failure counter on successful unlock.
fn authenticate_pam_and_notify<F>(
    service: &str,
    username: &str,
    password: SecretBuffer,
    on_result: F,
) -> bool
where
    F: FnOnce(PamAuthResult) -> bool,
{
    if password.as_bytes().contains(&0) {
        drop(password);
        return on_result(PamAuthResult::InvalidCredentials);
    }

    let Ok(c_service) = CString::new(service) else {
        drop(password);
        return on_result(PamAuthResult::Error("invalid PAM service name".to_owned()));
    };
    let Ok(c_user) = CString::new(username) else {
        drop(password);
        return on_result(PamAuthResult::Error("invalid PAM username".to_owned()));
    };

    let mut conv_ctx = ConvContext {
        secret: Some(password),
        messages: Vec::new(),
    };
    let conv = PamConv {
        conv: Some(pam_conversation),
        appdata_ptr: (&raw mut conv_ctx).cast::<c_void>(),
    };

    let mut pamh: *mut PamHandle = ptr::null_mut();
    // SAFETY: `c_service`, `c_user`, `conv`, and `pamh` are valid pointers.
    let start_rc = unsafe {
        pam_start(
            c_service.as_ptr(),
            c_user.as_ptr(),
            &raw const conv,
            &raw mut pamh,
        )
    };
    if start_rc != PAM_SUCCESS || pamh.is_null() {
        drop(conv_ctx.secret.take());
        return on_result(PamAuthResult::Error(format!(
            "pam_start failed ({start_rc})"
        )));
    }

    // SAFETY: `pamh` is valid and `conv_ctx` remains alive during `pam_authenticate`.
    let auth_rc = unsafe { pam_authenticate(pamh, PAM_SILENT) };

    // Drop and zeroize the owned password buffer immediately once `pam_authenticate` finishes,
    // leaving `conv_ctx.secret == None` for any `pam_acct_mgmt`/`pam_end` conversation callbacks.
    drop(conv_ctx.secret.take());

    let mut final_rc = auth_rc;
    if auth_rc == PAM_SUCCESS {
        // Run `pam_acct_mgmt` before delivering unlock so `pam_faillock.so` clears counters AND
        // explicitly disabled/expired accounts are rejected while tolerating non-root quirks.
        // SAFETY: `pamh` is still open and `conv_ctx.secret` is `None`.
        let acct_rc = unsafe { pam_acct_mgmt(pamh, PAM_SILENT) };
        if matches!(
            acct_rc,
            PAM_ACCT_EXPIRED | PAM_PERM_DENIED | PAM_USER_UNKNOWN
        ) {
            final_rc = acct_rc;
        }
    }

    let captured_messages = std::mem::take(&mut conv_ctx.messages);
    let result = classify_pam_failure(final_rc, &captured_messages);

    // SAFETY: `pamh` was created by `pam_start` and is closed exactly once here.
    unsafe {
        let _ = pam_end(pamh, final_rc);
    }

    on_result(result)
}

struct PamJob {
    request_id: u64,
    service: &'static str,
    username: String,
    password: SecretBuffer,
}

/// Handle to the dedicated PAM authentication thread; dropping closes the job channel cleanly.
pub struct PamAuthWorker {
    tx: Option<mpsc::Sender<PamJob>>,
}

impl PamAuthWorker {
    /// Spawns a dedicated PAM worker thread wired to a `calloop` channel.
    #[must_use]
    pub fn spawn() -> (Channel<PamAuthEvent>, Self) {
        let (event_tx, event_rx) = channel::channel::<PamAuthEvent>();
        let (job_tx, job_rx) = mpsc::channel::<PamJob>();

        let spawned = thread::Builder::new()
            .name("evoker-pam".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let keep = authenticate_pam_and_notify(
                        job.service,
                        &job.username,
                        job.password,
                        |result| {
                            event_tx
                                .send(PamAuthEvent {
                                    request_id: job.request_id,
                                    result,
                                })
                                .is_ok()
                        },
                    );
                    if !keep {
                        break;
                    }
                }
            });

        let tx = if spawned.is_ok() { Some(job_tx) } else { None };
        (event_rx, Self { tx })
    }

    /// Submits a verification job to the PAM thread; returns `false` if the worker is unavailable.
    pub fn verify(&self, request_id: u64, username: String, password: SecretBuffer) -> bool {
        let Some(ref tx) = self.tx else {
            drop(password);
            return false;
        };
        let service = resolve_pam_service();
        tx.send(PamJob {
            request_id,
            service,
            username,
            password,
        })
        .is_ok()
    }
}

impl Drop for PamAuthWorker {
    fn drop(&mut self) {
        let _ = self.tx.take();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        PAM_ACCT_EXPIRED, PAM_AUTH_ERR, PAM_MAXTRIES, PAM_NEW_AUTHTOK_REQD, PAM_SUCCESS,
        PamAuthResult, SecretBuffer, classify_pam_failure, current_hostname, current_username,
        map_pam_status, parse_pam_lockout_secs, resolve_pam_service_in, zeroize_bytes,
    };

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        PathBuf::from(format!(
            "/tmp/evoker-pam-test-{tag}-{}-{nanos}-{seq}",
            process::id()
        ))
    }

    #[test]
    fn zeroize_overwrites_bytes_contents() {
        let mut raw = b"super-secret-pass-utf8-\xc3\xb1".to_vec();
        let ptr = raw.as_ptr();
        let len = raw.len();
        zeroize_bytes(&mut raw);
        raw.clear();
        assert!(raw.is_empty());
        // SAFETY: `raw` still owns its allocation of at least `len` bytes.
        let backing = unsafe { std::slice::from_raw_parts(ptr, len) };
        assert!(backing.iter().all(|&b| b == 0));
    }

    #[test]
    fn secret_buffer_redacts_debug_output() {
        let secret = SecretBuffer::from_bytes(b"my-password");
        assert!(!secret.as_bytes().is_empty());
        let formatted = format!("{secret:?}");
        assert!(!formatted.contains("my-password"));
        assert!(formatted.contains("REDACTED"));
    }

    #[test]
    fn resolves_evoker_service_when_present_else_login() -> std::io::Result<()> {
        let dir = temp_dir("svc");
        fs::create_dir_all(&dir)?;
        assert_eq!(resolve_pam_service_in(&dir), "login");

        fs::write(dir.join("evoker"), b"auth include system-local-login\n")?;
        assert_eq!(resolve_pam_service_in(&dir), "evoker");

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn maps_pam_status_codes_cleanly() {
        assert_eq!(map_pam_status(PAM_SUCCESS), PamAuthResult::Authenticated);
        assert_eq!(
            map_pam_status(PAM_NEW_AUTHTOK_REQD),
            PamAuthResult::Authenticated
        );
        assert_eq!(
            map_pam_status(PAM_AUTH_ERR),
            PamAuthResult::InvalidCredentials
        );
        assert_eq!(
            map_pam_status(PAM_ACCT_EXPIRED),
            PamAuthResult::InvalidCredentials
        );
        assert_eq!(map_pam_status(PAM_MAXTRIES), PamAuthResult::MaxTries);
        assert!(matches!(map_pam_status(99), PamAuthResult::Error(_)));
    }

    #[test]
    fn resolves_non_empty_username_and_hostname() {
        assert!(!current_username().is_empty());
        assert!(!current_hostname().is_empty());
    }

    #[test]
    fn detects_os_pam_faillock_messages_and_remaining_time() {
        let msgs = vec![
            "The account is locked due to 3 failed logins.".to_owned(),
            "(10 minutes left to unlock)".to_owned(),
        ];
        assert_eq!(parse_pam_lockout_secs(&msgs), Some(600));
        assert_eq!(
            classify_pam_failure(PAM_AUTH_ERR, &msgs),
            PamAuthResult::SystemLocked(Some(600))
        );

        let secs_msgs = vec!["Account temporarily locked (45 seconds left)".to_owned()];
        assert_eq!(
            classify_pam_failure(PAM_AUTH_ERR, &secs_msgs),
            PamAuthResult::SystemLocked(Some(45))
        );

        assert_eq!(
            classify_pam_failure(PAM_AUTH_ERR, &[]),
            PamAuthResult::InvalidCredentials
        );
        assert_eq!(
            map_pam_status(super::PAM_PERM_DENIED),
            PamAuthResult::InvalidCredentials
        );
    }

    #[test]
    fn pam_conversation_handles_cleared_secret_without_uaf() {
        use std::ffi::{CString, c_void};
        use std::ptr;

        let mut ctx = super::ConvContext {
            secret: None,
            messages: Vec::new(),
        };
        let info_msg = CString::new("Account notice").expect("cstr");
        let msg_info = super::PamMessage {
            msg_style: super::PAM_TEXT_INFO,
            msg: info_msg.as_ptr(),
        };
        let ptrs_info = [&raw const msg_info];
        let mut resp_ptr: *mut super::PamResponse = ptr::null_mut();
        // SAFETY: `ptrs_info`, `resp_ptr`, and `ctx` are valid stack allocations for the call.
        let rc_info = unsafe {
            super::pam_conversation(
                1,
                ptrs_info.as_ptr(),
                &raw mut resp_ptr,
                (&raw mut ctx).cast::<c_void>(),
            )
        };
        assert_eq!(rc_info, super::PAM_SUCCESS);
        assert_eq!(ctx.messages, vec!["Account notice".to_owned()]);
        // SAFETY: `resp_ptr` was allocated by `pam_conversation` with 1 entry.
        unsafe { super::free_responses(resp_ptr, 1) };

        let msg_prompt = super::PamMessage {
            msg_style: super::PAM_PROMPT_ECHO_OFF,
            msg: ptr::null(),
        };
        let ptrs_prompt = [&raw const msg_prompt];
        let mut resp_ptr2: *mut super::PamResponse = ptr::null_mut();
        // SAFETY: `ptrs_prompt`, `resp_ptr2`, and `ctx` are valid stack allocations for the call.
        let rc_prompt = unsafe {
            super::pam_conversation(
                1,
                ptrs_prompt.as_ptr(),
                &raw mut resp_ptr2,
                (&raw mut ctx).cast::<c_void>(),
            )
        };
        assert_eq!(rc_prompt, super::PAM_CONV_ERR);
        assert!(resp_ptr2.is_null());
    }
}
