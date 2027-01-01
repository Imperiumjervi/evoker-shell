//! On-demand blocking HTTPS worker (`ureq` 3 + `rustls`/`ring` + `webpki-roots`, no `tokio`).
//!
//! Spawns a single worker thread only when a request arrives, delivers responses back to the
//! `calloop` event loop over `calloop::channel`, and terminates automatically after 60 s of
//! inactivity (`0` background threads at rest).

#![allow(dead_code)]

use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use calloop::channel as calloop_channel;
use thiserror::Error;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Identifiable `User-Agent` sent on every outbound Evoker HTTPS request.
pub const USER_AGENT: &str = "evoker-shell/0.1";

/// Maximum accepted response body size for JSON endpoints (`512 KiB`).
pub const MAX_JSON_BODY_BYTES: usize = 512 * 1024;

/// Maximum accepted response body size for image downloads (`2 MiB`).
pub const MAX_IMAGE_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Default per-request global timeout.
pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(10);

/// Worker inactivity timeout after which the thread exits (`0` threads at rest).
pub const IDLE_WORKER_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum validated HTTPS redirect hops followed manually on `GET` requests.
const MAX_REDIRECTS: usize = 5;

/// Expected payload category, governing the strict body-size cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseKind {
    Json,
    Image,
}

impl ResponseKind {
    /// Maximum response body size in bytes permitted for this kind.
    #[must_use]
    pub const fn max_bytes(self) -> usize {
        match self {
            Self::Json => MAX_JSON_BODY_BYTES,
            Self::Image => MAX_IMAGE_BODY_BYTES,
        }
    }
}

/// HTTP method and optional JSON POST payload for [`HttpRequest`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum HttpMethod {
    #[default]
    Get,
    Post {
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
}

/// Typed outbound HTTPS request submitted to [`HttpClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub id: u64,
    pub url: String,
    pub kind: ResponseKind,
    pub timeout: Duration,
    pub method: HttpMethod,
}

impl HttpRequest {
    /// Constructs a JSON GET request with [`DEFAULT_HTTP_TIMEOUT`].
    #[must_use]
    pub fn json(id: u64, url: impl Into<String>) -> Self {
        Self {
            id,
            url: url.into(),
            kind: ResponseKind::Json,
            timeout: DEFAULT_HTTP_TIMEOUT,
            method: HttpMethod::Get,
        }
    }

    /// Constructs a JSON POST request with custom headers and explicit `timeout`.
    #[must_use]
    pub fn post_json(
        id: u64,
        url: impl Into<String>,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        timeout: Duration,
    ) -> Self {
        Self {
            id,
            url: url.into(),
            kind: ResponseKind::Json,
            timeout,
            method: HttpMethod::Post { headers, body },
        }
    }

    /// Constructs an image GET request with [`DEFAULT_HTTP_TIMEOUT`].
    #[must_use]
    pub fn image(id: u64, url: impl Into<String>) -> Self {
        Self {
            id,
            url: url.into(),
            kind: ResponseKind::Image,
            timeout: DEFAULT_HTTP_TIMEOUT,
            method: HttpMethod::Get,
        }
    }
}

/// Successful bounded HTTP response payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub id: u64,
    pub status: u16,
    pub body: Vec<u8>,
}

/// Errors returned by HTTP validation, transport, or body-limit checks.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// Non-HTTPS URL scheme rejected before touching the network.
    #[error("only https:// URLs are allowed (got `{0}`)")]
    UnsupportedScheme(String),

    /// Empty URL, missing host, or control/whitespace characters.
    #[error("invalid URL")]
    InvalidUrl,

    /// Request exceeded its configured timeout.
    #[error("HTTP request timed out after {0:?}")]
    Timeout(Duration),

    /// Response body exceeded the configured cap (`512 KiB` JSON / `2 MiB` image).
    #[error("HTTP response body exceeded limit of {limit} bytes")]
    BodyTooLarge { limit: usize },

    /// Server returned a non-2xx HTTP status code.
    #[error("HTTP status error: {0}")]
    HttpStatus(u16),

    /// Server returned a non-2xx HTTP status code with a bounded error payload.
    #[error("HTTP status error: {status}")]
    HttpStatusBody { status: u16, body: Vec<u8> },

    /// Transport, DNS, TLS, or I/O failure.
    #[error("HTTP transport error: {0}")]
    Transport(String),

    /// Worker thread could not be spawned or reached.
    #[error("HTTP worker unavailable: {0}")]
    WorkerUnavailable(String),
}

/// Event delivered back to the `calloop` main loop when an HTTP request completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpEvent {
    pub id: u64,
    pub result: Result<HttpResponse, HttpError>,
}

/// Validates that `url` is strictly `https://` with a non-empty, public host (anti-SSRF).
pub fn validate_https_url(url: &str) -> Result<(), HttpError> {
    if url.is_empty() || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(HttpError::InvalidUrl);
    }
    let Some(rest) = url.strip_prefix("https://") else {
        let scheme = url
            .split_once("://")
            .map_or_else(|| "<missing>".to_owned(), |(prefix, _)| prefix.to_owned());
        return Err(HttpError::UnsupportedScheme(scheme));
    };
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = host_port.rsplit('@').next().unwrap_or("");
    let host_raw = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket.find(']').ok_or(HttpError::InvalidUrl)?;
        &after_bracket[..end]
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.parse::<u32>().is_ok()
    {
        return Err(HttpError::InvalidUrl);
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => is_blocked_ipv4(v4),
            IpAddr::V6(v6) => is_blocked_ipv6(v6),
        };
        if blocked {
            return Err(HttpError::InvalidUrl);
        }
    }
    Ok(())
}

fn is_blocked_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || v4.is_documentation()
        || a == 0
        || (a == 100 && (b & 0b1100_0000) == 64)
        || a >= 240
}

fn is_blocked_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    if let Some(v4) = v6.to_ipv4() {
        return is_blocked_ipv4(v4);
    }
    v6.is_loopback()
        || v6.is_unspecified()
        || v6.is_multicast()
        || v6.is_unique_local()
        || v6.is_unicast_link_local()
}

fn url_origin(url: &str) -> &str {
    let Some(rest) = url.strip_prefix("https://") else {
        return "";
    };
    let authority_len = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    &url[.."https://".len() + authority_len]
}

/// Resolves a redirect `Location` header against `base_url` and re-validates HTTPS + anti-SSRF.
pub fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String, HttpError> {
    let loc = location.trim();
    if loc.is_empty() || loc.bytes().any(|b| b.is_ascii_control() || b == b' ') {
        return Err(HttpError::InvalidUrl);
    }
    let candidate = if loc.starts_with("//") {
        format!("https:{loc}")
    } else if loc.contains("://") {
        loc.to_owned()
    } else {
        let origin = url_origin(base_url);
        if origin.is_empty() {
            return Err(HttpError::InvalidUrl);
        }
        if loc.starts_with('/') {
            format!("{origin}{loc}")
        } else {
            let no_query = base_url.split(['?', '#']).next().unwrap_or(base_url);
            let dir = match no_query.rfind('/') {
                Some(idx) if idx >= origin.len() => &no_query[..=idx],
                _ => origin,
            };
            if dir.ends_with('/') {
                format!("{dir}{loc}")
            } else {
                format!("{dir}/{loc}")
            }
        }
    };
    validate_https_url(&candidate)?;
    Ok(candidate)
}

/// Reads at most `max_bytes` from `reader`, returning [`HttpError::BodyTooLarge`] if more bytes exist.
pub fn read_bounded_body<R: Read>(reader: R, max_bytes: usize) -> Result<Vec<u8>, HttpError> {
    let cap_plus_one = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX - 1)
        .saturating_add(1);
    let mut buf = Vec::new();
    reader
        .take(cap_plus_one)
        .read_to_end(&mut buf)
        .map_err(|err| HttpError::Transport(err.to_string()))?;
    if buf.len() > max_bytes {
        return Err(HttpError::BodyTooLarge { limit: max_bytes });
    }
    Ok(buf)
}

/// Abstract synchronous HTTPS transport for unit testing without network access.
pub trait HttpTransport: Send + Sync + 'static {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, HttpError>;
}

/// Production [`HttpTransport`] backed by `ureq` 3 with `rustls` + `ring` + `webpki-roots`.
#[derive(Debug, Default)]
pub struct UreqTransport;

impl HttpTransport for UreqTransport {
    fn get(&self, req: &HttpRequest) -> Result<HttpResponse, HttpError> {
        validate_https_url(&req.url)?;

        #[allow(deprecated)] // Spec T19 selects `ring` explicitly to avoid `aws-lc-rs`/`cmake`.
        let crypto = Arc::new(rustls::crypto::ring::default_provider());
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::WebPki)
            .unversioned_rustls_crypto_provider(crypto)
            .build();

        let agent: Agent = Agent::config_builder()
            .timeout_global(Some(req.timeout))
            .user_agent(USER_AGENT)
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .tls_config(tls)
            .build()
            .into();

        let response = match &req.method {
            HttpMethod::Get => {
                let mut current = req.url.clone();
                let mut final_resp = None;
                for hop in 0..=MAX_REDIRECTS {
                    let resp = agent.get(&current).call().map_err(|err| match err {
                        ureq::Error::Timeout(_) => HttpError::Timeout(req.timeout),
                        other => HttpError::Transport(other.to_string()),
                    })?;
                    let status = resp.status().as_u16();
                    if matches!(status, 301 | 302 | 303 | 307 | 308) {
                        if hop == MAX_REDIRECTS {
                            return Err(HttpError::Transport("too many redirects".to_owned()));
                        }
                        let loc = resp
                            .headers()
                            .get("location")
                            .and_then(|v| v.to_str().ok())
                            .ok_or_else(|| {
                                HttpError::Transport(format!("redirect {status} missing Location"))
                            })?;
                        current = resolve_redirect_url(&current, loc)?;
                        continue;
                    }
                    final_resp = Some(resp);
                    break;
                }
                final_resp.ok_or_else(|| HttpError::Transport("too many redirects".to_owned()))?
            }
            HttpMethod::Post { headers, body } => {
                let mut builder = agent
                    .post(&req.url)
                    .header("Content-Type", "application/json");
                for (name, value) in headers {
                    builder = builder.header(name.as_str(), value.as_str());
                }
                builder.send(body.as_slice()).map_err(|err| match err {
                    ureq::Error::Timeout(_) => HttpError::Timeout(req.timeout),
                    other => HttpError::Transport(other.to_string()),
                })?
            }
        };

        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            if matches!(req.method, HttpMethod::Post { .. }) {
                let err_body =
                    read_bounded_body(response.into_body().into_reader(), 4096).unwrap_or_default();
                if !err_body.is_empty() {
                    return Err(HttpError::HttpStatusBody {
                        status,
                        body: err_body,
                    });
                }
            }
            return Err(HttpError::HttpStatus(status));
        }

        let body = read_bounded_body(response.into_body().into_reader(), req.kind.max_bytes())?;
        Ok(HttpResponse {
            id: req.id,
            status,
            body,
        })
    }
}

fn execute_request(
    transport: &dyn HttpTransport,
    req: &HttpRequest,
) -> Result<HttpResponse, HttpError> {
    validate_https_url(&req.url)?;
    let response = transport.get(req)?;
    let max_bytes = req.kind.max_bytes();
    if response.body.len() > max_bytes {
        return Err(HttpError::BodyTooLarge { limit: max_bytes });
    }
    Ok(response)
}

struct WorkerHandle {
    tx_slot: Arc<std::sync::Mutex<Option<mpsc::Sender<HttpRequest>>>>,
    alive: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

/// On-demand HTTPS client owning at most one background worker thread (0 threads at rest).
pub struct HttpClient {
    transport: Arc<dyn HttpTransport>,
    idle_timeout: Duration,
    event_tx: calloop_channel::Sender<HttpEvent>,
    worker: Option<WorkerHandle>,
}

impl HttpClient {
    /// Creates an [`HttpClient`] using [`UreqTransport`] and the 60 s idle timeout.
    #[must_use]
    pub fn new(event_tx: calloop_channel::Sender<HttpEvent>) -> Self {
        Self::with_transport(event_tx, Arc::new(UreqTransport), IDLE_WORKER_TIMEOUT)
    }

    /// Creates an [`HttpClient`] with an injected [`HttpTransport`] and custom idle timeout.
    #[must_use]
    pub fn with_transport(
        event_tx: calloop_channel::Sender<HttpEvent>,
        transport: Arc<dyn HttpTransport>,
        idle_timeout: Duration,
    ) -> Self {
        Self {
            transport,
            idle_timeout,
            event_tx,
            worker: None,
        }
    }

    /// Returns `true` when the background worker thread is currently active.
    #[must_use]
    pub fn is_worker_alive(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.alive.load(Ordering::Acquire))
    }

    /// Submits an [`HttpRequest`], spawning the worker thread on demand if idle/absent.
    pub fn request(&mut self, req: HttpRequest) -> Result<(), HttpError> {
        if let Some(worker) = self.worker.as_ref()
            && let Ok(guard) = worker.tx_slot.lock()
            && let Some(ref tx) = *guard
            && tx.send(req.clone()).is_ok()
        {
            return Ok(());
        }

        // Clean up any previous finished worker before spawning a fresh one.
        if let Some(old) = self.worker.take() {
            if let Ok(mut guard) = old.tx_slot.lock() {
                *guard = None;
            }
            if old.join.is_finished() {
                let _ = old.join.join();
            }
        }

        let (req_tx, req_rx) = mpsc::channel::<HttpRequest>();
        req_tx
            .send(req)
            .map_err(|err| HttpError::WorkerUnavailable(err.to_string()))?;

        let tx_slot = Arc::new(std::sync::Mutex::new(Some(req_tx)));
        let worker_tx_slot = Arc::clone(&tx_slot);
        let alive = Arc::new(AtomicBool::new(true));
        let worker_alive = Arc::clone(&alive);
        let transport = Arc::clone(&self.transport);
        let event_tx = self.event_tx.clone();
        let idle_timeout = self.idle_timeout;

        let join = thread::Builder::new()
            .name("evoker-http".to_owned())
            .spawn(move || {
                loop {
                    match req_rx.recv_timeout(idle_timeout) {
                        Ok(next_req) => {
                            let id = next_req.id;
                            let result = execute_request(transport.as_ref(), &next_req);
                            if event_tx.send(HttpEvent { id, result }).is_err() {
                                break;
                            }
                        }
                        Err(_) => {
                            if let Ok(mut guard) = worker_tx_slot.lock() {
                                *guard = None;
                            }
                            while let Ok(next_req) = req_rx.try_recv() {
                                let id = next_req.id;
                                let result = execute_request(transport.as_ref(), &next_req);
                                if event_tx.send(HttpEvent { id, result }).is_err() {
                                    break;
                                }
                            }
                            break;
                        }
                    }
                }
                worker_alive.store(false, Ordering::Release);
            })
            .map_err(|err| HttpError::WorkerUnavailable(err.to_string()))?;

        self.worker = Some(WorkerHandle {
            tx_slot,
            alive,
            join,
        });
        Ok(())
    }
}

impl Drop for HttpClient {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            if let Ok(mut guard) = worker.tx_slot.lock() {
                *guard = None;
            }
            if worker.join.is_finished() {
                let _ = worker.join.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use calloop::channel as calloop_channel;

    use super::{
        HttpClient, HttpError, HttpEvent, HttpRequest, HttpResponse, HttpTransport,
        MAX_IMAGE_BODY_BYTES, MAX_JSON_BODY_BYTES, ResponseKind, read_bounded_body,
        validate_https_url,
    };

    #[derive(Clone)]
    enum MockOutcome {
        Ok(Vec<u8>),
        Timeout,
        Status(u16),
    }

    struct MockTransport {
        outcome: MockOutcome,
        calls: Arc<AtomicUsize>,
    }

    impl HttpTransport for MockTransport {
        fn get(&self, req: &HttpRequest) -> Result<HttpResponse, HttpError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            match &self.outcome {
                MockOutcome::Ok(body) => Ok(HttpResponse {
                    id: req.id,
                    status: 200,
                    body: body.clone(),
                }),
                MockOutcome::Timeout => Err(HttpError::Timeout(req.timeout)),
                MockOutcome::Status(code) => Err(HttpError::HttpStatus(*code)),
            }
        }
    }

    fn recv_event(
        rx: &calloop_channel::Channel<HttpEvent>,
        timeout: Duration,
    ) -> Option<HttpEvent> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Ok(ev) = rx.try_recv() {
                return Some(ev);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn url_validation_enforces_https_only() {
        assert!(validate_https_url("https://api.open-meteo.com/v1/forecast").is_ok());
        assert!(matches!(
            validate_https_url("http://example.com/a"),
            Err(HttpError::UnsupportedScheme(s)) if s == "http"
        ));
        assert!(matches!(
            validate_https_url("file:///etc/passwd"),
            Err(HttpError::UnsupportedScheme(s)) if s == "file"
        ));
        for bad in [
            "",
            "https://",
            "https://example.com/a\nb",
            "https://localhost/secret",
            "https://127.0.0.1/a",
            "https://10.0.0.1/a",
            "https://172.16.0.1/a",
            "https://192.168.1.1/a",
            "https://169.254.169.254/latest",
            "https://[::1]/a",
            "https://[::ffff:127.0.0.1]/a",
            "https://[fe80::1]/a",
        ] {
            assert!(
                matches!(validate_https_url(bad), Err(HttpError::InvalidUrl)),
                "{bad}"
            );
        }
        assert_eq!(
            super::resolve_redirect_url("https://cdn.example/a.png", "/b.png").as_deref(),
            Ok("https://cdn.example/b.png")
        );
        assert!(
            super::resolve_redirect_url("https://cdn.example/a", "http://cdn.example/b").is_err()
        );
        assert!(
            super::resolve_redirect_url("https://cdn.example/a", "https://127.0.0.1/b").is_err()
        );
    }

    #[test]
    fn bounded_body_reader_enforces_exact_cap() -> Result<(), HttpError> {
        let exact = read_bounded_body(Cursor::new(vec![b'a'; 16]), 16)?;
        assert_eq!(exact.len(), 16);

        let too_big = read_bounded_body(Cursor::new(vec![b'a'; 17]), 16);
        assert_eq!(too_big, Err(HttpError::BodyTooLarge { limit: 16 }));
        assert_eq!(ResponseKind::Json.max_bytes(), MAX_JSON_BODY_BYTES);
        assert_eq!(ResponseKind::Image.max_bytes(), MAX_IMAGE_BODY_BYTES);
        Ok(())
    }

    #[test]
    fn client_rejects_http_propagates_timeout_and_body_too_large() -> Result<(), HttpError> {
        let calls = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = calloop_channel::channel();
        let transport = Arc::new(MockTransport {
            outcome: MockOutcome::Ok(vec![b'x'; MAX_JSON_BODY_BYTES + 1]),
            calls: Arc::clone(&calls),
        });
        let mut client = HttpClient::with_transport(tx, transport, Duration::from_secs(2));

        // 1) Non-HTTPS URL rejected before touching transport.
        client.request(HttpRequest::json(1, "http://insecure.example/test"))?;
        let ev1 = recv_event(&rx, Duration::from_secs(1));
        assert!(matches!(
            ev1,
            Some(HttpEvent {
                id: 1,
                result: Err(HttpError::UnsupportedScheme(_))
            })
        ));
        assert_eq!(calls.load(Ordering::Relaxed), 0);

        // 2) Body exceeding JSON 512 KiB cap rejected.
        client.request(HttpRequest::json(2, "https://api.example/big.json"))?;
        let ev2 = recv_event(&rx, Duration::from_secs(1));
        assert_eq!(
            ev2,
            Some(HttpEvent {
                id: 2,
                result: Err(HttpError::BodyTooLarge {
                    limit: MAX_JSON_BODY_BYTES
                })
            })
        );

        // 3) Timeout propagated cleanly.
        let (tx_to, rx_to) = calloop_channel::channel();
        let timeout_transport = Arc::new(MockTransport {
            outcome: MockOutcome::Timeout,
            calls: Arc::new(AtomicUsize::new(0)),
        });
        let mut timeout_client =
            HttpClient::with_transport(tx_to, timeout_transport, Duration::from_secs(2));
        timeout_client.request(HttpRequest {
            id: 3,
            url: "https://api.example/slow".to_owned(),
            kind: ResponseKind::Json,
            timeout: Duration::from_millis(250),
            method: super::HttpMethod::Get,
        })?;
        let ev3 = recv_event(&rx_to, Duration::from_secs(1));
        assert_eq!(
            ev3,
            Some(HttpEvent {
                id: 3,
                result: Err(HttpError::Timeout(Duration::from_millis(250)))
            })
        );

        // 4) Non-2xx status error propagated cleanly.
        let (tx_st, rx_st) = calloop_channel::channel();
        let status_transport = Arc::new(MockTransport {
            outcome: MockOutcome::Status(404),
            calls: Arc::new(AtomicUsize::new(0)),
        });
        let mut status_client =
            HttpClient::with_transport(tx_st, status_transport, Duration::from_secs(2));
        status_client.request(HttpRequest::json(4, "https://api.example/missing"))?;
        let ev4 = recv_event(&rx_st, Duration::from_secs(1));
        assert_eq!(
            ev4,
            Some(HttpEvent {
                id: 4,
                result: Err(HttpError::HttpStatus(404))
            })
        );

        Ok(())
    }

    #[test]
    fn worker_spawns_on_demand_exits_after_idle_and_respawns_cleanly() -> Result<(), HttpError> {
        let calls = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = calloop_channel::channel();
        let transport = Arc::new(MockTransport {
            outcome: MockOutcome::Ok(br#"{"ok":true}"#.to_vec()),
            calls: Arc::clone(&calls),
        });
        let mut client = HttpClient::with_transport(tx, transport, Duration::from_millis(60));

        // Zero worker threads before first request.
        assert!(!client.is_worker_alive());

        // First request spawns worker and returns valid response.
        client.request(HttpRequest::json(10, "https://api.example/first"))?;
        let ev1 = recv_event(&rx, Duration::from_secs(1));
        assert_eq!(
            ev1,
            Some(HttpEvent {
                id: 10,
                result: Ok(HttpResponse {
                    id: 10,
                    status: 200,
                    body: br#"{"ok":true}"#.to_vec(),
                })
            })
        );

        // Wait past idle timeout; worker must exit cleanly.
        let deadline = Instant::now() + Duration::from_secs(1);
        while client.is_worker_alive() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !client.is_worker_alive(),
            "worker thread should exit after idle timeout"
        );

        // Subsequent request transparently respawns a fresh worker.
        client.request(HttpRequest::json(11, "https://api.example/second"))?;
        let ev2 = recv_event(&rx, Duration::from_secs(1));
        assert_eq!(
            ev2,
            Some(HttpEvent {
                id: 11,
                result: Ok(HttpResponse {
                    id: 11,
                    status: 200,
                    body: br#"{"ok":true}"#.to_vec(),
                })
            })
        );
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        Ok(())
    }
}
