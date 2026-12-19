//! Pure `net.hadess.PowerProfiles` state (`power-profiles-daemon`): profile availability,
//! compact bar labels, popup options, cycling and automatic `OSD · PERFIL` triggering.
//!
//! D-Bus I/O lives in [`super::system_bus`] (single shared system `zbus` connection).

use evoker_core::ipc::PowerProfileKind;

/// Well-known bus name of `power-profiles-daemon`.
pub const POWER_PROFILES_DEST: &str = "net.hadess.PowerProfiles";
/// Object path of `power-profiles-daemon`.
pub const POWER_PROFILES_PATH: &str = "/net/hadess/PowerProfiles";
/// Interface exposing `ActiveProfile` and `Profiles`.
pub const POWER_PROFILES_IFACE: &str = "net.hadess.PowerProfiles";

/// Display order of the 3 profiles (lowest to highest power).
pub const PROFILE_ORDER: [PowerProfileKind; 3] = [
    PowerProfileKind::PowerSaver,
    PowerProfileKind::Balanced,
    PowerProfileKind::Performance,
];

/// D-Bus profile string for `kind`.
#[must_use]
pub const fn profile_dbus_name(kind: PowerProfileKind) -> &'static str {
    match kind {
        PowerProfileKind::PowerSaver => "power-saver",
        PowerProfileKind::Balanced => "balanced",
        PowerProfileKind::Performance => "performance",
    }
}

/// Parses a D-Bus profile string (unknown profiles are ignored).
#[must_use]
pub fn parse_profile_name(raw: &str) -> Option<PowerProfileKind> {
    match raw.trim() {
        "power-saver" => Some(PowerProfileKind::PowerSaver),
        "balanced" => Some(PowerProfileKind::Balanced),
        "performance" => Some(PowerProfileKind::Performance),
        _ => None,
    }
}

/// Upper-case popup/menu label for `kind`.
#[must_use]
pub const fn profile_label(kind: PowerProfileKind) -> &'static str {
    match kind {
        PowerProfileKind::PowerSaver => "POWER-SAVER",
        PowerProfileKind::Balanced => "BALANCED",
        PowerProfileKind::Performance => "PERFORMANCE",
    }
}

/// Compact `bar-top` label (`PWR` / `BAL` / `PRF`).
#[must_use]
pub const fn profile_short_label(kind: PowerProfileKind) -> &'static str {
    match kind {
        PowerProfileKind::PowerSaver => "PWR",
        PowerProfileKind::Balanced => "BAL",
        PowerProfileKind::Performance => "PRF",
    }
}

/// Profiles advertised by the daemon's `Profiles` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProfileSet {
    pub power_saver: bool,
    pub balanced: bool,
    pub performance: bool,
}

impl ProfileSet {
    /// Builds the set from D-Bus profile names (unknown names are ignored).
    #[must_use]
    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut set = Self::default();
        for name in names {
            match parse_profile_name(name) {
                Some(PowerProfileKind::PowerSaver) => set.power_saver = true,
                Some(PowerProfileKind::Balanced) => set.balanced = true,
                Some(PowerProfileKind::Performance) => set.performance = true,
                None => {}
            }
        }
        set
    }

    #[must_use]
    pub const fn contains(self, kind: PowerProfileKind) -> bool {
        match kind {
            PowerProfileKind::PowerSaver => self.power_saver,
            PowerProfileKind::Balanced => self.balanced,
            PowerProfileKind::Performance => self.performance,
        }
    }
}

/// Live daemon status delivered from the system bus worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PowerProfilesStatus {
    /// No reading received yet (startup).
    #[default]
    Unknown,
    /// `power-profiles-daemon` is absent: the bar module stays hidden.
    Absent,
    /// Daemon present with its active profile and advertised profiles.
    Present {
        active: PowerProfileKind,
        available: ProfileSet,
    },
}

/// One row of the profile popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileOption {
    pub kind: PowerProfileKind,
    /// `false` renders dimmed and non-selectable (e.g. `performance` unsupported by hardware).
    pub enabled: bool,
    pub active: bool,
}

/// Deduplicated power-profile state cached for `bar-top` and the popup.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PowerProfilesState {
    status: PowerProfilesStatus,
}

impl PowerProfilesState {
    /// Replaces the status; returns `true` when it changed.
    pub fn update(&mut self, status: PowerProfilesStatus) -> bool {
        if self.status == status {
            return false;
        }
        self.status = status;
        true
    }

    #[must_use]
    pub const fn status(&self) -> PowerProfilesStatus {
        self.status
    }

    /// `true` only when the daemon is present (module visible).
    #[must_use]
    pub const fn is_present(&self) -> bool {
        matches!(self.status, PowerProfilesStatus::Present { .. })
    }

    /// Active profile, if the daemon is present.
    #[must_use]
    pub const fn active(&self) -> Option<PowerProfileKind> {
        match self.status {
            PowerProfilesStatus::Present { active, .. } => Some(active),
            _ => None,
        }
    }

    /// Compact bar label; `None` hides the module without reserving space.
    #[must_use]
    pub fn bar_label(&self) -> Option<&'static str> {
        self.active().map(profile_short_label)
    }

    /// Popup rows (`power-saver`, `balanced`, `performance`); empty when the daemon is absent.
    #[must_use]
    pub fn options(&self) -> Vec<ProfileOption> {
        let PowerProfilesStatus::Present { active, available } = self.status else {
            return Vec::new();
        };
        PROFILE_ORDER
            .iter()
            .map(|&kind| ProfileOption {
                kind,
                enabled: available.contains(kind),
                active: kind == active,
            })
            .collect()
    }

    /// `true` when `kind` can be selected right now.
    #[must_use]
    pub fn can_select(&self, kind: PowerProfileKind) -> bool {
        match self.status {
            PowerProfilesStatus::Present { available, .. } => available.contains(kind),
            _ => false,
        }
    }
}

/// Returns the profile to show in `OSD · PERFIL` for a live transition.
///
/// The initial startup reading (`Unknown → *`), daemon (re)appearance (`Absent → Present`),
/// duplicates and disappearance never trigger the OSD.
#[must_use]
pub fn profile_change_to_osd(
    prev: PowerProfilesStatus,
    next: PowerProfilesStatus,
) -> Option<PowerProfileKind> {
    match (prev, next) {
        (
            PowerProfilesStatus::Present { active: old, .. },
            PowerProfilesStatus::Present { active: new, .. },
        ) if old != new => Some(new),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use evoker_core::ipc::PowerProfileKind;

    use super::{
        PowerProfilesState, PowerProfilesStatus, ProfileSet, parse_profile_name,
        profile_change_to_osd, profile_dbus_name, profile_short_label,
    };

    fn present(active: PowerProfileKind, perf: bool) -> PowerProfilesStatus {
        PowerProfilesStatus::Present {
            active,
            available: ProfileSet {
                power_saver: true,
                balanced: true,
                performance: perf,
            },
        }
    }

    #[test]
    fn profile_names_roundtrip_and_unknown_is_ignored() {
        for kind in super::PROFILE_ORDER {
            assert_eq!(parse_profile_name(profile_dbus_name(kind)), Some(kind));
        }
        assert_eq!(parse_profile_name("turbo"), None);
        let set = ProfileSet::from_names(["balanced", "power-saver", "turbo"]);
        assert!(set.power_saver && set.balanced && !set.performance);
    }

    #[test]
    fn state_normal_exposes_three_enabled_profiles() {
        let mut state = PowerProfilesState::default();
        assert!(!state.is_present());
        assert!(state.update(present(PowerProfileKind::Balanced, true)));
        assert!(!state.update(present(PowerProfileKind::Balanced, true)));
        let options = state.options();
        assert_eq!(options.len(), 3);
        assert!(options.iter().all(|o| o.enabled));
        assert_eq!(options.iter().filter(|o| o.active).count(), 1);
        assert_eq!(state.bar_label(), Some("BAL"));
    }

    #[test]
    fn state_without_performance_disables_that_option() {
        let mut state = PowerProfilesState::default();
        state.update(present(PowerProfileKind::PowerSaver, false));
        let options = state.options();
        assert_eq!(options.len(), 3);
        assert!(!options[2].enabled);
        assert_eq!(options[2].kind, PowerProfileKind::Performance);
        assert!(!state.can_select(PowerProfileKind::Performance));
        assert!(state.can_select(PowerProfileKind::Balanced));
        assert_eq!(state.bar_label(), Some("PWR"));
    }

    #[test]
    fn state_without_daemon_hides_module() {
        let mut state = PowerProfilesState::default();
        state.update(PowerProfilesStatus::Absent);
        assert!(!state.is_present());
        assert_eq!(state.bar_label(), None);
        assert!(state.options().is_empty());
        assert!(!state.can_select(PowerProfileKind::Balanced));
    }

    #[test]
    fn short_labels_match_sketch() {
        assert_eq!(profile_short_label(PowerProfileKind::PowerSaver), "PWR");
        assert_eq!(profile_short_label(PowerProfileKind::Balanced), "BAL");
        assert_eq!(profile_short_label(PowerProfileKind::Performance), "PRF");
    }

    #[test]
    fn osd_ignores_boot_reading_reappearance_and_duplicates() {
        let bal = present(PowerProfileKind::Balanced, true);
        let perf = present(PowerProfileKind::Performance, true);
        assert_eq!(
            profile_change_to_osd(PowerProfilesStatus::Unknown, bal),
            None
        );
        assert_eq!(
            profile_change_to_osd(PowerProfilesStatus::Absent, bal),
            None
        );
        assert_eq!(profile_change_to_osd(bal, bal), None);
        assert_eq!(
            profile_change_to_osd(bal, PowerProfilesStatus::Absent),
            None
        );
        assert_eq!(
            profile_change_to_osd(bal, perf),
            Some(PowerProfileKind::Performance)
        );
        // Availability-only change keeps the same active profile: no OSD.
        assert_eq!(
            profile_change_to_osd(
                present(PowerProfileKind::Balanced, true),
                present(PowerProfileKind::Balanced, false)
            ),
            None
        );
    }
}
