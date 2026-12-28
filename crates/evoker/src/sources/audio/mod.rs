//! Event-driven volume source (`AudioSource` trait + `libpulse-binding` backend / `NullAudioSource` stub).

use calloop::channel::{self, Channel, Sender};

/// Default label shown when no audio server or default sink is available.
pub const VOLUME_UNAVAILABLE_LABEL: &str = "VOL --";

/// Standard scroll-wheel volume step in percentage points.
pub const VOLUME_SCROLL_STEP_PERCENT: i8 = 5;

/// Upper bound when increasing volume via bar scroll (never drops an existing boost above 100%).
#[cfg(any(feature = "audio", test))]
pub const MAX_SCROLL_VOLUME_PERCENT: u8 = 100;

/// Upper bound for microphone input gain (`0..=150%`).
pub const MAX_MIC_VOLUME_PERCENT: u8 = 150;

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
    /// Adjusts default microphone volume by `delta_percent` (`0..=150%`).
    AdjustMicVolume(i8),
    /// Sets default microphone volume directly (`0..=150%`).
    SetMicVolume(u8),
    /// Toggles mute on the default microphone (`@DEFAULT_SOURCE@`).
    ToggleMicMute,
    /// Switches the PulseAudio/PipeWire default input source by internal source name.
    SetDefaultSource(String),
    /// Re-queries the list of available output sinks and input sources.
    RefreshSinks,
}

/// Output sink reported by PulseAudio / `pipewire-pulse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSink {
    pub name: String,
    pub description: String,
    pub is_default: bool,
}

/// Input source (microphone) reported by PulseAudio / `pipewire-pulse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInput {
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
    /// Updated default microphone volume / mute state.
    #[cfg_attr(not(feature = "audio"), allow(dead_code))]
    MicVolume(VolumeState),
    /// Updated list of available input sources (non-monitor).
    #[cfg_attr(not(feature = "audio"), allow(dead_code))]
    Sources(Vec<AudioInput>),
    /// Whether any client stream is actively capturing from a microphone.
    #[cfg_attr(not(feature = "audio"), allow(dead_code))]
    MicCapturing(bool),
}

/// Applies a signed percentage delta to `current_percent`, clamping to `[0, max(max_pct, current)]`.
#[cfg(any(feature = "audio", test))]
#[must_use]
pub fn apply_bounded_volume_delta(current_percent: u8, delta_percent: i8, max_pct: u8) -> u8 {
    let ceiling = i16::from(current_percent.max(max_pct));
    let next = (i16::from(current_percent) + i16::from(delta_percent)).clamp(0, ceiling);
    u8::try_from(next).unwrap_or(0)
}

/// Applies a signed percentage delta to `current_percent`, clamping to `[0, max(100, current)]`.
#[cfg(any(feature = "audio", test))]
#[must_use]
pub fn apply_volume_delta(current_percent: u8, delta_percent: i8) -> u8 {
    apply_bounded_volume_delta(current_percent, delta_percent, MAX_SCROLL_VOLUME_PERCENT)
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

/// Deduplicated volume, microphone, and device state cached for bars, `evoker:audio`, and settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioState {
    state: VolumeState,
    label: String,
    sinks: Vec<AudioSink>,
    mic: VolumeState,
    sources: Vec<AudioInput>,
    mic_capturing: bool,
}

impl Default for AudioState {
    fn default() -> Self {
        Self {
            state: VolumeState::unavailable(),
            label: VOLUME_UNAVAILABLE_LABEL.to_owned(),
            sinks: Vec::new(),
            mic: VolumeState::unavailable(),
            sources: Vec::new(),
            mic_capturing: false,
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

    /// Updates default microphone volume/mute state; returns `true` on change.
    pub fn update_mic(&mut self, next: VolumeState) -> bool {
        if self.mic == next {
            return false;
        }
        self.mic = next;
        true
    }

    /// Replaces the cached input source list; returns `true` when the list changed.
    pub fn update_sources(&mut self, next: Vec<AudioInput>) -> bool {
        if self.sources == next {
            return false;
        }
        self.sources = next;
        true
    }

    /// Updates whether any app is actively capturing audio from a microphone.
    pub fn update_mic_capturing(&mut self, capturing: bool) -> bool {
        if self.mic_capturing == capturing {
            return false;
        }
        self.mic_capturing = capturing;
        true
    }

    /// Current normalized default sink volume state.
    #[must_use]
    pub const fn volume(&self) -> VolumeState {
        self.state
    }

    /// Current normalized default microphone volume state.
    #[must_use]
    pub const fn mic_volume(&self) -> VolumeState {
        self.mic
    }

    /// Available output sinks reported by the audio server.
    #[must_use]
    pub fn sinks(&self) -> &[AudioSink] {
        &self.sinks
    }

    /// Available input sources (microphones) reported by the audio server.
    #[must_use]
    pub fn sources(&self) -> &[AudioInput] {
        &self.sources
    }

    /// Returns `true` when at least one active stream is capturing from a microphone.
    #[cfg(test)]
    #[must_use]
    pub const fn mic_capturing(&self) -> bool {
        self.mic_capturing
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

    /// Adjusts default microphone volume by `delta_percent` (`0..=150%`).
    pub fn adjust_mic_volume(&self, delta_percent: i8) {
        self.send(AudioCommand::AdjustMicVolume(delta_percent));
    }

    /// Sets default microphone volume directly to `percent` (`0..=150`).
    pub fn set_mic_volume(&self, percent: u8) {
        self.send(AudioCommand::SetMicVolume(
            percent.min(MAX_MIC_VOLUME_PERCENT),
        ));
    }

    /// Toggles mute on the default microphone.
    pub fn toggle_mic_mute(&self) {
        self.send(AudioCommand::ToggleMicMute);
    }

    /// Switches the default input source (microphone) to `name`.
    pub fn set_default_source(&self, name: impl Into<String>) {
        self.send(AudioCommand::SetDefaultSource(name.into()));
    }

    /// Requests a fresh sink and source list from the audio server.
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
mod pulse;

#[cfg(test)]
mod tests;
