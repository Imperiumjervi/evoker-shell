//! Non-blocking Unix domain socket IPC server (`$XDG_RUNTIME_DIR/evoker/ipc.sock`)
//! integrated into `calloop` via `calloop::generic::Generic` (`0` polling).

use std::fs;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process;
use std::time::Duration;

use calloop::{Interest, LoopHandle, Mode, PostAction, RegistrationToken, generic::Generic};
use evoker_core::{
    config::{ConfigError, resolve_runtime_dir},
    ipc::{IpcRequest, IpcResponse, decode_request, encode_request, encode_response},
};
use thiserror::Error;

/// Strict per-request line byte limit (`16 KiB`) to prevent OOM from malicious clients.
pub const MAX_IPC_REQUEST_BYTES: usize = 16 * 1024;

const CLIENT_IO_TIMEOUT: Duration = Duration::from_millis(250);
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);

/// Errors returned while initializing or registering the Unix IPC server.
#[derive(Debug, Error)]
pub enum IpcServerError {
    /// Could not resolve `$XDG_RUNTIME_DIR/evoker`.
    #[error(transparent)]
    Config(#[from] ConfigError),

    /// Another `evoker` daemon instance is already listening on `ipc.sock`.
    #[error("another evoker daemon is already running on `{socket_path}`")]
    AlreadyRunning { socket_path: PathBuf },

    /// Filesystem or socket setup failed.
    #[error("IPC server I/O error on `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// Failed registering the non-blocking `UnixListener` on `calloop`.
    #[error("failed registering IPC listener in event loop: {0}")]
    EventLoop(String),
}

/// RAII guard owning `ipc.sock` and `pid` cleanup upon daemon exit.
pub struct IpcServerGuard {
    socket_path: PathBuf,
    pid_path: PathBuf,
    token: Option<RegistrationToken>,
    cleaned: bool,
}

impl IpcServerGuard {
    /// Path to `$XDG_RUNTIME_DIR/evoker/ipc.sock`.
    #[allow(dead_code)]
    #[must_use]
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Path to `$XDG_RUNTIME_DIR/evoker/pid`.
    #[allow(dead_code)]
    #[must_use]
    pub fn pid_path(&self) -> &Path {
        &self.pid_path
    }

    /// Unregisters the `calloop` source (if still active) and removes `ipc.sock` and `pid`.
    pub fn shutdown<D>(&mut self, handle: &LoopHandle<'_, D>) {
        if let Some(token) = self.token.take() {
            handle.remove(token);
        }
        self.cleanup_files();
    }

    /// Removes `ipc.sock` and `pid` idempotently.
    pub fn cleanup_files(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        let _ = fs::remove_file(&self.socket_path);
        let _ = fs::remove_file(&self.pid_path);
    }
}

impl Drop for IpcServerGuard {
    fn drop(&mut self) {
        self.cleanup_files();
    }
}

/// Prepared non-blocking `UnixListener` ready to be inserted into a `calloop::EventLoop`.
pub struct IpcServer {
    listener: UnixListener,
    socket_path: PathBuf,
    pid_path: PathBuf,
}

impl IpcServer {
    /// Resolves `$XDG_RUNTIME_DIR/evoker` from `xdg_runtime_base` and binds `ipc.sock`.
    pub fn bind_in_xdg(xdg_runtime_base: Option<&Path>) -> Result<Self, IpcServerError> {
        let runtime_dir = resolve_runtime_dir(xdg_runtime_base)?;
        Self::bind_in_dir(&runtime_dir)
    }

    /// Creates `runtime_dir` (`0700`), probes any existing `ipc.sock` for a live daemon,
    /// binds a non-blocking `UnixListener` (`0600`), and writes `pid` (`0600`).
    pub fn bind_in_dir(runtime_dir: &Path) -> Result<Self, IpcServerError> {
        let mut dir_builder = fs::DirBuilder::new();
        dir_builder.recursive(true).mode(0o700);
        dir_builder
            .create(runtime_dir)
            .map_err(|source| IpcServerError::Io {
                path: runtime_dir.to_path_buf(),
                source,
            })?;
        fs::set_permissions(runtime_dir, fs::Permissions::from_mode(0o700)).map_err(|source| {
            IpcServerError::Io {
                path: runtime_dir.to_path_buf(),
                source,
            }
        })?;

        let socket_path = runtime_dir.join("ipc.sock");
        let pid_path = runtime_dir.join("pid");

        if fs::symlink_metadata(&socket_path).is_ok() {
            if probe_active_daemon(&socket_path) {
                return Err(IpcServerError::AlreadyRunning { socket_path });
            }
            match fs::remove_file(&socket_path) {
                Ok(()) => {}
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(IpcServerError::Io {
                        path: socket_path,
                        source,
                    });
                }
            }
        }

        let listener = UnixListener::bind(&socket_path).map_err(|source| IpcServerError::Io {
            path: socket_path.clone(),
            source,
        })?;

        if let Err(source) = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&socket_path);
            return Err(IpcServerError::Io {
                path: socket_path,
                source,
            });
        }

        if let Err(source) = listener.set_nonblocking(true) {
            let _ = fs::remove_file(&socket_path);
            return Err(IpcServerError::Io {
                path: socket_path,
                source,
            });
        }

        if let Err(source) = write_pid_file(&pid_path) {
            let _ = fs::remove_file(&socket_path);
            return Err(IpcServerError::Io {
                path: pid_path,
                source,
            });
        }

        Ok(Self {
            listener,
            socket_path,
            pid_path,
        })
    }

    /// Registers this `UnixListener` on `handle` using `calloop::generic::Generic` (`0` polling)
    /// and returns an [`IpcServerGuard`] that cleans up `ipc.sock` and `pid` on shutdown/drop.
    pub fn register<D, F>(
        self,
        handle: &LoopHandle<'_, D>,
        mut handler: F,
    ) -> Result<IpcServerGuard, IpcServerError>
    where
        D: 'static,
        F: FnMut(&mut D, IpcRequest) -> IpcResponse + 'static,
    {
        let Self {
            listener,
            socket_path,
            pid_path,
        } = self;

        let mut guard = IpcServerGuard {
            socket_path,
            pid_path,
            token: None,
            cleaned: false,
        };

        let generic = Generic::new(listener, Interest::READ, Mode::Level);
        let token = handle
            .insert_source(generic, move |_readiness, listener_wrapper, state| {
                loop {
                    match listener_wrapper.accept() {
                        Ok((stream, _addr)) => {
                            handle_client_connection(stream, |req| handler(state, req));
                        }
                        Err(ref err) if err.kind() == io::ErrorKind::WouldBlock => break,
                        Err(ref err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| IpcServerError::EventLoop(e.to_string()))?;

        guard.token = Some(token);
        Ok(guard)
    }
}

fn probe_active_daemon(socket_path: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket_path) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    if let Ok(ping_line) = encode_request(&IpcRequest::Ping) {
        let _ = stream.write_all(ping_line.as_bytes());
        let _ = stream.flush();
        let mut reply = [0_u8; 64];
        let _ = stream.read(&mut reply);
    }
    true
}

fn write_pid_file(pid_path: &Path) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(pid_path)?;
    fs::set_permissions(pid_path, fs::Permissions::from_mode(0o600))?;
    writeln!(file, "{}", process::id())?;
    file.flush()
}

fn handle_client_connection<F>(mut stream: UnixStream, mut handler: F)
where
    F: FnMut(IpcRequest) -> IpcResponse,
{
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));

    let response = read_and_dispatch(&stream, &mut handler);
    if let Ok(encoded) = encode_response(&response) {
        let _ = stream.write_all(encoded.as_bytes());
        let _ = stream.flush();
    }
}

fn read_and_dispatch<F>(stream: &UnixStream, handler: &mut F) -> IpcResponse
where
    F: FnMut(IpcRequest) -> IpcResponse,
{
    let mut raw = Vec::new();
    let cap = (MAX_IPC_REQUEST_BYTES + 1) as u64;
    let mut reader = BufReader::new(stream.take(cap));

    if let Err(err) = reader.read_until(b'\n', &mut raw) {
        return IpcResponse::error(format!("failed reading IPC request: {err}"));
    }

    if raw.len() > MAX_IPC_REQUEST_BYTES {
        return IpcResponse::error(format!(
            "IPC request exceeds maximum allowed size ({MAX_IPC_REQUEST_BYTES} bytes)"
        ));
    }

    let Ok(line_str) = std::str::from_utf8(&raw) else {
        return IpcResponse::error("IPC request is not valid UTF-8");
    };

    match decode_request(line_str) {
        Ok(request) => handler(request),
        Err(err) => IpcResponse::error(err.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use calloop::EventLoop;
    use evoker_core::{
        config::PaletteMode,
        ipc::{IpcRequest, IpcResponse, decode_response},
    };

    use super::{IpcServer, IpcServerError, MAX_IPC_REQUEST_BYTES};
    use crate::ipc_client::send_request_to_socket;

    static IPC_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard {
        root: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nanos = match SystemTime::now().duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_nanos(),
                Err(_) => 0,
            };
            let seq = IPC_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = PathBuf::from(format!(
                "/tmp/evoker-ipc-test-{label}-{}-{nanos}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&root);
            Self { root }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[derive(Default)]
    struct MockDaemon {
        quit: bool,
    }

    #[test]
    fn real_unix_socket_roundtrip_permissions_duplicate_detection_invalid_json_and_cleanup()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = TempDirGuard::new("server-client");
        let server = IpcServer::bind_in_xdg(Some(&tmp.root))?;

        let evoker_run_dir = tmp.root.join("evoker");
        let sock_path = evoker_run_dir.join("ipc.sock");
        let pid_path = evoker_run_dir.join("pid");

        // Verify strict 0700 directory and 0600 socket/pid permissions.
        let dir_mode = fs::metadata(&evoker_run_dir)?.permissions().mode() & 0o777;
        let sock_mode = fs::metadata(&sock_path)?.permissions().mode() & 0o777;
        let pid_mode = fs::metadata(&pid_path)?.permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(sock_mode, 0o600);
        assert_eq!(pid_mode, 0o600);
        assert_eq!(
            fs::read_to_string(&pid_path)?.trim(),
            process::id().to_string()
        );

        let mut event_loop: EventLoop<'static, MockDaemon> = EventLoop::try_new()?;
        let handle = event_loop.handle();
        let mut guard = server.register(&handle, |state, req| match req {
            IpcRequest::Ping => IpcResponse::pong(),
            IpcRequest::Status => IpcResponse::status(2, "/tmp/wall.png", PaletteMode::Auto),
            IpcRequest::Quit => {
                state.quit = true;
                IpcResponse::ok()
            }
            _ => IpcResponse::error("unsupported in mock"),
        })?;

        // Second daemon attempting to bind while the first is alive must abort with AlreadyRunning
        // without unlinking `ipc.sock`.
        let dup = IpcServer::bind_in_xdg(Some(&tmp.root));
        assert!(matches!(dup, Err(IpcServerError::AlreadyRunning { .. })));
        assert!(fs::symlink_metadata(&sock_path).is_ok());

        // Run client exchanges in a worker thread while `calloop` dispatches on the main thread.
        let sock_for_client = sock_path.clone();
        let client_thread = std::thread::spawn(move || -> Result<(), String> {
            let timeout = Duration::from_secs(5);

            // 1) Valid `ping` via `ipc_client`.
            let pong = send_request_to_socket(&sock_for_client, &IpcRequest::Ping, timeout)
                .map_err(|e| e.to_string())?;
            if pong != IpcResponse::pong() {
                return Err(format!("unexpected pong: {pong:?}"));
            }

            // 2) Raw invalid JSON returns clean `ok: false` error without crashing the daemon.
            {
                let mut raw = UnixStream::connect(&sock_for_client).map_err(|e| e.to_string())?;
                let _ = raw.set_read_timeout(Some(timeout));
                let _ = raw.set_write_timeout(Some(timeout));
                raw.write_all(b"{invalid json\n")
                    .map_err(|e| e.to_string())?;
                raw.flush().map_err(|e| e.to_string())?;
                let mut line = String::new();
                BufReader::new(&raw)
                    .read_line(&mut line)
                    .map_err(|e| e.to_string())?;
                let resp = decode_response(&line).map_err(|e| e.to_string())?;
                if resp.ok || resp.error.is_none() {
                    return Err(format!("expected error response, got {resp:?}"));
                }
            }

            // 3) Oversized >16 KiB line is rejected cleanly without OOM.
            {
                let mut raw = UnixStream::connect(&sock_for_client).map_err(|e| e.to_string())?;
                let _ = raw.set_read_timeout(Some(timeout));
                let _ = raw.set_write_timeout(Some(timeout));
                let mut huge = vec![b'a'; MAX_IPC_REQUEST_BYTES + 256];
                huge.push(b'\n');
                let _ = raw.write_all(&huge);
                let _ = raw.flush();
                let mut line = String::new();
                BufReader::new(&raw)
                    .read_line(&mut line)
                    .map_err(|e| e.to_string())?;
                let resp = decode_response(&line).map_err(|e| e.to_string())?;
                if resp.ok {
                    return Err("expected oversized request to fail".to_owned());
                }
            }

            // 4) `quit` returns `ok: true` and stops the daemon loop.
            let quit_resp = send_request_to_socket(&sock_for_client, &IpcRequest::Quit, timeout)
                .map_err(|e| e.to_string())?;
            if !quit_resp.ok {
                return Err("quit failed".to_owned());
            }

            Ok(())
        });

        let mut daemon = MockDaemon::default();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !daemon.quit && !client_thread.is_finished() && std::time::Instant::now() < deadline {
            event_loop.dispatch(Some(Duration::from_millis(50)), &mut daemon)?;
        }

        match client_thread.join() {
            Ok(Ok(())) => {}
            Ok(Err(msg)) => return Err(msg.into()),
            Err(_) => return Err("client thread panicked".into()),
        }

        // Clean shutdown removes both `ipc.sock` and `pid`.
        guard.shutdown(&handle);
        assert!(fs::symlink_metadata(&sock_path).is_err());
        assert!(fs::symlink_metadata(&pid_path).is_err());

        Ok(())
    }
}
