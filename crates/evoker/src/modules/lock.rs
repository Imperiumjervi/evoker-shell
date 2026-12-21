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
                self.lockout_until = None;
                self.error_message = None;
                LockAuthOutcome::Unlock
            }
            PamAuthResult::InvalidCredentials => {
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
                self.failed_attempts = self
                    .failed_attempts
                    .saturating_add(1)
                    .max(FAILLOCK_THRESHOLD);
                let dur = faillock_duration(self.failed_attempts);
                self.lockout_until = Some(now + dur);
                self.error_message = None;
                LockAuthOutcome::LockoutStarted
            }
            PamAuthResult::Error(msg) => {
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
            return true;
        }
        true
    }
}

fn px_u32(scale: ScaleFactor, logical: f32, min: i32) -> u32 {
    u32::try_from(scale.snap_px(logical).max(min)).unwrap_or(1)
}

fn draw_centered_text(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    band_y: i32,
    band_h: u32,
    font_size_px: Option<f32>,
    text: &str,
    fg: evoker_core::palette::Rgb,
) {
    if text.is_empty() || band_h == 0 {
        return;
    }
    let width = i32::try_from(pixmap.width()).unwrap_or(0);
    let shaped_w = match font_size_px {
        Some(sz) => i32::try_from(text_engine.shape_line_sized(text, sz).width_px).unwrap_or(0),
        None => i32::try_from(text_engine.shape_line(text).width_px).unwrap_or(0),
    };
    let origin_x = ((width - shaped_w) / 2).max(0);
    match font_size_px {
        Some(sz) => {
            let _ = draw_text_in_band_sized(
                pixmap,
                text_engine,
                origin_x,
                band_y,
                band_h,
                sz,
                text,
                fg,
            );
        }
        None => {
            let _ = draw_text_in_band(pixmap, text_engine, origin_x, band_y, band_h, text, fg);
        }
    }
}

/// Renders the 100 % opaque TUI lockscreen (`r = 0`, `1 px` border) onto `pixmap`.
///
/// When `is_primary` is `true`, draws the centered large clock, date, identity line, and
/// `[ SESSION LOCK ]` authentication card; secondary monitors show the clean opaque clock and
/// `[ SESIÓN BLOQUEADA ]` status without duplicating the password field.
#[allow(clippy::too_many_lines)]
pub fn draw_lock_screen(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LockState,
    palette: &Palette,
    scale: ScaleFactor,
    is_primary: bool,
    now: Instant,
) {
    let width = pixmap.width();
    let height = pixmap.height();
    if width == 0 || height == 0 {
        return;
    }

    let theme = Theme::from_palette(*palette);
    let focus = theme.state_colors(ComponentState::Focus);
    let error = theme.state_colors(ComponentState::Error);
    let border_px = scale.border_width_px();
    let border_i = i32::try_from(border_px).unwrap_or(1);

    // 100 % opaque background + crisp 1 px outer frame.
    fill_rect(pixmap, 0, 0, width, height, palette.bg);
    stroke_rect_border(pixmap, 0, 0, width, height, border_px, palette.border);

    #[allow(clippy::cast_precision_loss)]
    let clock_font = scale.snap_px(CLOCK_FONT_PX).max(20) as f32;
    #[allow(clippy::cast_precision_loss)]
    let date_font = scale.snap_px(DATE_FONT_PX).max(11) as f32;
    let clock_h = px_u32(scale, 76.0, 32);
    let date_h = px_u32(scale, 24.0, 14);
    let id_h = px_u32(scale, 22.0, 14);
    let gap_sm = px_u32(scale, 8.0, 4);
    let gap_lg = px_u32(scale, 24.0, 12);

    let card_pad = px_u32(scale, CARD_PAD, 6);
    let card_gap = px_u32(scale, CARD_GAP, 4);
    let card_header_h = px_u32(scale, CARD_HEADER_H, 18);
    let input_h = px_u32(scale, INPUT_H, 22);
    let status_h = px_u32(scale, STATUS_H, 14);
    let footer_h = px_u32(scale, FOOTER_H, 14);
    let card_h = border_px
        .saturating_mul(3)
        .saturating_add(card_header_h)
        .saturating_add(card_pad.saturating_mul(2))
        .saturating_add(input_h)
        .saturating_add(card_gap.saturating_mul(2))
        .saturating_add(status_h)
        .saturating_add(footer_h);

    let total_block_h = if is_primary {
        clock_h
            .saturating_add(gap_sm)
            .saturating_add(date_h)
            .saturating_add(gap_sm)
            .saturating_add(id_h)
            .saturating_add(gap_lg)
            .saturating_add(card_h)
    } else {
        clock_h
            .saturating_add(gap_sm)
            .saturating_add(date_h)
            .saturating_add(gap_lg)
            .saturating_add(id_h)
    };

    let mut y = i32::try_from(height.saturating_sub(total_block_h) / 2).unwrap_or(0);

    // Large centered clock.
    draw_centered_text(
        pixmap,
        text_engine,
        y,
        clock_h,
        Some(clock_font),
        state.clock_time(),
        palette.fg,
    );
    y = y
        .saturating_add(i32::try_from(clock_h).unwrap_or(76))
        .saturating_add(i32::try_from(gap_sm).unwrap_or(8));

    // Local date.
    draw_centered_text(
        pixmap,
        text_engine,
        y,
        date_h,
        Some(date_font),
        state.clock_date(),
        palette.muted,
    );
    y = y
        .saturating_add(i32::try_from(date_h).unwrap_or(24))
        .saturating_add(i32::try_from(if is_primary { gap_sm } else { gap_lg }).unwrap_or(8));

    if !is_primary {
        draw_centered_text(
            pixmap,
            text_engine,
            y,
            id_h,
            None,
            "[ SESIÓN BLOQUEADA ]",
            palette.muted,
        );
        return;
    }

    // Identity line.
    let identity = state.identity_line();
    draw_centered_text(pixmap, text_engine, y, id_h, None, &identity, palette.muted);
    y = y
        .saturating_add(i32::try_from(id_h).unwrap_or(22))
        .saturating_add(i32::try_from(gap_lg).unwrap_or(24));

    // Centered `[ SESSION LOCK ]` card.
    let max_card_w = width.saturating_sub(border_px.saturating_mul(4)).max(1);
    let card_w = px_u32(scale, CARD_WIDTH, 220).min(max_card_w);
    let card_x = i32::try_from(width.saturating_sub(card_w) / 2).unwrap_or(0);
    let visual = state.visual_state(now);

    let card_border = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.border,
        LockVisualState::Typing | LockVisualState::Authenticating => focus.border,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.border,
    };

    fill_rect(pixmap, card_x, y, card_w, card_h, palette.surface);
    stroke_rect_border(pixmap, card_x, y, card_w, card_h, border_px, card_border);

    let inner_x = card_x.saturating_add(border_i);
    let inner_w = card_w.saturating_sub(border_px.saturating_mul(2));
    let header_y = y.saturating_add(border_i);
    fill_rect(
        pixmap,
        inner_x,
        header_y,
        inner_w,
        card_header_h,
        palette.chip_bg,
    );
    let pad_i = i32::try_from(card_pad).unwrap_or(14);
    let content_x = inner_x.saturating_add(pad_i);
    let content_w = inner_w.saturating_sub(card_pad.saturating_mul(2));

    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        header_y,
        card_header_h,
        "[ SESSION LOCK ]",
        palette.fg,
    );

    let badge = visual.badge_label();
    let badge_w = i32::try_from(text_engine.shape_line(badge).width_px).unwrap_or(0);
    let badge_x = content_x
        .saturating_add(i32::try_from(content_w).unwrap_or(0))
        .saturating_sub(badge_w)
        .max(content_x);
    let badge_fg = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.fg,
        LockVisualState::Typing | LockVisualState::Authenticating => palette.accent1,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.muted,
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        badge_x,
        header_y,
        card_header_h,
        badge,
        badge_fg,
    );

    let div_y = header_y.saturating_add(i32::try_from(card_header_h).unwrap_or(30));
    fill_rect(pixmap, inner_x, div_y, inner_w, border_px, card_border);

    // Password input box.
    let input_y = div_y.saturating_add(border_i).saturating_add(pad_i);
    let input_border = match visual {
        LockVisualState::Incorrect | LockVisualState::Faillock => error.border,
        LockVisualState::Typing | LockVisualState::Authenticating => palette.accent1,
        LockVisualState::CapsLock => palette.accent2,
        LockVisualState::Idle => palette.border,
    };
    fill_rect(pixmap, content_x, input_y, content_w, input_h, palette.bg);
    stroke_rect_border(
        pixmap,
        content_x,
        input_y,
        content_w,
        input_h,
        border_px,
        input_border,
    );

    let input_pad_x = scale.snap_px(10.0).max(4);
    let input_text_x = content_x.saturating_add(input_pad_x);
    let count = state.password_char_count();
    let remaining_secs = state.remaining_lockout_secs(now);

    match visual {
        LockVisualState::Authenticating => {
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                "VERIFICANDO PAM...",
                palette.accent1,
            );
        }
        LockVisualState::Faillock => {
            let msg = format!(
                "ESPERA {remaining_secs}s ({} FALLOS)",
                state.failed_attempts()
            );
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                &msg,
                error.fg,
            );
        }
        LockVisualState::Idle | LockVisualState::Incorrect if count == 0 => {
            let placeholder = if visual == LockVisualState::Incorrect {
                "REINTENTAR CONTRASEÑA"
            } else {
                "INTRODUCE CONTRASEÑA"
            };
            let _ = draw_text_in_band(
                pixmap,
                text_engine,
                input_text_x,
                input_y,
                input_h,
                placeholder,
                palette.muted,
            );
        }
        _ => {
            let visible_count = count.min(MAX_VISIBLE_MASK_CHARS);
            let masked = "*".repeat(visible_count);
            let adv = if masked.is_empty() {
                0
            } else {
                draw_text_in_band(
                    pixmap,
                    text_engine,
                    input_text_x,
                    input_y,
                    input_h,
                    &masked,
                    palette.fg,
                )
            };
            // Solid `accent1` cursor block right after masked input.
            let cursor_w = px_u32(scale, 7.0, 3);
            let cursor_h = input_h.saturating_sub(px_u32(scale, 12.0, 6)).max(4);
            let cursor_x = input_text_x
                .saturating_add(i32::try_from(adv).unwrap_or(0))
                .saturating_add(scale.snap_px(3.0).max(1));
            let cursor_y = input_y
                .saturating_add(i32::try_from(input_h.saturating_sub(cursor_h) / 2).unwrap_or(0));
            let max_cursor_x = content_x
                .saturating_add(i32::try_from(content_w).unwrap_or(0))
                .saturating_sub(input_pad_x)
                .saturating_sub(i32::try_from(cursor_w).unwrap_or(3));
            if cursor_x <= max_cursor_x {
                fill_rect(
                    pixmap,
                    cursor_x,
                    cursor_y,
                    cursor_w,
                    cursor_h,
                    palette.accent1,
                );
            }
        }
    }

    // Status line.
    let status_y = input_y
        .saturating_add(i32::try_from(input_h).unwrap_or(36))
        .saturating_add(i32::try_from(card_gap).unwrap_or(10));
    let (status_text, status_color) = match visual {
        LockVisualState::Incorrect => (
            state
                .error_message()
                .unwrap_or("CONTRASEÑA INCORRECTA")
                .to_owned(),
            error.fg,
        ),
        LockVisualState::Faillock => (
            format!(
                "BLOQUEO TEMPORAL · ESPERA {remaining_secs}s ({} FALLOS)",
                state.failed_attempts()
            ),
            error.fg,
        ),
        LockVisualState::CapsLock => ("BLOQ MAYÚS ACTIVO".to_owned(), palette.accent2),
        LockVisualState::Authenticating => ("ESPERANDO RESPUESTA PAM...".to_owned(), palette.muted),
        LockVisualState::Typing => (format!("{} CARACTERES", count), palette.muted),
        LockVisualState::Idle => ("LISTO PARA DESBLOQUEAR".to_owned(), palette.muted),
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        status_y,
        status_h,
        &status_text,
        status_color,
    );

    // Footer hint (also surfaces Caps Lock if active during `Incorrect`).
    let footer_y = status_y
        .saturating_add(i32::try_from(status_h).unwrap_or(24))
        .saturating_add(i32::try_from(card_gap).unwrap_or(10));
    let footer_text = if state.caps_lock() && visual == LockVisualState::Incorrect {
        "BLOQ MAYÚS ACTIVO · ENTER DESBLOQUEAR · CTRL+U LIMPIAR"
    } else {
        "ENTER DESBLOQUEAR · BACKSPACE BORRAR · CTRL+U LIMPIAR"
    };
    let _ = draw_text_in_band(
        pixmap,
        text_engine,
        content_x,
        footer_y,
        footer_h,
        footer_text,
        palette.muted,
    );
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use chrono::NaiveDate;
    use evoker_core::palette::Palette;

    use super::{
        FAILLOCK_BASE_SECS, FAILLOCK_THRESHOLD, LockAuthOutcome, LockState, LockSubmitOutcome,
        LockVisualState, draw_lock_screen, format_lock_date, format_lock_time,
    };
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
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

        let dt = NaiveDate::from_ymd_opt(2026, 12, 19).and_then(|d| d.and_hms_opt(7, 5, 0));
        assert_eq!(dt.map(|t| format_lock_time(&t)).as_deref(), Some("07:05"));
        assert_eq!(
            dt.map(|t| format_lock_date(&t)).as_deref(),
            Some("SÁBADO · 19 DIC 2026")
        );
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
                tiny_skia::PremultipliedColorU8::from_rgba(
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
}
