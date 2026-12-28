use calloop::EventLoop;
use calloop::channel::{Event, Sender};

use super::{
    AudioEvent, AudioHandle, AudioInput, AudioSink, AudioSource, AudioState,
    MAX_MIC_VOLUME_PERCENT, VolumeState, apply_bounded_volume_delta, spawn_with,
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
                AudioEvent::MicVolume(_) | AudioEvent::Sources(_) | AudioEvent::MicCapturing(_) => {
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

#[test]
fn audio_state_tracks_mic_sources_and_capturing() {
    let mut state = AudioState::default();
    assert!(state.update_mic(VolumeState {
        percent: Some(125),
        muted: false,
    }));
    assert_eq!(state.mic_volume().percent, Some(125));
    assert!(!state.update_mic(VolumeState {
        percent: Some(125),
        muted: false,
    }));
    assert!(state.update_sources(vec![AudioInput {
        name: "src.usb".to_owned(),
        description: "USB Mic".to_owned(),
        is_default: true,
    }]));
    assert_eq!(state.sources().len(), 1);
    assert!(state.update_mic_capturing(true));
    assert!(state.mic_capturing());
    assert_eq!(
        apply_bounded_volume_delta(145, 10, MAX_MIC_VOLUME_PERCENT),
        150
    );
}
