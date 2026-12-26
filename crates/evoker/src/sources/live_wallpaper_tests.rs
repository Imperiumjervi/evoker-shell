//! Unit tests for `sources::live_wallpaper`.

use std::io::Cursor;

use super::*;

#[test]
fn detects_live_extensions_case_insensitively() {
    for name in [
        "a.gif", "b.MP4", "c.webm", "d.mkv", "e.Mov", "f.avi", "g.m4v",
    ] {
        assert!(is_live_wallpaper(Path::new(name)), "{name}");
    }
    for name in ["a.png", "b.jpg", "c.webp", "noext"] {
        assert!(!is_live_wallpaper(Path::new(name)), "{name}");
    }
}

#[test]
fn compute_stream_size_scales_evenly_and_respects_viewport() {
    assert_eq!(compute_live_stream_size(1920, 1080, 50, true), (960, 540));
    assert_eq!(compute_live_stream_size(1920, 1080, 75, true), (1440, 810));
    assert_eq!(
        compute_live_stream_size(1920, 1080, 100, true),
        (1920, 1080)
    );
    assert_eq!(
        compute_live_stream_size(1920, 1080, 50, false),
        (1920, 1080)
    );
}

#[test]
fn ffmpeg_args_drop_fps_before_fast_scale_cap_threads_and_omit_re() {
    let args = ffmpeg_stream_args(Path::new("/v/a.mp4"), 1440, 810, 999);
    assert!(args.windows(2).any(|w| w == ["-threads", "1"]));
    assert!(args.windows(2).any(|w| w == ["-filter_threads", "1"]));
    assert!(args.windows(2).any(|w| w == ["-probesize", "32768"]));
    assert!(args.windows(2).any(|w| w == ["-analyzeduration", "0"]));
    assert!(args.windows(2).any(|w| w == ["-stream_loop", "-1"]));
    // `-re` is intentionally omitted so SIGSTOP/SIGCONT never causes catch-up bursts.
    assert!(!args.contains(&"-re".to_owned()));
    assert!(args.contains(&"-dn".to_owned()));
    let vf = args
        .windows(2)
        .find(|w| w[0] == "-vf")
        .map(|w| w[1].as_str())
        .expect("-vf arg");
    assert!(vf.starts_with("fps=30,scale=1440:810"));
    assert!(vf.contains("flags=fast_bilinear"));
    assert!(vf.ends_with("crop=1440:810"));
    assert!(args.windows(2).any(|w| w == ["-pix_fmt", "bgra"]));
    let slow = ffmpeg_stream_args(Path::new("a.gif"), 10, 10, 1);
    assert!(slow.iter().any(|a| a.starts_with("fps=5,")));

    let cached = ffmpeg_cached_stream_args(Path::new("/cache/a.mp4"));
    assert!(cached.windows(2).any(|w| w == ["-threads", "1"]));
    assert!(cached.windows(2).any(|w| w == ["-filter_threads", "1"]));
    assert!(cached.windows(2).any(|w| w == ["-probesize", "32768"]));
    assert!(!cached.contains(&"-vf".to_owned()));
    assert!(!cached.contains(&"-re".to_owned()));
    assert!(cached.windows(2).any(|w| w == ["-pix_fmt", "bgra"]));
}

#[test]
fn pause_controller_pauses_immediately_and_applies_resume_hysteresis() {
    let mut ctrl = LivePauseController::default();
    let t0 = Instant::now();
    assert_eq!(
        ctrl.evaluate(LivePauseInputs::default(), t0),
        LivePauseAction::Keep
    );
    assert!(!ctrl.is_paused());

    let occluded = LivePauseInputs {
        all_outputs_occluded: true,
        ..LivePauseInputs::default()
    };
    assert_eq!(ctrl.evaluate(occluded, t0), LivePauseAction::PauseNow);
    assert!(ctrl.is_paused());
    assert_eq!(ctrl.evaluate(occluded, t0), LivePauseAction::Keep);

    let t1 = t0 + Duration::from_millis(500);
    assert_eq!(
        ctrl.evaluate(LivePauseInputs::default(), t1),
        LivePauseAction::ScheduleResume(LIVE_RESUME_HYSTERESIS)
    );
    assert!(ctrl.is_paused());

    let t2 = t1 + Duration::from_millis(800);
    let low_bat = LivePauseInputs {
        low_battery: true,
        ..LivePauseInputs::default()
    };
    assert_eq!(ctrl.evaluate(low_bat, t2), LivePauseAction::Keep);

    let t3 = t2 + Duration::from_millis(100);
    assert_eq!(
        ctrl.evaluate(LivePauseInputs::default(), t3),
        LivePauseAction::ScheduleResume(LIVE_RESUME_HYSTERESIS)
    );
    let t4 = t3 + LIVE_RESUME_HYSTERESIS;
    assert_eq!(
        ctrl.evaluate(LivePauseInputs::default(), t4),
        LivePauseAction::ResumeNow
    );
    assert!(!ctrl.is_paused());
}

#[test]
fn transcoded_path_depends_on_size_fps_and_mtime() {
    let dir = Path::new("/c");
    let a = transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 15);
    assert_eq!(
        a,
        transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 15)
    );
    assert_ne!(
        a,
        transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1920, 1080, 15)
    );
    assert_ne!(
        a,
        transcoded_path_for(dir, Path::new("/v/a.mp4"), 10, 0, 1440, 810, 30)
    );
}

#[test]
fn assembler_collects_frames_across_chunks_and_detects_eof() {
    let mut asm = FrameAssembler::new(2, 2).expect("assembler");
    let mut data = Cursor::new((0..16u8).collect::<Vec<_>>());
    assert_eq!(asm.read_available(&mut data), FrameStep::Frame);
    assert_eq!(asm.frame()[15], 15);
    asm.release_buffer();
    assert!(asm.frame().is_empty());
    let mut data2 = Cursor::new((0..16u8).collect::<Vec<_>>());
    assert_eq!(asm.read_available(&mut data2), FrameStep::Frame);
    assert_eq!(asm.frame()[15], 15);
    assert_eq!(asm.read_available(&mut data2), FrameStep::Eof);
    assert!(FrameAssembler::new(0, 5).is_none());
}

#[test]
fn poster_path_is_deterministic_and_mtime_sensitive() {
    let dir = Path::new("/c");
    let a = poster_path_for(dir, Path::new("/v/a.mp4"), 10, 0);
    assert_eq!(a, poster_path_for(dir, Path::new("/v/a.mp4"), 10, 0));
    assert_ne!(a, poster_path_for(dir, Path::new("/v/a.mp4"), 11, 0));
}

#[test]
fn real_ffmpeg_extracts_poster_when_available() {
    if Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    let tmp = env::temp_dir().join(format!("evoker-live-test-{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp);
    let gif = tmp.join("t.gif");
    let ok = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=64x48:rate=5:duration=1",
        ])
        .arg(&gif)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        let poster = ensure_poster(&gif).expect("poster");
        assert!(poster.is_file());
    }
    let _ = fs::remove_dir_all(&tmp);
}
