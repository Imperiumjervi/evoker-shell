//! Event-driven volume source (`AudioSource` trait + `libpulse-binding` backend / `NullAudioSource` stub).

use calloop::channel::{self, Channel, Sender};

/// Default label shown when no audio server or default sink is available.
pub const VOLUME_UNAVAILABLE_LABEL: &str = "VOL --";

/// Standard scroll-wheel volume step in percentage points.
pub const VOLUME_SCROLL_STEP_PERCENT: i8 = 5;

/// Upper bound when increasing volume via bar scroll (never drops an existing boost above 100%).
#[cfg(any(feature = "audio", test))]
pub const MAX_SCROLL_VOLUME_PERCENT: u8 = 100;

/// Control command sent to the active [`AudioSource`] backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioCommand {
    /// Adjusts default sink volume by `delta_percent` (e.g. `+5` or `-5`).
    AdjustVolume(i8),
    /// Sets default sink volume directly to an absolute percentage (`0..=100`).
    SetVolume(u8),
    /// Toggles mute on the default sink.
    ToggleMute,
    /// Switches the PulseAudio/PipeWire default output sink by internal sink name.
    SetDefaultSink(String),
    /// Re-queries the list of available output sinks.
    RefreshSinks,
}

/// Output sink reported by PulseAudio / `pipewire-pulse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSink {
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

/// Event delivered from an [`AudioSource`] to the main `calloop` loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioEvent {
    /// Updated default sink volume / mute state.
    Volume(VolumeState),
    /// Updated list of available output sinks.
    Sinks(Vec<AudioSink>),
}

/// Applies a signed percentage delta to `current_percent`, clamping to `[0, max(100, current)]`.
#[cfg(any(feature = "audio", test))]
#[must_use]
pub fn apply_volume_delta(current_percent: u8, delta_percent: i8) -> u8 {
    let ceiling = i16::from(current_percent.max(MAX_SCROLL_VOLUME_PERCENT));
    let next = (i16::from(current_percent) + i16::from(delta_percent)).clamp(0, ceiling);
    u8::try_from(next).unwrap_or(0)
}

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

/// Deduplicated volume and sink state cached for `bar_bottom` and `evoker:audio`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioState {
    state: VolumeState,
    label: String,
    sinks: Vec<AudioSink>,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            state: VolumeState::unavailable(),
            label: VOLUME_UNAVAILABLE_LABEL.to_owned(),
            sinks: Vec::new(),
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

    /// Replaces the cached sink list; returns `true` when the list changed.
    pub fn update_sinks(&mut self, next: Vec<AudioSink>) -> bool {
        if self.sinks == next {
            return false;
        }
        self.sinks = next;
        true
    }

    /// Current normalized default sink volume state.
    #[must_use]
    pub const fn volume(&self) -> VolumeState {
        self.state
    }

    /// Available output sinks reported by the audio server.
    #[must_use]
    pub fn sinks(&self) -> &[AudioSink] {
        &self.sinks
    }

    /// Current formatted volume label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

/// Lifecycle and control handle for a running [`AudioSource`]; shuts down cleanly without hanging.
pub struct AudioHandle {
    stop: Option<Box<dyn FnOnce() + Send>>,
    send_cmd: Option<Box<dyn Fn(AudioCommand) + Send>>,
}

impl AudioHandle {
    /// No-op handle for stub or mock backends.
    #[must_use]
    pub fn noop() -> Self {
        Self {
            stop: None,
            send_cmd: None,
        }
    }

    /// Creates a handle with both a command dispatcher and a one-shot shutdown callback.
    #[cfg(any(feature = "audio", test))]
    #[must_use]
    pub fn with_control(
        stop: impl FnOnce() + Send + 'static,
        send_cmd: impl Fn(AudioCommand) + Send + 'static,
    ) -> Self {
        Self {
            stop: Some(Box::new(stop)),
            send_cmd: Some(Box::new(send_cmd)),
        }
    }

    /// Sends a control command to the active audio backend (no-op if unavailable).
    pub fn send(&self, cmd: AudioCommand) {
        if let Some(ref send_cmd) = self.send_cmd {
            send_cmd(cmd);
        }
    }

    /// Adjusts default sink volume by `delta_percent`.
    pub fn adjust_volume(&self, delta_percent: i8) {
        self.send(AudioCommand::AdjustVolume(delta_percent));
    }

    /// Sets default sink volume directly to `percent` (`0..=100`).
    pub fn set_volume(&self, percent: u8) {
        self.send(AudioCommand::SetVolume(percent.min(100)));
    }

    /// Toggles mute on the default sink.
    pub fn toggle_mute(&self) {
        self.send(AudioCommand::ToggleMute);
    }

    /// Switches the default output sink to `name`.
    pub fn set_default_sink(&self, name: impl Into<String>) {
        self.send(AudioCommand::SetDefaultSink(name.into()));
    }

    /// Requests a fresh sink list from the audio server.
    pub fn refresh_sinks(&self) {
        self.send(AudioCommand::RefreshSinks);
    }

    /// Stops the audio backend thread (idempotent).
    pub fn shutdown(&mut self) {
        self.send_cmd = None;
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
    /// Starts delivering audio updates into `tx` and returns a shutdown handle.
    fn start(self: Box<Self>, tx: Sender<AudioEvent>) -> AudioHandle;
}

/// Creates a `calloop` channel and starts the provided [`AudioSource`].
#[must_use]
pub fn spawn_with(source: Box<dyn AudioSource>) -> (Channel<AudioEvent>, AudioHandle) {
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
pub fn spawn() -> (Channel<AudioEvent>, AudioHandle) {
    spawn_with(default_source())
}

/// Stub backend used when the `audio` feature is disabled (does not link `libpulse`).
#[cfg(not(feature = "audio"))]
pub struct NullAudioSource;

#[cfg(not(feature = "audio"))]
impl AudioSource for NullAudioSource {
    fn start(self: Box<Self>, tx: Sender<AudioEvent>) -> AudioHandle {
        let _ = tx.send(AudioEvent::Volume(VolumeState::unavailable()));
        let _ = tx.send(AudioEvent::Sinks(Vec::new()));
        AudioHandle::noop()
    }
}

/// Event-driven PulseAudio / `pipewire-pulse` backend (`0` polling).
#[cfg(feature = "audio")]
pub struct PulseAudioSource;

#[cfg(feature = "audio")]
impl AudioSource for PulseAudioSource {
    fn start(self: Box<Self>, tx: Sender<AudioEvent>) -> AudioHandle {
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

    use super::{
        AudioCommand, AudioEvent, AudioHandle, AudioSink, MAX_SCROLL_VOLUME_PERCENT, VolumeState,
        apply_volume_delta,
    };

    const BACKOFF_INITIAL: Duration = Duration::from_secs(1);
    const BACKOFF_MAX: Duration = Duration::from_secs(30);

    #[derive(Debug, Clone)]
    enum ControlMsg {
        StateChanged,
        Resync,
        Command(AudioCommand),
        Shutdown,
    }

    pub(super) fn spawn_pulse_thread(tx: Sender<AudioEvent>) -> AudioHandle {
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
                let _ = tx.send(AudioEvent::Volume(VolumeState::unavailable()));
                let _ = tx.send(AudioEvent::Sinks(Vec::new()));
                return AudioHandle::noop();
            }
        };

        let cmd_ctrl_tx = ctrl_tx.clone();
        AudioHandle::with_control(
            move || {
                stopped.store(true, Ordering::Release);
                let _ = ctrl_tx.send(ControlMsg::Shutdown);
                if let Some(handle) = thread {
                    let _ = handle.join();
                }
            },
            move |cmd| {
                let _ = cmd_ctrl_tx.send(ControlMsg::Command(cmd));
            },
        )
    }

    fn run_supervisor(
        tx: Sender<AudioEvent>,
        ctrl_tx: mpsc::Sender<ControlMsg>,
        ctrl_rx: mpsc::Receiver<ControlMsg>,
        stopped: Arc<AtomicBool>,
    ) {
        let last_sent = Arc::new(Mutex::new(None::<VolumeState>));
        let last_sinks = Arc::new(Mutex::new(None::<Vec<AudioSink>>));
        let default_sink_name = Arc::new(Mutex::new(None::<String>));
        let mut backoff = BACKOFF_INITIAL;
        let mut warned = false;

        while !stopped.load(Ordering::Acquire) {
            let outcome = run_single_session(
                &tx,
                &ctrl_tx,
                &ctrl_rx,
                &stopped,
                &last_sent,
                &last_sinks,
                &default_sink_name,
            );
            if outcome.shutdown || stopped.load(Ordering::Acquire) {
                break;
            }
            if outcome.was_ready {
                backoff = BACKOFF_INITIAL;
                warned = false;
            }
            send_dedup(&tx, &last_sent, VolumeState::unavailable());
            send_sinks_dedup(&tx, &last_sinks, Vec::new());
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
        tx: &Sender<AudioEvent>,
        ctrl_tx: &mpsc::Sender<ControlMsg>,
        ctrl_rx: &mpsc::Receiver<ControlMsg>,
        stopped: &Arc<AtomicBool>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
        last_sinks: &Arc<Mutex<Option<Vec<AudioSink>>>>,
        default_sink_name: &Arc<Mutex<Option<String>>>,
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
                                query_default_sink(&context, tx, last_sent, default_sink_name);
                                query_sinks(&context, tx, last_sinks, default_sink_name);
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
                        query_default_sink(&context, tx, last_sent, default_sink_name);
                        query_sinks(&context, tx, last_sinks, default_sink_name);
                    }
                    mainloop.unlock();
                }
                ControlMsg::Command(cmd) => {
                    mainloop.lock();
                    if context.get_state() == ContextState::Ready {
                        match cmd {
                            AudioCommand::RefreshSinks => {
                                query_default_sink(&context, tx, last_sent, default_sink_name);
                                query_sinks(&context, tx, last_sinks, default_sink_name);
                            }
                            AudioCommand::SetDefaultSink(ref sink_name) => {
                                let _ = context.set_default_sink(sink_name, |_| {});
                                let _ = ctrl_tx.send(ControlMsg::Resync);
                            }
                            other => apply_sink_command(&context, other),
                        }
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
        tx: &Sender<AudioEvent>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
        default_sink_name: &Arc<Mutex<Option<String>>>,
    ) {
        let tx_cb = tx.clone();
        let last_cb = Arc::clone(last_sent);
        let def_cb = Arc::clone(default_sink_name);
        let introspector = context.introspect();
        let _ = introspector.get_sink_info_by_name("@DEFAULT_SINK@", move |result| match result {
            ListResult::Item(info) => {
                if let Ok(mut guard) = def_cb.lock() {
                    *guard = info.name.as_deref().map(str::to_owned);
                }
                let avg = info.volume.avg();
                let percent = volume_to_percent(avg);
                let next = VolumeState {
                    percent: Some(percent),
                    muted: info.mute,
                };
                send_dedup(&tx_cb, &last_cb, next);
            }
            ListResult::Error => {
                if let Ok(mut guard) = def_cb.lock() {
                    *guard = None;
                }
                send_dedup(&tx_cb, &last_cb, VolumeState::unavailable());
            }
            ListResult::End => {}
        });
    }

    fn query_sinks(
        context: &Context,
        tx: &Sender<AudioEvent>,
        last_sinks: &Arc<Mutex<Option<Vec<AudioSink>>>>,
        default_sink_name: &Arc<Mutex<Option<String>>>,
    ) {
        let tx_cb = tx.clone();
        let last_cb = Arc::clone(last_sinks);
        let def_cb = Arc::clone(default_sink_name);
        let collected: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let introspector = context.introspect();
        let _ = introspector.get_sink_info_list(move |result| match result {
            ListResult::Item(info) => {
                let Some(name) = info.name.as_deref().filter(|s| !s.is_empty()) else {
                    return;
                };
                let description = info
                    .description
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(name)
                    .trim()
                    .to_owned();
                if let Ok(mut guard) = collected.lock() {
                    guard.push((name.to_owned(), description));
                }
            }
            ListResult::End => {
                let default_name = def_cb.lock().ok().and_then(|g| g.clone());
                let raw = collected.lock().map(|g| g.clone()).unwrap_or_default();
                let sinks: Vec<AudioSink> = raw
                    .into_iter()
                    .map(|(name, description)| AudioSink {
                        is_default: default_name.as_deref() == Some(name.as_str()),
                        name,
                        description,
                    })
                    .collect();
                send_sinks_dedup(&tx_cb, &last_cb, sinks);
            }
            ListResult::Error => {
                send_sinks_dedup(&tx_cb, &last_cb, Vec::new());
            }
        });
    }

    fn apply_sink_command(context: &Context, cmd: AudioCommand) {
        let introspector = context.introspect();
        let mut setter = context.introspect();
        let _ = introspector.get_sink_info_by_name("@DEFAULT_SINK@", move |result| {
            let ListResult::Item(info) = result else {
                return;
            };
            match cmd {
                AudioCommand::ToggleMute => {
                    let _ = setter.set_sink_mute_by_index(info.index, !info.mute, None);
                }
                AudioCommand::AdjustVolume(delta) => {
                    let cur = volume_to_percent(info.volume.avg());
                    let next_pct = apply_volume_delta(cur, delta);
                    let mut next_vol = info.volume;
                    next_vol.set(next_vol.len(), percent_to_volume(next_pct));
                    let _ = setter.set_sink_volume_by_index(info.index, &next_vol, None);
                }
                AudioCommand::SetVolume(pct) => {
                    let clamped = pct.min(MAX_SCROLL_VOLUME_PERCENT);
                    let mut next_vol = info.volume;
                    next_vol.set(next_vol.len(), percent_to_volume(clamped));
                    let _ = setter.set_sink_volume_by_index(info.index, &next_vol, None);
                }
                AudioCommand::SetDefaultSink(_) | AudioCommand::RefreshSinks => {}
            }
        });
    }

    fn percent_to_volume(percent: u8) -> Volume {
        let normal = f64::from(Volume::NORMAL.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let raw = ((f64::from(percent) / 100.0) * normal)
            .round()
            .clamp(0.0, f64::from(Volume::MAX.0)) as u32;
        Volume(raw)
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
        tx: &Sender<AudioEvent>,
        last_sent: &Arc<Mutex<Option<VolumeState>>>,
        next: VolumeState,
    ) {
        if let Ok(mut guard) = last_sent.lock() {
            if *guard == Some(next) {
                return;
            }
            *guard = Some(next);
        }
        let _ = tx.send(AudioEvent::Volume(next));
    }

    fn send_sinks_dedup(
        tx: &Sender<AudioEvent>,
        last_sinks: &Arc<Mutex<Option<Vec<AudioSink>>>>,
        next: Vec<AudioSink>,
    ) {
        if let Ok(mut guard) = last_sinks.lock() {
            if guard.as_ref() == Some(&next) {
                return;
            }
            *guard = Some(next.clone());
        }
        let _ = tx.send(AudioEvent::Sinks(next));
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
                Ok(ControlMsg::StateChanged | ControlMsg::Resync | ControlMsg::Command(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use calloop::EventLoop;
    use calloop::channel::{Event, Sender};

    use super::{
        AudioEvent, AudioHandle, AudioSink, AudioSource, AudioState, VolumeState, spawn_with,
    };

    struct MockAudioSource {
        events: Vec<AudioEvent>,
    }

    impl AudioSource for MockAudioSource {
        fn start(self: Box<Self>, tx: Sender<AudioEvent>) -> AudioHandle {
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
                AudioEvent::Volume(VolumeState::unavailable()),
                AudioEvent::Volume(VolumeState {
                    percent: Some(50),
                    muted: false,
                }),
                AudioEvent::Volume(VolumeState {
                    percent: Some(50),
                    muted: false,
                }),
                AudioEvent::Volume(VolumeState {
                    percent: Some(50),
                    muted: true,
                }),
                AudioEvent::Volume(VolumeState {
                    percent: Some(75),
                    muted: true,
                }),
                AudioEvent::Volume(VolumeState {
                    percent: Some(75),
                    muted: false,
                }),
                AudioEvent::Sinks(vec![AudioSink {
                    name: "alsa_output.hdmi".to_owned(),
                    description: "HDMI Audio".to_owned(),
                    is_default: true,
                }]),
            ],
        });

        let (rx, mut handle) = spawn_with(source);
        let Ok(mut event_loop) = EventLoop::<(AudioState, usize)>::try_new() else {
            return;
        };
        let insert_res = event_loop.handle().insert_source(rx, |ev, (), state| {
            if let Event::Msg(audio_ev) = ev {
                match audio_ev {
                    AudioEvent::Volume(vol) => {
                        if state.0.update(vol) {
                            state.1 += 1;
                        }
                    }
                    AudioEvent::Sinks(sinks) => {
                        let _ = state.0.update_sinks(sinks);
                    }
                }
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
        assert_eq!(data.0.sinks().len(), 1);
        assert_eq!(data.0.sinks()[0].description, "HDMI Audio");
    }

    #[test]
    fn volume_delta_clamps_and_control_handle_dispatches_commands() {
        use std::sync::{Arc, Mutex};

        use super::{AudioCommand, apply_volume_delta};

        assert_eq!(apply_volume_delta(50, 5), 55);
        assert_eq!(apply_volume_delta(98, 5), 100);
        assert_eq!(apply_volume_delta(2, -5), 0);
        assert_eq!(apply_volume_delta(120, -5), 115);
        assert_eq!(apply_volume_delta(120, 5), 120);

        let recorded = Arc::new(Mutex::new(Vec::new()));
        let rec_cb = Arc::clone(&recorded);
        let mut handle = AudioHandle::with_control(
            || {},
            move |cmd| {
                if let Ok(mut g) = rec_cb.lock() {
                    g.push(cmd);
                }
            },
        );
        handle.adjust_volume(5);
        handle.adjust_volume(-5);
        handle.set_volume(80);
        handle.toggle_mute();
        handle.set_default_sink("sink.1");
        handle.refresh_sinks();
        handle.shutdown();
        handle.toggle_mute();

        let items = recorded.lock().map(|g| g.clone()).unwrap_or_default();
        assert_eq!(
            items,
            vec![
                AudioCommand::AdjustVolume(5),
                AudioCommand::AdjustVolume(-5),
                AudioCommand::SetVolume(80),
                AudioCommand::ToggleMute,
                AudioCommand::SetDefaultSink("sink.1".to_owned()),
                AudioCommand::RefreshSinks,
            ]
        );
    }
}
