//! `libpulse-binding` event-driven PulseAudio/PipeWire supervisor backend.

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
    AudioCommand, AudioEvent, AudioHandle, AudioInput, AudioSink, MAX_MIC_VOLUME_PERCENT,
    MAX_SCROLL_VOLUME_PERCENT, VolumeState, apply_bounded_volume_delta, apply_volume_delta,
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

struct PulseDedupState {
    last_sent: Arc<Mutex<Option<VolumeState>>>,
    last_sinks: Arc<Mutex<Option<Vec<AudioSink>>>>,
    default_sink_name: Arc<Mutex<Option<String>>>,
    last_mic: Arc<Mutex<Option<VolumeState>>>,
    last_sources: Arc<Mutex<Option<Vec<AudioInput>>>>,
    default_source_name: Arc<Mutex<Option<String>>>,
    real_source_indices: Arc<Mutex<Vec<u32>>>,
    last_mic_capturing: Arc<Mutex<Option<bool>>>,
}

impl Default for PulseDedupState {
    fn default() -> Self {
        Self {
            last_sent: Arc::new(Mutex::new(None)),
            last_sinks: Arc::new(Mutex::new(None)),
            default_sink_name: Arc::new(Mutex::new(None)),
            last_mic: Arc::new(Mutex::new(None)),
            last_sources: Arc::new(Mutex::new(None)),
            default_source_name: Arc::new(Mutex::new(None)),
            real_source_indices: Arc::new(Mutex::new(Vec::new())),
            last_mic_capturing: Arc::new(Mutex::new(None)),
        }
    }
}

fn run_supervisor(
    tx: Sender<AudioEvent>,
    ctrl_tx: mpsc::Sender<ControlMsg>,
    ctrl_rx: mpsc::Receiver<ControlMsg>,
    stopped: Arc<AtomicBool>,
) {
    let dedup = PulseDedupState::default();
    let mut backoff = BACKOFF_INITIAL;
    let mut warned = false;

    while !stopped.load(Ordering::Acquire) {
        let outcome = run_single_session(&tx, &ctrl_tx, &ctrl_rx, &stopped, &dedup);
        if outcome.shutdown || stopped.load(Ordering::Acquire) {
            break;
        }
        if outcome.was_ready {
            backoff = BACKOFF_INITIAL;
            warned = false;
        }
        if let Ok(mut indices) = dedup.real_source_indices.lock() {
            indices.clear();
        }
        send_dedup(&tx, &dedup.last_sent, VolumeState::unavailable());
        send_sinks_dedup(&tx, &dedup.last_sinks, Vec::new());
        send_mic_dedup(&tx, &dedup.last_mic, VolumeState::unavailable());
        send_sources_dedup(&tx, &dedup.last_sources, Vec::new());
        send_capturing_dedup(&tx, &dedup.last_mic_capturing, false);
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
    dedup: &PulseDedupState,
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
                                        Some(
                                            Facility::Sink
                                                | Facility::Source
                                                | Facility::SourceOutput
                                                | Facility::Server
                                        )
                                    ) {
                                        let _ = sub_tx.send(ControlMsg::Resync);
                                    }
                                },
                            )));
                            context.subscribe(
                                InterestMaskSet::SINK
                                    | InterestMaskSet::SOURCE
                                    | InterestMaskSet::SOURCE_OUTPUT
                                    | InterestMaskSet::SERVER,
                                |_| {},
                            );
                            resync_all(&context, tx, dedup);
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
                    resync_all(&context, tx, dedup);
                }
                mainloop.unlock();
            }
            ControlMsg::Command(cmd) => {
                mainloop.lock();
                if context.get_state() == ContextState::Ready {
                    match cmd {
                        AudioCommand::RefreshSinks => {
                            resync_all(&context, tx, dedup);
                        }
                        AudioCommand::SetDefaultSink(ref sink_name) => {
                            let _ = context.set_default_sink(sink_name, |_| {});
                            let _ = ctrl_tx.send(ControlMsg::Resync);
                        }
                        AudioCommand::SetDefaultSource(ref source_name) => {
                            let _ = context.set_default_source(source_name, |_| {});
                            let _ = ctrl_tx.send(ControlMsg::Resync);
                        }
                        AudioCommand::AdjustMicVolume(_)
                        | AudioCommand::SetMicVolume(_)
                        | AudioCommand::ToggleMicMute => apply_source_command(&context, cmd),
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
            AudioCommand::SetDefaultSink(_)
            | AudioCommand::RefreshSinks
            | AudioCommand::AdjustMicVolume(_)
            | AudioCommand::SetMicVolume(_)
            | AudioCommand::ToggleMicMute
            | AudioCommand::SetDefaultSource(_) => {}
        }
    });
}

fn resync_all(context: &Context, tx: &Sender<AudioEvent>, dedup: &PulseDedupState) {
    query_default_sink(context, tx, &dedup.last_sent, &dedup.default_sink_name);
    query_sinks(context, tx, &dedup.last_sinks, &dedup.default_sink_name);
    query_default_source(context, tx, &dedup.last_mic, &dedup.default_source_name);
    query_sources(
        context,
        tx,
        &dedup.last_sources,
        &dedup.default_source_name,
        &dedup.real_source_indices,
    );
    query_source_outputs(
        context,
        tx,
        &dedup.real_source_indices,
        &dedup.last_mic_capturing,
    );
}

fn query_default_source(
    context: &Context,
    tx: &Sender<AudioEvent>,
    last_mic: &Arc<Mutex<Option<VolumeState>>>,
    default_source_name: &Arc<Mutex<Option<String>>>,
) {
    let tx_cb = tx.clone();
    let last_cb = Arc::clone(last_mic);
    let def_cb = Arc::clone(default_source_name);
    let introspector = context.introspect();
    let _ = introspector.get_source_info_by_name("@DEFAULT_SOURCE@", move |result| match result {
        ListResult::Item(info) => {
            if info.monitor_of_sink.is_some() {
                if let Ok(mut guard) = def_cb.lock() {
                    *guard = None;
                }
                send_mic_dedup(&tx_cb, &last_cb, VolumeState::unavailable());
                return;
            }
            if let Ok(mut guard) = def_cb.lock() {
                *guard = info.name.as_deref().map(str::to_owned);
            }
            let percent = volume_to_percent(info.volume.avg()).min(MAX_MIC_VOLUME_PERCENT);
            send_mic_dedup(
                &tx_cb,
                &last_cb,
                VolumeState {
                    percent: Some(percent),
                    muted: info.mute,
                },
            );
        }
        ListResult::Error => {
            if let Ok(mut guard) = def_cb.lock() {
                *guard = None;
            }
            send_mic_dedup(&tx_cb, &last_cb, VolumeState::unavailable());
        }
        ListResult::End => {}
    });
}

fn query_sources(
    context: &Context,
    tx: &Sender<AudioEvent>,
    last_sources: &Arc<Mutex<Option<Vec<AudioInput>>>>,
    default_source_name: &Arc<Mutex<Option<String>>>,
    real_source_indices: &Arc<Mutex<Vec<u32>>>,
) {
    let tx_cb = tx.clone();
    let last_cb = Arc::clone(last_sources);
    let def_cb = Arc::clone(default_source_name);
    let idx_cb = Arc::clone(real_source_indices);
    let collected: Arc<Mutex<Vec<(u32, String, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let introspector = context.introspect();
    let _ = introspector.get_source_info_list(move |result| match result {
        ListResult::Item(info) => {
            if info.monitor_of_sink.is_some() {
                return;
            }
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
                guard.push((info.index, name.to_owned(), description));
            }
        }
        ListResult::End => {
            let default_name = def_cb.lock().ok().and_then(|g| g.clone());
            let raw = collected.lock().map(|g| g.clone()).unwrap_or_default();
            if let Ok(mut indices) = idx_cb.lock() {
                indices.clear();
                indices.extend(raw.iter().map(|(idx, _, _)| *idx));
            }
            let sources: Vec<AudioInput> = raw
                .into_iter()
                .map(|(_, name, description)| AudioInput {
                    is_default: default_name.as_deref() == Some(name.as_str()),
                    name,
                    description,
                })
                .collect();
            send_sources_dedup(&tx_cb, &last_cb, sources);
        }
        ListResult::Error => {
            if let Ok(mut indices) = idx_cb.lock() {
                indices.clear();
            }
            send_sources_dedup(&tx_cb, &last_cb, Vec::new());
        }
    });
}

fn query_source_outputs(
    context: &Context,
    tx: &Sender<AudioEvent>,
    real_source_indices: &Arc<Mutex<Vec<u32>>>,
    last_capturing: &Arc<Mutex<Option<bool>>>,
) {
    let tx_cb = tx.clone();
    let idx_cb = Arc::clone(real_source_indices);
    let last_cb = Arc::clone(last_capturing);
    let active = Arc::new(AtomicBool::new(false));
    let introspector = context.introspect();
    let _ = introspector.get_source_output_info_list(move |result| match result {
        ListResult::Item(info) => {
            if info.corked {
                return;
            }
            let is_real_mic = idx_cb
                .lock()
                .map(|g| g.contains(&info.source))
                .unwrap_or(false);
            if is_real_mic {
                active.store(true, Ordering::Relaxed);
            }
        }
        ListResult::End => {
            send_capturing_dedup(&tx_cb, &last_cb, active.load(Ordering::Relaxed));
        }
        ListResult::Error => {
            send_capturing_dedup(&tx_cb, &last_cb, false);
        }
    });
}

fn apply_source_command(context: &Context, cmd: AudioCommand) {
    let introspector = context.introspect();
    let mut setter = context.introspect();
    let _ = introspector.get_source_info_by_name("@DEFAULT_SOURCE@", move |result| {
        let ListResult::Item(info) = result else {
            return;
        };
        if info.monitor_of_sink.is_some() {
            return;
        }
        match cmd {
            AudioCommand::ToggleMicMute => {
                let _ = setter.set_source_mute_by_index(info.index, !info.mute, None);
            }
            AudioCommand::AdjustMicVolume(delta) => {
                let cur = volume_to_percent(info.volume.avg()).min(MAX_MIC_VOLUME_PERCENT);
                let next_pct = apply_bounded_volume_delta(cur, delta, MAX_MIC_VOLUME_PERCENT);
                let mut next_vol = info.volume;
                next_vol.set(next_vol.len(), percent_to_volume(next_pct));
                let _ = setter.set_source_volume_by_index(info.index, &next_vol, None);
            }
            AudioCommand::SetMicVolume(pct) => {
                let clamped = pct.min(MAX_MIC_VOLUME_PERCENT);
                let mut next_vol = info.volume;
                next_vol.set(next_vol.len(), percent_to_volume(clamped));
                let _ = setter.set_source_volume_by_index(info.index, &next_vol, None);
            }
            _ => {}
        }
    });
}

fn send_mic_dedup(
    tx: &Sender<AudioEvent>,
    last: &Arc<Mutex<Option<VolumeState>>>,
    next: VolumeState,
) {
    if let Ok(mut guard) = last.lock() {
        if *guard == Some(next) {
            return;
        }
        *guard = Some(next);
    }
    let _ = tx.send(AudioEvent::MicVolume(next));
}

fn send_sources_dedup(
    tx: &Sender<AudioEvent>,
    last: &Arc<Mutex<Option<Vec<AudioInput>>>>,
    next: Vec<AudioInput>,
) {
    if let Ok(mut guard) = last.lock() {
        if guard.as_ref() == Some(&next) {
            return;
        }
        *guard = Some(next.clone());
    }
    let _ = tx.send(AudioEvent::Sources(next));
}

fn send_capturing_dedup(tx: &Sender<AudioEvent>, last: &Arc<Mutex<Option<bool>>>, next: bool) {
    if let Ok(mut guard) = last.lock() {
        if *guard == Some(next) {
            return;
        }
        *guard = Some(next);
    }
    let _ = tx.send(AudioEvent::MicCapturing(next));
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
