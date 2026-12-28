use evoker_core::palette::Palette;

use super::{
    AUDIO_POPUP_WIDTH, AudioHitTarget, AudioPopupState, apply_brightness_delta, draw_audio_popup,
    slider_percent_at, slider_percent_at_max,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::audio::{AudioInput, AudioSink, VolumeState};
use crate::wayland::output::ScaleFactor;

#[test]
fn slider_math_and_keyboard_navigation() {
    assert_eq!(slider_percent_at(10, 200, 10), 0);
    assert_eq!(slider_percent_at(10, 200, 110), 50);
    assert_eq!(slider_percent_at(10, 200, 210), 100);
    assert_eq!(slider_percent_at_max(10, 200, 210, 150), 150);
    assert_eq!(slider_percent_at_max(10, 200, 110, 150), 75);
    assert_eq!(apply_brightness_delta(50, 5), 55);

    let sinks = vec![AudioSink {
        name: "sink.a".to_owned(),
        description: "Built-in Audio".to_owned(),
        is_default: true,
    }];
    let sources = vec![AudioInput {
        name: "src.mic".to_owned(),
        description: "USB Mic".to_owned(),
        is_default: true,
    }];
    let mut st = AudioPopupState::new(
        VolumeState {
            percent: Some(60),
            muted: false,
        },
        VolumeState {
            percent: Some(80),
            muted: false,
        },
        Some(75),
        sinks,
        sources,
    );
    assert_eq!(st.focused_row, 0);
    assert!(st.move_down());
    assert!(st.move_down());
    assert!(st.move_down());
    assert_eq!(st.focused_sink_name(), Some("sink.a"));
    assert!(st.move_down());
    assert_eq!(st.focused_source_name(), Some("src.mic"));
    assert!(!st.move_down());
}

#[test]
fn renders_opaque_and_hit_tests_output_mic_brightness_and_devices() {
    let Some(mut text) = engine() else {
        return;
    };
    let palette = Palette::default();
    let scale = ScaleFactor::default();
    let state = AudioPopupState::new(
        VolumeState {
            percent: Some(55),
            muted: false,
        },
        VolumeState {
            percent: Some(90),
            muted: false,
        },
        Some(80),
        vec![AudioSink {
            name: "sink.0".to_owned(),
            description: "Analog Stereo".to_owned(),
            is_default: true,
        }],
        vec![AudioInput {
            name: "src.0".to_owned(),
            description: "Internal Mic".to_owned(),
            is_default: true,
        }],
    );
    let (pw, ph) = scale.physical_size(AUDIO_POPUP_WIDTH, state.logical_height());
    let Ok(mut pm) = new_opaque_pixmap(pw, ph, palette.bg) else {
        return;
    };
    let layout = draw_audio_popup(
        &mut pm,
        &mut text,
        &palette,
        scale,
        &evoker_core::config::TuiConfig::default(),
        &state,
    );
    assert_opaque(&pm);

    for target in [
        AudioHitTarget::VolumeSlider,
        AudioHitTarget::MuteButton,
        AudioHitTarget::MicSlider,
        AudioHitTarget::MicMuteButton,
        AudioHitTarget::BrightnessSlider,
        AudioHitTarget::Sink(0),
        AudioHitTarget::Source(0),
    ] {
        let region = layout.regions.iter().find(|r| r.target == target).copied();
        assert!(region.is_some(), "missing hit region for {target:?}");
        if let Some(r) = region {
            assert_eq!(layout.hit_test(r.x + 2, r.y + 2), Some(target));
        }
    }
}
