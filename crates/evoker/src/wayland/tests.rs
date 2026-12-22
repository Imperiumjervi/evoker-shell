use super::Redraw;

#[test]
fn no_redraw_before_configure() {
    let mut r = Redraw::default();
    assert_eq!(r.take(), None);
}

#[test]
fn configure_triggers_single_redraw() {
    let mut r = Redraw::default();
    r.configure(1920, 28);
    assert_eq!(r.take(), Some((1920, 28)));
    assert_eq!(r.take(), None);
}

#[test]
fn same_size_configure_does_not_redraw_but_resize_does() {
    let mut r = Redraw::default();
    r.configure(100, 28);
    let _ = r.take();
    r.configure(100, 28);
    assert_eq!(r.take(), None);
    r.configure(200, 28);
    assert_eq!(r.take(), Some((200, 28)));
}

#[test]
fn mark_dirty_redraws_once() {
    let mut r = Redraw::default();
    r.configure(10, 28);
    let _ = r.take();
    r.mark_dirty();
    assert_eq!(r.take(), Some((10, 28)));
    assert_eq!(r.take(), None);
}

#[test]
fn pointer_coordinate_scaling_and_axis_step_are_pure() {
    use super::{ScaleFactor, axis_step, logical_to_physical_point};

    assert_eq!(
        logical_to_physical_point(ScaleFactor::default(), (10.0, 14.0)),
        (10, 14)
    );
    assert_eq!(
        logical_to_physical_point(ScaleFactor::from_fractional_120(180), (10.0, 14.0)),
        (15, 21)
    );

    assert_eq!(axis_step(-1, 0.0), -1);
    assert_eq!(axis_step(1, 0.0), 1);
    assert_eq!(axis_step(0, -15.0), -1);
    assert_eq!(axis_step(0, 15.0), 1);
    assert_eq!(axis_step(0, 0.0), 0);
}

#[test]
fn audio_change_to_osd_ignores_boot_and_triggers_on_volume_or_mute_change() {
    use super::{OsdContent, VolumeState, audio_change_to_osd};

    let initial = VolumeState {
        percent: Some(50),
        muted: false,
    };
    // Initial daemon boot reading must not trigger OSD.
    assert_eq!(audio_change_to_osd(None, initial), None);
    // Reconnect from unavailable audio must not trigger OSD.
    assert_eq!(
        audio_change_to_osd(Some(VolumeState::unavailable()), initial),
        None
    );
    // Duplicate unchanged state must not trigger OSD.
    assert_eq!(audio_change_to_osd(Some(initial), initial), None);

    // Volume step triggers OSD · VOLUMEN.
    let louder = VolumeState {
        percent: Some(55),
        muted: false,
    };
    assert_eq!(
        audio_change_to_osd(Some(initial), louder),
        Some(OsdContent::Volume {
            percent: 55,
            subtitle: None,
        })
    );

    // Mute toggle triggers OSD · SILENCIADO.
    let muted = VolumeState {
        percent: Some(55),
        muted: true,
    };
    assert_eq!(
        audio_change_to_osd(Some(louder), muted),
        Some(OsdContent::Mute {
            percent: Some(55),
            subtitle: None,
        })
    );

    // Unmute triggers OSD · VOLUMEN again.
    assert_eq!(
        audio_change_to_osd(Some(muted), louder),
        Some(OsdContent::Volume {
            percent: 55,
            subtitle: None,
        })
    );
}

#[test]
fn write_palette_json_atomic_writes_exact_8_hex_keys() {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = PathBuf::from(format!(
        "/tmp/evoker-palette-export-test-{}-{nanos}",
        std::process::id()
    ));
    let palette = evoker_core::palette::Palette::default_fixed();

    let written = super::write_palette_json_atomic(&dir, &palette);
    assert!(
        written.is_ok(),
        "write_palette_json_atomic failed: {written:?}"
    );
    let json_path = dir.join("palette.json");
    assert!(json_path.is_file());

    // Ensure no temporary file remains after atomic rename.
    let entries: Vec<String> = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["palette.json".to_owned()]);

    let raw = std::fs::read_to_string(&json_path).unwrap_or_default();
    let parsed: Result<serde_json::Value, _> = serde_json::from_str(&raw);
    assert!(parsed.is_ok(), "invalid palette json: {raw}");
    if let Ok(val) = parsed {
        assert!(val.is_object(), "palette json must be an object");
        if let Some(obj) = val.as_object() {
            assert_eq!(obj.len(), 8);
            assert_eq!(
                obj.get("bg").and_then(|v| v.as_str()),
                Some(palette.bg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("surface").and_then(|v| v.as_str()),
                Some(palette.surface.to_hex().as_str())
            );
            assert_eq!(
                obj.get("chip_bg").and_then(|v| v.as_str()),
                Some(palette.chip_bg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("border").and_then(|v| v.as_str()),
                Some(palette.border.to_hex().as_str())
            );
            assert_eq!(
                obj.get("fg").and_then(|v| v.as_str()),
                Some(palette.fg.to_hex().as_str())
            );
            assert_eq!(
                obj.get("muted").and_then(|v| v.as_str()),
                Some(palette.muted.to_hex().as_str())
            );
            assert_eq!(
                obj.get("accent1").and_then(|v| v.as_str()),
                Some(palette.accent1.to_hex().as_str())
            );
            assert_eq!(
                obj.get("accent2").and_then(|v| v.as_str()),
                Some(palette.accent2.to_hex().as_str())
            );
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
}
