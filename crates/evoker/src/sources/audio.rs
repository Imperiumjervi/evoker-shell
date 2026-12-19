//! Event-driven volume source (`AudioSource` trait + `libpulse-binding` backend / `NullAudioSource` stub).

use calloop::channel::{self, Channel, Sender};

/// Default label shown when no audio server or default sink is available.
pub const VOLUME_UNAVAILABLE_LABEL: &str = "VOL --";

/// Normalized volume state for the default output sink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VolumeState {
    pub percent: Option<u8>,
    pub muted: bool,
}

impl VolumeState {
    /// Represents an unavailable audio backend or missing default sink.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            percent: None,
            muted: false,
        }
    }

    /// Formats the compact TUI volume label: `"VOL --"`, `"MUTE"`, or `"VOL <n>%"`.
    #[must_use]
    pub fn format_label(self) -> String {
        match self.percent {
            None => VOLUME_UNAVAILABLE_LABEL.to_owned(),
            Some(_) if self.muted => "MUTE".to_owned(),
            Some(pct) => format!("VOL {pct}%"),
        }
    }
}

/// Deduplicated volume state cached for `bar_bottom`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioState {
    state: VolumeState,
    label: String,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            state: VolumeState::unavailable(),
            label: VOLUME_UNAVAILABLE_LABEL.to_owned(),
        }
    }
}

impl AudioState {
    /// Applies a new [`VolumeState`]; returns `true` only when the rendered label changes.
    pub fn update(&mut self, next: VolumeState) -> bool {
        if self.state == next {
            return false;
        }
        self.state = next;
        let next_label = next.format_label();
        if self.label == next_label {
            return false;
        }
        self.label = next_label;
        true
    }

    /// Current formatted volume label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

/// Lifecycle handle for a running [`AudioSource`]; shuts down cleanly without hanging.
pub struct AudioHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
}

impl AudioHandle {
    /// No-op handle for stub or mock backends.
    #[must_use]
    pub fn noop() -> Self {
        Self { stop: None }
    }

    /// Creates a handle that runs `stop` once on shutdown or drop.
    #[cfg(feature = "audio")]
    #[must_use]
    pub fn with_shutdown(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            stop: Some(Box::new(stop)),
        }
    }

    /// Stops the audio backend thread (idempotent).
    pub fn shutdown(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
    }
}

impl Drop for AudioHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Pluggable audio source interface (event-driven PulseAudio in production, mockable in tests).
pub trait AudioSource: Send {
    /// Starts delivering volume updates into `tx` and returns a shutdown handle.
    fn start(self: Box<Self>, tx: Sender<VolumeState>) -> AudioHandle;
}

/// Creates a `calloop` channel and starts the provided [`AudioSource`].
#[must_use]
pub fn spawn_with(source: Box<dyn AudioSource>) -> (Channel<VolumeState>, AudioHandle) {
    let (tx, rx) = channel::channel();
    let handle = source.start(tx);
    (rx, handle)
}

/// Returns the default compiled audio source (`PulseAudioSource` with feature `audio`,
/// otherwise `NullAudioSource`).
#[must_use]
pub fn default_source() -> Box<dyn AudioSource> {
    #[cfg(feature = "audio")]
    {
        Box::new(PulseAudioSource)
    }
    #[cfg(not(feature = "audio"))]
    {
        Box::new(NullAudioSource)
    }
}

/// Spawns the default compiled audio source bridged to `calloop`.
#[must_use]
pub fn spawn() -> (Channel<VolumeState>, AudioHandle) {
    spawn_with(default_source())
}

/// Stub backend used when the `audio` feature is disabled (does not link `libpulse`).
#[cfg(not(feature = "audio"))]
pub struct NullAudioSource;

#[cfg(not(feature = "audio"))]
impl AudioSource for NullAudioSource {
    fn start(self: Box<Self>, tx: Sender<VolumeState>) -> AudioHandle {
        let _ = tx.send(VolumeState::unavailable());
        AudioHandle::noop()
    }
}

/// Event-driven PulseAudio / `pipewire-pulse` backend (`0` polling).
#[cfg(feature = "audio")]
pub struct PulseAudioSource;

#[cfg(feature = "audio")]
impl AudioSource for PulseAudioSource {
    fn start(self: Box<Self>, tx: Sender<VolumeState>) -> AudioHandle {
        pulse::spawn_pulse_thread(tx)
    }
}

#[cfg(feature = "audio")]
mod pulse {
    use std::io::{self, Write as _};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread;
    use std::time::Duration;

    use calloop::channel::Sender;
    use libpulse_binding::callbacks::ListResult;
    use libpulse_binding::context::subscribe::{Facility, InterestMaskSet};
    use libpulse_binding::context::{Context, FlagSet, State as ContextState};
    use libpulse_binding::mainloop::threaded::Mainloop;
    use libpulse_binding::volume::Volume;

    use super::{AudioHandle, VolumeState};

    const BACKOFF_INITIAL: Duration = Duration::from_secs(1);
    const BACKOFF_MAX: Duration = Duration::from_secs(30);

    #[derive(Debug, Clone, Copy)]
    enum ControlMsg {
        StateChanged,
        Resync,
        Shutdown,
    }

    pub(super) fn spawn_pulse_thread(tx: Sender<VolumeState>) -> AudioHandle {
        let stopped = Arc::new(AtomicBool::new(false));
        let (ctrl_tx, ctrl_rx) = mpsc::channel::<ControlMsg>();

        let worker_tx = tx.clone();
        let worker_stopped = Arc::clone(&stopped);
        let worker_ctrl_tx = ctrl_tx.clone();
        let thread = match thread::Builder::new()
            .name("evoker-audio".to_owned())
            .spawn(move || {
                run_supervisor(worker_tx, worker_ctrl_tx, ctrl_rx, worker_stopped);
            }) {
            Ok(handle) => Some(handle),
            Err(err) => {
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: failed to spawn audio thread ({err}); volume unavailable",
                    evoker_core::APP_ID
                );
                let _ = tx.send(VolumeState::unavailable());
                return AudioHandle::noop();
            }
        };

        AudioHandle::with_shutdown(move || {
            stopped.store(true, Ordering::Release);
            let _ = ctrl_tx.send(ControlMsg::Shutdown);
            if let Some(handle) = thread {
                let _ = handle.join();
            }
        })
    }

    fn run_supervisor(
        tx: Sender<VolumeState>,
        ctrl_tx: mpsc::Sender<ControlMsg>,
        ctrl_rx: mpsc::Receiver<ControlMsg>,
        stopped: Arc<AtomicBool>,
    ) {
        let last_sent = Arc::new(Mutex::new(None::<VolumeState>));
        let mut backoff = BACKOFF_INITIAL;
        let mut warned = false;

        while !stopped.load(Ordering::Acquire) {
            let outcome = run_single_session(&tx, &ctrl_tx, &ctrl_rx, &stopped, &last_sent);
            if outcome.shutdown || stopped.load(Ordering::Acquire) {
                break;
            }
            if outcome.was_ready {
                backoff = BACKOFF_INITIAL;
                warned = false;
            }
            send_dedup(&tx, &last_sent, VolumeState::unavailable());
            if !warned {
                warned = true;
                let _ = writeln!(
                    io::stderr(),
                    "{}: warning: PulseAudio/pipewire-pulse unavailable; showing `{}` and retrying with backoff",
                    evoker_core::APP_ID,
                    super::VOLUME_UNAVAILABLE_LABEL
                );
            }

            if wait_backoff(&ctrl_rx, backoff, &stopped) {
                break;
            }
            backoff = (backoff.saturating_mul(2)).min(BACKOFF_MAX);
        }
    }

    struct SessionOutcome {
        was_ready: bool,
        shutdown: bool,
    }

    fn run_single_session(
        tx: &Sender<VolumeState>,
        ctrl_tx: &mpsc::Sender<ControlMsg>,
        ctrl_rx: &mpsc::Receiver<ControlMsg>,
        stopped: &Arc<AtomicBool>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
    ) -> SessionOutcome {
        let Some(mut mainloop) = Mainloop::new() else {
            return SessionOutcome {
                was_ready: false,
                shutdown: false,
            };
        };
        let Some(mut context) = Context::new(&mainloop, evoker_core::APP_ID) else {
            return SessionOutcome {
                was_ready: false,
                shutdown: false,
            };
        };

        let state_tx = ctrl_tx.clone();
        context.set_state_callback(Some(Box::new(move || {
            let _ = state_tx.send(ControlMsg::StateChanged);
        })));

        if context.connect(None, FlagSet::NOFLAGS, None).is_err() {
            context.set_state_callback(None);
            return SessionOutcome {
                was_ready: false,
                shutdown: false,
            };
        }

        if mainloop.start().is_err() {
            context.set_state_callback(None);
            return SessionOutcome {
                was_ready: false,
                shutdown: false,
            };
        }

        let mut was_ready = false;
        let mut shutdown = false;

        while !stopped.load(Ordering::Acquire) {
            let msg = match ctrl_rx.recv() {
                Ok(msg) => msg,
                Err(_) => {
                    shutdown = true;
                    break;
                }
            };

            match msg {
                ControlMsg::Shutdown => {
                    shutdown = true;
                    break;
                }
                ControlMsg::StateChanged => {
                    mainloop.lock();
                    let state = context.get_state();
                    match state {
                        ContextState::Ready => {
                            if !was_ready {
                                was_ready = true;
                                let sub_tx = ctrl_tx.clone();
                                context.set_subscribe_callback(Some(Box::new(
                                    move |facility, _op, _idx| {
                                        if matches!(
                                            facility,
                                            Some(Facility::Sink | Facility::Server)
                                        ) {
                                            let _ = sub_tx.send(ControlMsg::Resync);
                                        }
                                    },
                                )));
                                context.subscribe(
                                    InterestMaskSet::SINK | InterestMaskSet::SERVER,
                                    |_| {},
                                );
                                query_default_sink(&context, tx, last_sent);
                            }
                            mainloop.unlock();
                        }
                        ContextState::Failed | ContextState::Terminated => {
                            mainloop.unlock();
                            break;
                        }
                        _ => {
                            mainloop.unlock();
                        }
                    }
                }
                ControlMsg::Resync => {
                    mainloop.lock();
                    if context.get_state() == ContextState::Ready {
                        query_default_sink(&context, tx, last_sent);
                    }
                    mainloop.unlock();
                }
            }
        }

        mainloop.lock();
        context.set_subscribe_callback(None);
        context.set_state_callback(None);
        context.disconnect();
        mainloop.unlock();
        mainloop.stop();

        SessionOutcome {
            was_ready,
            shutdown,
        }
    }

    fn query_default_sink(
        context: &Context,
        tx: &Sender<VolumeState>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
    ) {
        let tx_cb = tx.clone();
        let last_cb = Arc::clone(last_sent);
        let introspector = context.introspect();
        let _ = introspector.get_sink_info_by_name("@DEFAULT_SINK@", move |result| match result {
            ListResult::Item(info) => {
                let avg = info.volume.avg();
                let percent = volume_to_percent(avg);
                let next = VolumeState {
                    percent: Some(percent),
                    muted: info.mute,
                };
                send_dedup(&tx_cb, &last_cb, next);
            }
            ListResult::Error => {
                send_dedup(&tx_cb, &last_cb, VolumeState::unavailable());
            }
            ListResult::End => {}
        });
    }

    fn volume_to_percent(vol: Volume) -> u8 {
        let normal = f64::from(Volume::NORMAL.0);
        if normal <= 0.0 {
            return 0;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pct = ((f64::from(vol.0) / normal) * 100.0)
            .round()
            .clamp(0.0, 200.0) as u8;
        pct
    }

    fn send_dedup(
        tx: &Sender<VolumeState>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
        next: VolumeState,
    ) {
        if let Ok(mut guard) = last_sent.lock() {
            if *guard == Some(next) {
                return;
            }
            *guard = Some(next);
        }
        let _ = tx.send(next);
    }

    fn wait_backoff(
        ctrl_rx: &mpsc::Receiver<ControlMsg>,
        delay: Duration,
        stopped: &Arc<AtomicBool>,
    ) -> bool {
        let deadline = std::time::Instant::now() + delay;
        loop {
            if stopped.load(Ordering::Acquire) {
                return true;
            }
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return false;
            };
            match ctrl_rx.recv_timeout(remaining) {
                Ok(ControlMsg::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return true;
                }
                Ok(ControlMsg::StateChanged | ControlMsg::Resync) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use calloop::EventLoop;
    use calloop::channel::{Event, Sender};

    use super::{AudioHandle, AudioSource, AudioState, VolumeState, spawn_with};

    struct MockAudioSource {
        events: Vec<VolumeState>,
    }

    impl AudioSource for MockAudioSource {
        fn start(self: Box<Self>, tx: Sender<VolumeState>) -> AudioHandle {
            for ev in self.events {
                let _ = tx.send(ev);
            }
            AudioHandle::noop()
        }
    }

    #[test]
    fn formats_normal_muted_and_unavailable_states() {
        assert_eq!(VolumeState::unavailable().format_label(), "VOL --");
        assert_eq!(
            VolumeState {
                percent: Some(65),
                muted: false,
            }
            .format_label(),
            "VOL 65%"
        );
        assert_eq!(
            VolumeState {
                percent: Some(65),
                muted: true,
            }
            .format_label(),
            "MUTE"
        );
        assert_eq!(
            VolumeState {
                percent: None,
                muted: true,
            }
            .format_label(),
            "VOL --"
        );
    }

    #[test]
    fn mock_audio_source_delivers_events_and_deduplicates_redraws() {
        let source = Box::new(MockAudioSource {
            events: vec![
                VolumeState::unavailable(),
                VolumeState {
                    percent: Some(50),
                    muted: false,
                },
                VolumeState {
                    percent: Some(50),
                    muted: false,
                },
                VolumeState {
                    percent: Some(50),
                    muted: true,
                },
                VolumeState {
                    percent: Some(75),
                    muted: true,
                },
                VolumeState {
                    percent: Some(75),
                    muted: false,
                },
            ],
        });

        let (rx, mut handle) = spawn_with(source);
        let Ok(mut event_loop) = EventLoop::<(AudioState, usize)>::try_new() else {
            return;
        };
        let insert_res = event_loop.handle().insert_source(rx, |ev, (), state| {
            if let Event::Msg(vol) = ev
                && state.0.update(vol)
            {
                state.1 += 1;
            }
        });
        assert!(insert_res.is_ok());

        let mut data = (AudioState::default(), 0usize);
        let _ = event_loop.dispatch(Some(std::time::Duration::from_millis(10)), &mut data);
        handle.shutdown();

        // Transitions that changed the rendered label:
        // "VOL --" (no change) -> "VOL 50%" (1) -> "VOL 50%" (dup)
        // -> "MUTE" (2) -> "MUTE" (muted pct change, same label) -> "VOL 75%" (3).
        assert_eq!(data.1, 3);
        assert_eq!(data.0.label(), "VOL 75%");
    }
}
