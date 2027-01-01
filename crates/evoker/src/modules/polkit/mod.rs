//! Native TUI Polkit authentication dialog state machine, layout, and helper runner.
//!
//! Never stores or logs plaintext passwords; zeroes the password buffer in memory on cancel,
//! authentication failure, and `Drop`.

pub mod helper;
mod render;

pub use self::render::draw_polkit_modal;

/// Logical width of the centered Polkit TUI modal (fits cleanly on `1366×768`).
pub const POLKIT_MODAL_WIDTH: u32 = 460;

/// Logical height of the centered Polkit TUI modal.
pub const POLKIT_MODAL_HEIGHT: u32 = 248;

/// Fixed password buffer capacity in bytes; input that would force a reallocation is rejected
/// so no stale copy of the secret is ever left behind on the heap.
const MAX_PASSWORD_BYTES: usize = 512;

use std::fmt;

/// Interactive focus targets inside the Polkit authentication modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolkitFocus {
    Password,
    Authenticate,
    Cancel,
}

impl PolkitFocus {
    const ALL: [Self; 3] = [Self::Password, Self::Authenticate, Self::Cancel];

    #[must_use]
    pub fn cycle(self, dir: i32) -> Self {
        let len = i32::try_from(Self::ALL.len()).unwrap_or(3);
        let idx = Self::ALL
            .iter()
            .position(|&f| f == self)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0);
        let step = if dir >= 0 { 1 } else { -1 };
        let next = usize::try_from((idx + step).rem_euclid(len)).unwrap_or(0);
        Self::ALL[next]
    }
}

/// Action returned when feeding keyboard or pointer input into [`PolkitDialogState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolkitAction {
    None,
    Redraw,
    Submit,
    Cancel,
}

/// Incoming Polkit `BeginAuthentication` request metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolkitRequest {
    pub action_id: String,
    pub message: String,
    pub cookie: String,
    pub identity_user: String,
    pub identity_uid: u32,
}

/// Pure state machine for the Polkit TUI authentication dialog.
pub struct PolkitDialogState {
    pub request: PolkitRequest,
    password: String,
    pub focus: PolkitFocus,
    pub hovered: Option<PolkitFocus>,
    pub authenticating: bool,
    pub error: Option<String>,
}

impl fmt::Debug for PolkitDialogState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PolkitDialogState")
            .field("request", &self.request)
            .field("password", &"[REDACTED]")
            .field("focus", &self.focus)
            .field("hovered", &self.hovered)
            .field("authenticating", &self.authenticating)
            .field("error", &self.error)
            .finish()
    }
}

impl PolkitDialogState {
    #[must_use]
    pub fn new(request: PolkitRequest) -> Self {
        Self {
            request,
            password: String::with_capacity(MAX_PASSWORD_BYTES),
            focus: PolkitFocus::Password,
            hovered: None,
            authenticating: false,
            error: None,
        }
    }

    /// Appends a printable character to the password buffer.
    pub fn push_char(&mut self, ch: char) -> bool {
        if self.authenticating || ch.is_control() {
            return false;
        }
        if self.password.len() + ch.len_utf8() > self.password.capacity() {
            return false;
        }
        self.focus = PolkitFocus::Password;
        self.error = None;
        self.password.push(ch);
        true
    }

    /// Removes and zeroizes the last Unicode scalar from the password buffer.
    pub fn backspace(&mut self) -> bool {
        if self.authenticating || self.password.is_empty() {
            return false;
        }
        self.focus = PolkitFocus::Password;
        self.error = None;
        if let Some((idx, _)) = self.password.char_indices().next_back() {
            // SAFETY: overwriting the tail UTF-8 bytes with `0u8` (valid ASCII NUL) keeps the
            // buffer valid UTF-8 before `truncate(idx)`, ensuring erased bytes never linger in heap.
            #[allow(unsafe_code)]
            unsafe {
                for byte in &mut self.password.as_bytes_mut()[idx..] {
                    std::ptr::write_volatile(byte, 0);
                }
            }
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
            self.password.truncate(idx);
        }
        true
    }

    /// Returns a masked string (`*`) matching the current password length.
    #[must_use]
    pub fn masked_password(&self) -> String {
        "*".repeat(self.password.chars().count())
    }

    /// Exposes raw UTF-8 password bytes exclusively for writing to `polkit-agent-helper-1` stdin.
    #[must_use]
    pub fn password_bytes(&self) -> &[u8] {
        self.password.as_bytes()
    }

    /// Returns the number of characters currently in the password buffer.
    #[cfg(test)]
    #[must_use]
    pub fn password_len(&self) -> usize {
        self.password.chars().count()
    }

    /// Zeroizes and clears the password buffer in place so secrets do not linger in heap memory.
    pub fn clear_password(&mut self) {
        // SAFETY: overwriting UTF-8 bytes with `0u8` (valid ASCII NUL) keeps `String` valid UTF-8
        // before immediately clearing and shrinking its allocation.
        #[allow(unsafe_code)]
        unsafe {
            for byte in self.password.as_bytes_mut() {
                std::ptr::write_volatile(byte, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        self.password.clear();
    }

    /// Moves keyboard focus forward/backward (`Tab` / `Shift+Tab` / arrows).
    pub fn cycle_focus(&mut self, dir: i32) -> bool {
        if self.authenticating {
            return false;
        }
        self.focus = self.focus.cycle(dir);
        true
    }

    /// Updates pointer hover state.
    pub fn set_hovered(&mut self, target: Option<PolkitFocus>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }

    /// Activates the currently focused target (e.g. `Enter`).
    pub fn activate(&mut self) -> PolkitAction {
        if self.authenticating {
            return PolkitAction::None;
        }
        match self.focus {
            PolkitFocus::Password | PolkitFocus::Authenticate => {
                self.authenticating = true;
                self.error = None;
                PolkitAction::Submit
            }
            PolkitFocus::Cancel => self.cancel(),
        }
    }

    /// Handles a left-click on a specific hit target.
    pub fn click(&mut self, target: PolkitFocus) -> PolkitAction {
        if self.authenticating {
            return if target == PolkitFocus::Cancel {
                self.cancel()
            } else {
                PolkitAction::None
            };
        }
        self.focus = target;
        match target {
            PolkitFocus::Password => PolkitAction::Redraw,
            PolkitFocus::Authenticate => self.activate(),
            PolkitFocus::Cancel => self.cancel(),
        }
    }

    /// Cancels authentication and immediately zeroizes the password buffer.
    pub fn cancel(&mut self) -> PolkitAction {
        self.authenticating = false;
        self.clear_password();
        PolkitAction::Cancel
    }

    /// Records an authentication error, zeroizes the password buffer, and refocuses input.
    pub fn set_error(&mut self, msg: String) {
        self.authenticating = false;
        self.clear_password();
        self.focus = PolkitFocus::Password;
        self.error = Some(msg);
    }
}

impl Drop for PolkitDialogState {
    fn drop(&mut self) {
        self.clear_password();
    }
}

/// Clickable physical-pixel region recorded by [`draw_polkit_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolkitHitRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub target: PolkitFocus,
}

impl PolkitHitRegion {
    #[must_use]
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x
            && py >= self.y
            && i64::from(px) < i64::from(self.x) + i64::from(self.w)
            && i64::from(py) < i64::from(self.y) + i64::from(self.h)
    }

    #[cfg(test)]
    #[must_use]
    pub fn overlaps(self, other: Self) -> bool {
        let ax1 = i64::from(self.x) + i64::from(self.w);
        let ay1 = i64::from(self.y) + i64::from(self.h);
        let bx1 = i64::from(other.x) + i64::from(other.w);
        let by1 = i64::from(other.y) + i64::from(other.h);
        i64::from(self.x) < bx1
            && ax1 > i64::from(other.x)
            && i64::from(self.y) < by1
            && ay1 > i64::from(other.y)
    }
}

/// Clickable layout emitted by [`draw_polkit_modal`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PolkitLayout {
    pub regions: Vec<PolkitHitRegion>,
}

impl PolkitLayout {
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<PolkitFocus> {
        self.regions
            .iter()
            .find(|r| r.contains(px, py))
            .map(|r| r.target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bar_common::test_support::{assert_opaque, engine};
    use crate::render::new_opaque_pixmap;
    use crate::wayland::output::ScaleFactor;
    use evoker_core::config::TuiConfig;
    use evoker_core::palette::Palette;

    fn sample_request() -> PolkitRequest {
        PolkitRequest {
            action_id: "org.freedesktop.policykit.exec".to_owned(),
            message: "Authentication is required to run `/usr/bin/pacman` as the super user"
                .to_owned(),
            cookie: "cookie-12345".to_owned(),
            identity_user: "jeffer".to_owned(),
            identity_uid: 1000,
        }
    }

    #[test]
    fn dialog_state_handles_typing_backspace_submit_error_and_cancel_zeroize() {
        let mut st = PolkitDialogState::new(sample_request());
        assert_eq!(st.focus, PolkitFocus::Password);
        assert!(st.push_char('s'));
        assert!(st.push_char('e'));
        assert!(st.push_char('c'));
        assert!(!st.push_char('\n'));
        assert_eq!(st.masked_password(), "***");
        assert_eq!(st.password_len(), 3);

        assert!(st.backspace());
        assert_eq!(st.masked_password(), "**");
        assert_eq!(st.password_bytes(), b"se");

        // Enter submits authentication.
        assert_eq!(st.activate(), PolkitAction::Submit);
        assert!(st.authenticating);
        // Typing while authenticating is ignored.
        assert!(!st.push_char('x'));

        // Authentication failure clears password and restores focus to Password.
        st.set_error("Authentication failed".to_owned());
        assert!(!st.authenticating);
        assert_eq!(st.password_len(), 0);
        assert!(st.password_bytes().is_empty());
        assert_eq!(st.focus, PolkitFocus::Password);
        assert_eq!(st.error.as_deref(), Some("Authentication failed"));

        // Cycle focus to Cancel and activate -> clears password and cancels.
        assert!(st.push_char('z'));
        assert!(st.cycle_focus(1));
        assert_eq!(st.focus, PolkitFocus::Authenticate);
        assert!(st.cycle_focus(1));
        assert_eq!(st.focus, PolkitFocus::Cancel);
        assert_eq!(st.activate(), PolkitAction::Cancel);
        assert_eq!(st.password_len(), 0);
        assert!(st.password_bytes().is_empty());
    }

    #[test]
    fn debug_output_never_contains_password() {
        let mut st = PolkitDialogState::new(sample_request());
        for ch in "hunter2-secret".chars() {
            assert!(st.push_char(ch));
        }
        let dbg = format!("{st:?}");
        assert!(!dbg.contains("hunter2"));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[test]
    fn password_buffer_never_reallocates_up_to_limit() {
        let mut st = PolkitDialogState::new(sample_request());
        let ptr = st.password.as_ptr();
        let cap = st.password.capacity();
        assert!(cap >= MAX_PASSWORD_BYTES);
        let mut pushed = 0;
        while st.push_char('é') {
            pushed += 1;
            assert_eq!(st.password.as_ptr(), ptr);
            assert_eq!(st.password.capacity(), cap);
        }
        assert!(pushed * 2 <= cap && pushed * 2 + 2 > cap);
        assert!(!st.push_char('a') || st.password.len() <= cap);
        st.clear_password();
        assert_eq!(st.password.as_ptr(), ptr);
        assert_eq!(st.password.capacity(), cap);
    }

    #[test]
    fn cancel_button_remains_clickable_while_authenticating() {
        let mut st = PolkitDialogState::new(sample_request());
        st.push_char('s');
        assert_eq!(st.activate(), PolkitAction::Submit);
        assert!(st.authenticating);
        assert_eq!(st.click(PolkitFocus::Authenticate), PolkitAction::None);
        assert_eq!(st.click(PolkitFocus::Cancel), PolkitAction::Cancel);
        assert!(!st.authenticating);
        assert_eq!(st.password_len(), 0);
    }

    #[test]
    fn modal_renders_opaquely_with_zero_overlapping_regions_at_1366x768() {
        const { assert!(POLKIT_MODAL_WIDTH <= 1366 - 64) };
        const { assert!(POLKIT_MODAL_HEIGHT <= 768 - 64) };

        let Some(mut text) = engine() else {
            return;
        };
        let palette = Palette::default();
        let mut st = PolkitDialogState::new(sample_request());
        st.push_char('a');
        st.push_char('b');
        st.set_error("Authentication failed".to_owned());
        let Ok(mut pm) = new_opaque_pixmap(POLKIT_MODAL_WIDTH, POLKIT_MODAL_HEIGHT, palette.bg)
        else {
            return;
        };
        let layout = draw_polkit_modal(
            &mut pm,
            &mut text,
            &st,
            &palette,
            ScaleFactor::default(),
            &TuiConfig::default(),
        );
        assert_opaque(&pm);
        assert_eq!(layout.regions.len(), 3);
        for (i, a) in layout.regions.iter().enumerate() {
            assert!(a.x >= 0 && a.y >= 0);
            assert!(
                i64::from(a.x) + i64::from(a.w) <= i64::from(POLKIT_MODAL_WIDTH),
                "region {a:?} overflows modal width"
            );
            assert!(
                i64::from(a.y) + i64::from(a.h) <= i64::from(POLKIT_MODAL_HEIGHT),
                "region {a:?} overflows modal height"
            );
            for b in &layout.regions[i + 1..] {
                assert!(!a.overlaps(*b), "regions {a:?} and {b:?} overlap");
            }
        }
        for target in [
            PolkitFocus::Password,
            PolkitFocus::Authenticate,
            PolkitFocus::Cancel,
        ] {
            let r = layout
                .regions
                .iter()
                .find(|r| r.target == target)
                .expect("expected hit region");
            assert_eq!(
                layout.hit_test(
                    r.x + i32::try_from(r.w / 2).unwrap_or(1),
                    r.y + i32::try_from(r.h / 2).unwrap_or(1)
                ),
                Some(target)
            );
        }
    }
}
