use evoker_core::config::OutputTransform;
use evoker_core::palette::Palette;

use super::*;
use crate::render::new_opaque_pixmap;
use crate::sources::system_manager::DetectedOutput;

fn two_monitors() -> Vec<DetectedOutput> {
    vec![
        DetectedOutput {
            name: "eDP-1".to_owned(),
            mode_label: "1920x1080@60Hz".to_owned(),
            logical_w: 1920,
            logical_h: 1080,
            x: 0,
            y: 0,
            scale_pct: 100,
            transform: OutputTransform::Normal,
            enabled: true,
        },
        DetectedOutput {
            name: "HDMI-A-1".to_owned(),
            mode_label: "1920x1080@60Hz".to_owned(),
            logical_w: 1920,
            logical_h: 1080,
            x: 1920,
            y: 0,
            scale_pct: 100,
            transform: OutputTransform::Normal,
            enabled: true,
        },
    ]
}

#[test]
fn magnetic_snap_and_drag_position_monitors_cleanly() {
    let mut state = MonitorsState::from_detected(&two_monitors(), &[]);
    // Drag HDMI-A-1 near the left edge of eDP-1 (-1880, 40) -> snaps flush to (-1920, 0)
    let (sx, sy, snapped) = snap_to_neighbors(state.monitors(), 1, -1880, 40);
    assert!(snapped);
    assert_eq!((sx, sy), (-1920, 0));

    // Auto-align places both flush left-to-right at y=0
    state.auto_align_horizontal();
    assert_eq!(state.monitors()[0].x, 0);
    assert_eq!(state.monitors()[1].x, 1920);
    assert_eq!(state.monitors()[1].y, 0);
}

#[test]
fn scale_rotation_and_render_emit_valid_hit_regions() {
    let mut state = MonitorsState::from_detected(&two_monitors(), &[]);
    let proj = CanvasProjection::default();
    assert_eq!(
        state.click(MonitorsHit::ScaleInc, 0, 0, proj),
        MonitorsOutcome::Redraw
    );
    assert_eq!(state.monitors()[0].scale_pct, 125);
    assert_eq!(
        state.click(MonitorsHit::Rotate, 0, 0, proj),
        MonitorsOutcome::Redraw
    );
    assert_eq!(state.monitors()[0].transform, OutputTransform::Rotate90);

    let palette = Palette::default();
    let scale = ScaleFactor::from_integer(1);
    let mut pix = new_opaque_pixmap(MONITORS_WIDTH, MONITORS_HEIGHT, palette.bg).expect("pixmap");
    let mut log = Vec::new();
    let Ok(mut engine) = TextEngine::load_default(&mut log) else {
        return;
    };
    let layout = draw_monitors_modal(
        &mut pix,
        &mut engine,
        &state,
        &palette,
        scale,
        &evoker_core::config::TuiConfig::default(),
    );
    // 2 monitor cards + 5 inspector controls + 3 footer buttons = 10 regions
    assert_eq!(layout.regions.len(), 10);
}
