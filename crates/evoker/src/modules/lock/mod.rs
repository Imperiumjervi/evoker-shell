//! Native `ext-session-lock-v1` lockscreen state machine and 100 % opaque TUI renderer (`r = 0`,
//! `1 px` border) implementing the 6 v3 states: `REPOSO`, `ESCRIBIENDO`, `BLOQ MAYÚS`,
//! `AUTENTICANDO`, `INCORRECTA`, and `ESPERA / FAILLOCK`.

use std::fmt;
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, Timelike, Weekday};
use evoker_core::palette::Palette;
use evoker_core::theme::{ComponentState, Theme};
use tiny_skia::Pixmap;

use crate::render::{
    TextEngine, draw_text_in_band, draw_text_in_band_sized, fill_rect, stroke_rect_border,
};
use crate::sources::pam_auth::{PamAuthResult, SecretBuffer, zeroize_bytes, zeroize_string};
use crate::wayland::output::ScaleFactor;

/// Maximum UTF-8 byte length accepted in the password input buffer (matches `PAM_MAX_RESP_SIZE`).
pub const MAX_PASSWORD_BYTES: usize = 512;

/// Number of consecutive failed PAM attempts before local faillock cooldown activates.
pub const FAILLOCK_THRESHOLD: u32 = 3;

/// Base faillock cooldown duration in seconds (`15s`, doubling per extra failure up to `300s`).
pub const FAILLOCK_BASE_SECS: u64 = 15;

/// Upper cap for local faillock cooldown duration in seconds.
pub const FAILLOCK_MAX_SECS: u64 = 300;

/// Maximum seconds to wait for a PAM verification response before recovering.
pub const AUTH_TIMEOUT_SECS: u64 = 8;

/// Logical width of the `[ SESSION LOCK ]` card on the primary output.
const CARD_WIDTH: f32 = 420.0;
const CARD_HEADER_H: f32 = 30.0;
const INPUT_H: f32 = 36.0;
const STATUS_H: f32 = 24.0;
const FOOTER_H: f32 = 22.0;
const CARD_PAD: f32 = 14.0;
const CARD_GAP: f32 = 10.0;
const CLOCK_FONT_PX: f32 = 56.0;
const DATE_FONT_PX: f32 = 14.0;
const MAX_VISIBLE_MASK_CHARS: usize = 32;

/// The 6 visual states of the v3 lockscreen specification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockVisualState {
    /// `REPOSO`: empty input field ready for typing.
    Idle,
    /// `ESCRIBIENDO`: masked characters + active cursor (`accent1`).
    Typing,
    /// `BLOQ MAYÚS`: static Caps Lock active notice.
    CapsLock,
    /// `AUTENTICANDO`: input locked with `VERIFICANDO PAM...` while worker runs.
    Authenticating,
    /// `INCORRECTA`: static alert border/text `CONTRASEÑA INCORRECTA` (no blinking).
    Incorrect,
    /// `ESPERA / FAILLOCK`: countdown `ESPERA Xs (N FALLOS)` blocking submissions.
    Faillock,
}

impl LockVisualState {
    #[must_use]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Idle => "REPOSO",
            Self::Typing => "ESCRIBIENDO",
            Self::CapsLock => "BLOQ MAYÚS",
            Self::Authenticating => "AUTENTICANDO",
            Self::Incorrect => "INCORRECTA",
            Self::Faillock => "ESPERA",
        }
    }
}

/// Outcome of submitting the current password buffer.
#[derive(Debug)]
pub enum LockSubmitOutcome {
    /// Submission ignored (empty password, already authenticating, or in faillock cooldown).
    Ignored,
    /// Password moved into a zeroizing [`SecretBuffer`] for the PAM worker thread.
    Authenticate {
        request_id: u64,
        password: SecretBuffer,
    },
}

/// Outcome of processing a PAM worker response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockAuthOutcome {
    /// Stale or irrelevant response; nothing changed.
    Ignored,
    /// Authentication succeeded; caller must unlock and destroy `ext-session-lock-v1`.
    Unlock,
    /// Authentication failed; repaint with static `INCORRECTA` state.
    Failed,
    /// Rate-limit / faillock cooldown started; repaint and schedule 1s countdown timer.
    LockoutStarted,
}

/// Formats `HH:MM` for the large centered lockscreen clock.
#[must_use]
pub fn format_lock_time<T: Timelike>(time: &T) -> String {
    format!("{:02}:{:02}", time.hour(), time.minute())
}

/// Formats a deterministic Spanish TUI date line, e.g. `SÁBADO · 19 DIC 2026`.
#[must_use]
pub fn format_lock_date<T: Datelike>(time: &T) -> String {
    let day_name = match time.weekday() {
        Weekday::Mon => "LUNES",
        Weekday::Tue => "MARTES",
        Weekday::Wed => "MIÉRCOLES",
        Weekday::Thu => "JUEVES",
        Weekday::Fri => "VIERNES",
        Weekday::Sat => "SÁBADO",
        Weekday::Sun => "DOMINGO",
    };
    let month_name = match time.month() {
        1 => "ENE",
        2 => "FEB",
        3 => "MAR",
        4 => "ABR",
        5 => "MAY",
        6 => "JUN",
        7 => "JUL",
        8 => "AGO",
        9 => "SEP",
        10 => "OCT",
        11 => "NOV",
        12 => "DIC",
        _ => "---",
    };
    format!(
        "{day_name} · {:02} {month_name} {}",
        time.day(),
        time.year()
    )
}

/// Samples current local `(HH:MM, date)` for the lockscreen.
#[must_use]
pub fn sample_lock_clock() -> (String, String) {
    let now = Local::now();
    (format_lock_time(&now), format_lock_date(&now))
}

/// Computes the faillock backoff duration for `failed_attempts` (>= `FAILLOCK_THRESHOLD`).
#[must_use]
pub fn faillock_duration(failed_attempts: u32) -> Duration {
    let extra = failed_attempts.saturating_sub(FAILLOCK_THRESHOLD).min(6);
    let secs = FAILLOCK_BASE_SECS
        .saturating_mul(1_u64 << extra)
        .min(FAILLOCK_MAX_SECS);
    Duration::from_secs(secs)
}

/// Pure, testable lockscreen state machine; automatically zeroizes its password buffer on `Drop`.
pub struct LockState {
    username: String,
    hostname: String,
    clock_time: String,
    clock_date: String,
    password: String,
    caps_lock: bool,
    authenticating: bool,
    active_request_id: u64,
    failed_attempts: u32,
    system_locked: bool,
    error_message: Option<String>,
    lockout_until: Option<Instant>,
}

impl fmt::Debug for LockState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockState")
            .field("username", &self.username)
            .field("hostname", &self.hostname)
            .field("clock_time", &self.clock_time)
            .field("clock_date", &self.clock_date)
            .field("password_len", &self.password.chars().count())
            .field("caps_lock", &self.caps_lock)
            .field("authenticating", &self.authenticating)
            .field("active_request_id", &self.active_request_id)
            .field("failed_attempts", &self.failed_attempts)
            .field("error_message", &self.error_message)
            .field("lockout_active", &self.lockout_until.is_some())
            .finish()
    }
}

impl Drop for LockState {
    fn drop(&mut self) {
        zeroize_string(&mut self.password);
    }
}

impl LockState {
    #[must_use]
    pub fn new(
        username: String,
        hostname: String,
        clock_time: String,
        clock_date: String,
        caps_lock: bool,
    ) -> Self {
        Self {
            username,
            hostname,
            clock_time,
            clock_date,
            password: String::new(),
            caps_lock,
            authenticating: false,
            active_request_id: 0,
            failed_attempts: 0,
            system_locked: false,
            error_message: None,
            lockout_until: None,
        }
    }

    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    #[must_use]
    pub fn identity_line(&self) -> String {
        format!(
            "{}@{} · niri · ext-session-lock-v1",
            self.username, self.hostname
        )
    }

    #[must_use]
    pub fn clock_time(&self) -> &str {
        &self.clock_time
    }

    #[must_use]
    pub fn clock_date(&self) -> &str {
        &self.clock_date
    }

    #[must_use]
    pub fn password_char_count(&self) -> usize {
        self.password.chars().count()
    }

    #[must_use]
    pub const fn caps_lock(&self) -> bool {
        self.caps_lock
    }

    #[must_use]
    pub const fn failed_attempts(&self) -> u32 {
        self.failed_attempts
    }

    #[must_use]
    pub const fn is_system_locked(&self) -> bool {
        self.system_locked
    }

    #[must_use]
    pub fn error_message(&self) -> Option<&str> {
        self.error_message.as_deref()
    }

    /// Remaining faillock cooldown in whole seconds (rounded up, `0` when inactive/expired).
    #[must_use]
    pub fn remaining_lockout_secs(&self, now: Instant) -> u64 {
        let Some(until) = self.lockout_until else {
            return 0;
        };
        if now >= until {
            return 0;
        }
        let rem = until.saturating_duration_since(now);
        rem.as_secs() + u64::from(rem.subsec_nanos() > 0)
    }

    #[must_use]
    pub fn is_locked_out(&self, now: Instant) -> bool {
        self.remaining_lockout_secs(now) > 0
    }

    /// Resolves the active v3 visual state at `now`.
    #[must_use]
    pub fn visual_state(&self, now: Instant) -> LockVisualState {
        if self.authenticating {
            LockVisualState::Authenticating
        } else if self.is_locked_out(now) {
            LockVisualState::Faillock
        } else if self.error_message.is_some() {
            LockVisualState::Incorrect
        } else if self.caps_lock {
            LockVisualState::CapsLock
        } else if !self.password.is_empty() {
            LockVisualState::Typing
        } else {
            LockVisualState::Idle
        }
    }

    /// Updates clock strings; returns `true` only if either string changed.
    pub fn update_clock(&mut self, time: String, date: String) -> bool {
        if self.clock_time == time && self.clock_date == date {
            return false;
        }
        self.clock_time = time;
        self.clock_date = date;
        true
    }

    /// Updates Caps Lock modifier state; returns `true` when it changed.
    pub fn set_caps_lock(&mut self, active: bool) -> bool {
        if self.caps_lock == active {
            return false;
        }
        self.caps_lock = active;
        true
    }

    /// Appends valid non-control UTF-8 characters into the password buffer.
    ///
    /// Ignored while authenticating or locked out; returns `true` when the buffer changed.
    pub fn push_text(&mut self, text: &str, now: Instant) -> bool {
        if self.authenticating || self.is_locked_out(now) {
            return false;
        }
        let mut changed = false;
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if self.password.len().saturating_add(ch.len_utf8()) > MAX_PASSWORD_BYTES {
                break;
            }
            self.password.push(ch);
            changed = true;
        }
        if changed {
            self.error_message = None;
        }
        changed
    }

    /// Removes the last UTF-8 character from the password buffer, zeroizing its removed bytes.
    pub fn backspace(&mut self, now: Instant) -> bool {
        if self.authenticating || self.is_locked_out(now) {
            return false;
        }
        let Some((idx, _)) = self.password.char_indices().next_back() else {
            return false;
        };
        // SAFETY: `idx` is a valid UTF-8 char boundary; we zeroize the tail bytes and immediately
        // truncate `self.password` to `idx`.
        unsafe {
            let bytes = self.password.as_bytes_mut();
            zeroize_bytes(&mut bytes[idx..]);
        }
        self.password.truncate(idx);
        self.error_message = None;
        true
    }

    /// Zeroizes and clears the password buffer (`Ctrl+U` / `Esc`); ignored while authenticating.
    pub fn clear_password(&mut self) -> bool {
        if self.authenticating {
            return false;
        }
        let had_content = !self.password.is_empty() || self.error_message.is_some();
        zeroize_string(&mut self.password);
        self.error_message = None;
        had_content
    }

    /// Moves the password into a [`SecretBuffer`] and enters `AUTENTICANDO`.
    pub fn submit(&mut self, now: Instant) -> LockSubmitOutcome {
        if self.authenticating || self.is_locked_out(now) || self.password.is_empty() {
            return LockSubmitOutcome::Ignored;
        }
        let raw = std::mem::take(&mut self.password);
        self.authenticating = true;
        self.error_message = None;
        self.active_request_id = self.active_request_id.wrapping_add(1);
        LockSubmitOutcome::Authenticate {
            request_id: self.active_request_id,
            password: SecretBuffer::from_string(raw),
        }
    }

    /// Handles a completed PAM verification result from the worker thread.
    pub fn on_auth_result(
        &mut self,
        request_id: u64,
        result: PamAuthResult,
        now: Instant,
    ) -> LockAuthOutcome {
        if !self.authenticating || request_id != self.active_request_id {
            return LockAuthOutcome::Ignored;
        }
        self.authenticating = false;
        zeroize_string(&mut self.password);

        match result {
            PamAuthResult::Authenticated => {
                self.failed_attempts = 0;
                self.system_locked = false;
                self.lockout_until = None;
                self.error_message = None;
                LockAuthOutcome::Unlock
            }
            PamAuthResult::InvalidCredentials => {
                self.system_locked = false;
                self.failed_attempts = self.failed_attempts.saturating_add(1);
                if self.failed_attempts >= FAILLOCK_THRESHOLD {
                    let dur = faillock_duration(self.failed_attempts);
                    self.lockout_until = Some(now + dur);
                    self.error_message = None;
                    LockAuthOutcome::LockoutStarted
                } else {
                    self.error_message = Some("CONTRASEÑA INCORRECTA".to_owned());
                    LockAuthOutcome::Failed
                }
            }
            PamAuthResult::MaxTries => {
                self.system_locked = false;
                self.failed_attempts = self
                    .failed_attempts
                    .saturating_add(1)
                    .max(FAILLOCK_THRESHOLD);
                let dur = faillock_duration(self.failed_attempts);
                self.lockout_until = Some(now + dur);
                self.error_message = None;
                LockAuthOutcome::LockoutStarted
            }
            PamAuthResult::SystemLocked(maybe_secs) => {
                // OS-level `pam_faillock` rejected auth before verifying password; do not escalate
                // local backoff into a fake wrong-password loop.
                self.system_locked = true;
                let secs = maybe_secs
                    .unwrap_or(FAILLOCK_BASE_SECS)
                    .clamp(FAILLOCK_BASE_SECS, 3600);
                self.lockout_until = Some(now + Duration::from_secs(secs));
                self.error_message =
                    Some("CUENTA BLOQUEADA POR PAM (FAILLOCK DEL SISTEMA)".to_owned());
                LockAuthOutcome::LockoutStarted
            }
            PamAuthResult::Error(msg) => {
                self.system_locked = false;
                self.error_message = Some(format!("ERROR PAM: {msg}"));
                LockAuthOutcome::Failed
            }
        }
    }

    /// Cancels a stalled PAM verification attempt if `request_id` is still active.
    ///
    /// Does not increment `failed_attempts` so a PAM/resume stall never triggers faillock.
    pub fn on_auth_timeout(&mut self, request_id: u64) -> bool {
        if !self.authenticating || request_id != self.active_request_id {
            return false;
        }
        self.authenticating = false;
        zeroize_string(&mut self.password);
        self.error_message = Some("TIEMPO AGOTADO EN PAM — REINTENTA".to_owned());
        true
    }

    /// Recovers from an unexpected PAM worker disconnect while `AUTENTICANDO` is active.
    pub fn on_worker_disconnected(&mut self) -> bool {
        if !self.authenticating {
            return false;
        }
        self.authenticating = false;
        zeroize_string(&mut self.password);
        self.error_message = Some("HILO PAM REINICIADO — REINTENTA".to_owned());
        true
    }

    /// Advances the faillock countdown timer; returns `true` if the countdown is still active or
    /// just expired (requiring a repaint).
    pub fn tick_lockout(&mut self, now: Instant) -> bool {
        let Some(until) = self.lockout_until else {
            return false;
        };
        if now >= until {
            self.lockout_until = None;
            if self.system_locked {
                self.system_locked = false;
                self.error_message = None;
            }
            return true;
        }
        true
    }
}

mod render;
pub use self::render::*;

#[cfg(test)]
mod tests;
