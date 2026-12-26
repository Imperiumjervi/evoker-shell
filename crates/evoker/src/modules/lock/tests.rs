use std::time::{Duration, Instant};

use evoker_core::palette::Palette;

use super::{
    FAILLOCK_BASE_SECS, FAILLOCK_THRESHOLD, LockAuthOutcome, LockState, LockSubmitOutcome,
    LockVisualState, draw_lock_screen, format_lock_date, format_lock_time,
};
use crate::modules::bar_common::test_support::{assert_opaque, engine};
use crate::render::new_opaque_pixmap;
use crate::sources::clock::LocalDateTime;
use crate::sources::pam_auth::PamAuthResult;
use crate::wayland::output::ScaleFactor;

fn make_state() -> LockState {
    LockState::new(
        "jeffer".to_owned(),
        "cachyos".to_owned(),
        "21:30".to_owned(),
        "SÁBADO · 19 DIC 2026".to_owned(),
        false,
    )
}

#[test]
fn six_visual_states_transitions_and_input_editing() {
    let now = Instant::now();
    let mut state = make_state();

    // 1. REPOSO
    assert_eq!(state.visual_state(now), LockVisualState::Idle);
    assert!(matches!(state.submit(now), LockSubmitOutcome::Ignored));

    // 2. ESCRIBIENDO (UTF-8, Backspace, Ctrl+U)
    assert!(state.push_text("páss🔑", now));
    assert_eq!(state.password_char_count(), 5);
    assert_eq!(state.visual_state(now), LockVisualState::Typing);
    assert!(state.backspace(now));
    assert_eq!(state.password_char_count(), 4);
    assert!(state.clear_password());
    assert_eq!(state.password_char_count(), 0);
    assert_eq!(state.visual_state(now), LockVisualState::Idle);

    // Control chars are ignored.
    assert!(!state.push_text("\n\t\x1b", now));
    assert_eq!(state.visual_state(now), LockVisualState::Idle);

    // 3. BLOQ MAYÚS
    assert!(state.set_caps_lock(true));
    assert_eq!(state.visual_state(now), LockVisualState::CapsLock);
    assert!(state.push_text("ABC", now));
    assert_eq!(state.visual_state(now), LockVisualState::CapsLock);
    assert!(state.set_caps_lock(false));
    assert_eq!(state.visual_state(now), LockVisualState::Typing);

    // 4. AUTENTICANDO (ignores extra keys while verifying)
    let req_id = match state.submit(now) {
        LockSubmitOutcome::Authenticate {
            request_id,
            password,
        } => {
            assert_eq!(password.as_bytes(), b"ABC");
            request_id
        }
        LockSubmitOutcome::Ignored => panic!("expected authentication request"),
    };
    assert_eq!(state.password_char_count(), 0);
    assert_eq!(state.visual_state(now), LockVisualState::Authenticating);
    assert!(!state.push_text("extra", now));
    assert!(!state.backspace(now));
    assert!(!state.clear_password());
    assert!(matches!(state.submit(now), LockSubmitOutcome::Ignored));

    // Stale request id is ignored.
    assert_eq!(
        state.on_auth_result(req_id + 99, PamAuthResult::Authenticated, now),
        LockAuthOutcome::Ignored
    );
    assert_eq!(state.visual_state(now), LockVisualState::Authenticating);

    // 5. INCORRECTA
    assert_eq!(
        state.on_auth_result(req_id, PamAuthResult::InvalidCredentials, now),
        LockAuthOutcome::Failed
    );
    assert_eq!(state.visual_state(now), LockVisualState::Incorrect);
    assert_eq!(state.error_message(), Some("CONTRASEÑA INCORRECTA"));
    assert_eq!(state.failed_attempts(), 1);
    assert_eq!(state.password_char_count(), 0);

    // Typing clears the static error banner and returns to ESCRIBIENDO.
    assert!(state.push_text("x", now));
    assert_eq!(state.visual_state(now), LockVisualState::Typing);
    assert_eq!(state.error_message(), None);

    // 6. ESPERA / FAILLOCK after reaching threshold
    for attempt in 2..=FAILLOCK_THRESHOLD {
        let _ = state.clear_password();
        assert!(state.push_text("wrong", now));
        let id = match state.submit(now) {
            LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
            LockSubmitOutcome::Ignored => panic!("expected submit"),
        };
        let expected = if attempt >= FAILLOCK_THRESHOLD {
            LockAuthOutcome::LockoutStarted
        } else {
            LockAuthOutcome::Failed
        };
        assert_eq!(
            state.on_auth_result(id, PamAuthResult::InvalidCredentials, now),
            expected
        );
    }

    assert_eq!(state.visual_state(now), LockVisualState::Faillock);
    assert_eq!(state.remaining_lockout_secs(now), FAILLOCK_BASE_SECS);
    assert!(!state.push_text("blocked", now));
    assert!(matches!(state.submit(now), LockSubmitOutcome::Ignored));

    // After lockout expires, returns cleanly to REPOSO and accepts valid unlock.
    let after = now + Duration::from_secs(FAILLOCK_BASE_SECS + 1);
    assert!(state.tick_lockout(after));
    assert_eq!(state.visual_state(after), LockVisualState::Idle);
    assert!(state.push_text("correct", after));
    let ok_id = match state.submit(after) {
        LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
        LockSubmitOutcome::Ignored => panic!("expected submit after lockout"),
    };
    assert_eq!(
        state.on_auth_result(ok_id, PamAuthResult::Authenticated, after),
        LockAuthOutcome::Unlock
    );
    assert_eq!(state.failed_attempts(), 0);
}

#[test]
fn pam_maxtries_enters_faillock_immediately() {
    let now = Instant::now();
    let mut state = make_state();
    assert!(state.push_text("bad", now));
    let id = match state.submit(now) {
        LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
        LockSubmitOutcome::Ignored => panic!("expected submit"),
    };
    assert_eq!(
        state.on_auth_result(id, PamAuthResult::MaxTries, now),
        LockAuthOutcome::LockoutStarted
    );
    assert_eq!(state.visual_state(now), LockVisualState::Faillock);
    assert!(state.remaining_lockout_secs(now) >= FAILLOCK_BASE_SECS);
}

#[test]
fn debug_output_never_leaks_password_and_formats_clock_date() {
    let now = Instant::now();
    let mut state = make_state();
    assert!(state.push_text("top-secret-phrase", now));
    let dbg = format!("{state:?}");
    assert!(!dbg.contains("top-secret-phrase"));
    assert!(dbg.contains("password_len: 17"));

    let dt = LocalDateTime {
        year: 2026,
        month: 12,
        day: 19,
        weekday: 6,
        hour: 7,
        minute: 5,
        second: 0,
        nanosecond: 0,
    };
    assert_eq!(format_lock_time(&dt), "07:05");
    assert_eq!(format_lock_date(&dt), "SÁBADO · 19 DIC 2026");
}

#[test]
fn lock_screen_renders_100_percent_opaque_across_states_and_monitors() {
    let Some(mut eng) = engine() else {
        return;
    };
    let palette = Palette::default();
    let now = Instant::now();
    let mut state = make_state();

    for is_primary in [true, false] {
        let mut pm = match new_opaque_pixmap(800, 600, palette.bg) {
            Ok(p) => p,
            Err(err) => panic!("pixmap alloc failed: {err}"),
        };
        draw_lock_screen(
            &mut pm,
            &mut eng,
            &state,
            &palette,
            ScaleFactor::default(),
            is_primary,
            now,
        );
        assert_opaque(&pm);
        assert_eq!(
            pm.pixels()[0],
            crate::render::PremultipliedColorU8::from_rgba(
                palette.border.r,
                palette.border.g,
                palette.border.b,
                0xFF,
            )
            .unwrap_or(pm.pixels()[0])
        );
    }

    // Render Typing, CapsLock, Authenticating, Incorrect, and Faillock states.
    assert!(state.push_text("secret", now));
    let mut pm = match new_opaque_pixmap(640, 480, palette.bg) {
        Ok(p) => p,
        Err(err) => panic!("pixmap alloc failed: {err}"),
    };
    draw_lock_screen(
        &mut pm,
        &mut eng,
        &state,
        &palette,
        ScaleFactor::from_fractional_120(150),
        true,
        now,
    );
    assert_opaque(&pm);

    let _ = state.set_caps_lock(true);
    draw_lock_screen(
        &mut pm,
        &mut eng,
        &state,
        &palette,
        ScaleFactor::default(),
        true,
        now,
    );
    assert_opaque(&pm);

    let id = match state.submit(now) {
        LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
        LockSubmitOutcome::Ignored => panic!("expected submit"),
    };
    draw_lock_screen(
        &mut pm,
        &mut eng,
        &state,
        &palette,
        ScaleFactor::default(),
        true,
        now,
    );
    assert_opaque(&pm);

    let _ = state.on_auth_result(id, PamAuthResult::MaxTries, now);
    draw_lock_screen(
        &mut pm,
        &mut eng,
        &state,
        &palette,
        ScaleFactor::default(),
        true,
        now,
    );
    assert_opaque(&pm);
}
#[test]
fn auth_timeout_and_worker_disconnect_recover_without_faillock() {
    let now = Instant::now();
    let mut st = LockState::new(
        "jeffer".to_owned(),
        "cachy".to_owned(),
        "16:00".to_owned(),
        "LUNES · 21 DIC 2026".to_owned(),
        false,
    );
    assert!(st.push_text("secret", now));
    let req_id = match st.submit(now) {
        LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
        LockSubmitOutcome::Ignored => panic!("expected auth submit"),
    };
    assert_eq!(st.visual_state(now), LockVisualState::Authenticating);
    assert!(!st.on_auth_timeout(req_id + 99));
    assert!(st.on_auth_timeout(req_id));
    assert_eq!(st.visual_state(now), LockVisualState::Incorrect);
    assert_eq!(st.failed_attempts(), 0);
    // Late response from the timed-out attempt must be ignored.
    assert_eq!(
        st.on_auth_result(req_id, PamAuthResult::Authenticated, now),
        LockAuthOutcome::Ignored
    );
    // Immediate retry works and worker disconnect also recovers cleanly.
    assert!(st.push_text("retry", now));
    assert!(matches!(
        st.submit(now),
        LockSubmitOutcome::Authenticate { .. }
    ));
    assert!(st.on_worker_disconnected());
    assert_eq!(st.visual_state(now), LockVisualState::Incorrect);
    assert_eq!(st.failed_attempts(), 0);
    assert!(!st.on_worker_disconnected());
}

#[test]
fn system_pam_faillock_surfaces_distinct_state_without_escalating_local_failures() {
    let now = Instant::now();
    let mut st = make_state();
    assert!(st.push_text("good-pass", now));
    let req_id = match st.submit(now) {
        LockSubmitOutcome::Authenticate { request_id, .. } => request_id,
        LockSubmitOutcome::Ignored => panic!("expected submit"),
    };
    assert_eq!(
        st.on_auth_result(req_id, PamAuthResult::SystemLocked(Some(600)), now),
        LockAuthOutcome::LockoutStarted
    );
    assert!(st.is_system_locked());
    assert_eq!(st.failed_attempts(), 0);
    assert_eq!(st.visual_state(now), LockVisualState::Faillock);
    assert_eq!(st.remaining_lockout_secs(now), 600);
    assert!(st.tick_lockout(now + Duration::from_secs(601)));
    assert!(!st.is_system_locked());
    assert_eq!(
        st.visual_state(now + Duration::from_secs(601)),
        LockVisualState::Idle
    );
}
