//! Ordered three-zone (`left` / `center` / `right`) module placement for bars and vertical rails.
//!
//! On horizontal bars (`Top` / `Bottom`), zones map directly to Left / Center / Right.
//! On vertical rails (`LeftRail` / `RightRail`), `left` = Top, `center` = Middle, `right` = Bottom.

use serde::{Deserialize, Serialize};

use super::BarModule;

/// Target bar edited in `2: BARS` or queried from [`super::BarsConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarTarget {
    Top,
    Bottom,
    Rail,
}

impl BarTarget {
    pub const ALL: [Self; 3] = [Self::Top, Self::Bottom, Self::Rail];

    #[must_use]
    pub fn cycle(self, dir: i32) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        let len = Self::ALL.len();
        let next = if dir < 0 {
            (idx + len - 1) % len
        } else {
            (idx + 1) % len
        };
        Self::ALL[next]
    }
}

/// Placement zone inside one bar (Left/Center/Right on horizontal bars; Top/Center/Bottom on rails).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarZone {
    Left,
    Center,
    Right,
}

impl BarZone {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
}

/// Explicit ordered module placement across the three zones of a bar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarZoneConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<BarModule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub center: Vec<BarModule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub right: Vec<BarModule>,
}

impl BarZoneConfig {
    /// Returns `true` when all three zones are empty (triggers legacy migration when flat lists exist).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.left.is_empty() && self.center.is_empty() && self.right.is_empty()
    }

    /// Total module count across all three zones.
    #[must_use]
    pub fn total_len(&self) -> usize {
        self.left.len() + self.center.len() + self.right.len()
    }

    /// Flattened unique list of all active modules (`left`, then `center`, then `right`).
    #[must_use]
    pub fn all_modules(&self) -> Vec<BarModule> {
        let mut out = Vec::with_capacity(self.total_len());
        for &m in self
            .left
            .iter()
            .chain(self.center.iter())
            .chain(self.right.iter())
        {
            if !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }

    /// Returns the slice for `zone`.
    #[must_use]
    pub fn zone_slice(&self, zone: BarZone) -> &[BarModule] {
        match zone {
            BarZone::Left => &self.left,
            BarZone::Center => &self.center,
            BarZone::Right => &self.right,
        }
    }

    /// Returns a mutable reference to the ordered vector for `zone`.
    pub fn zone_mut(&mut self, zone: BarZone) -> &mut Vec<BarModule> {
        match zone {
            BarZone::Left => &mut self.left,
            BarZone::Center => &mut self.center,
            BarZone::Right => &mut self.right,
        }
    }

    /// Returns the zone currently containing `module`, or `None` if disabled.
    #[must_use]
    pub fn zone_of(&self, module: BarModule) -> Option<BarZone> {
        if self.left.contains(&module) {
            Some(BarZone::Left)
        } else if self.center.contains(&module) {
            Some(BarZone::Center)
        } else if self.right.contains(&module) {
            Some(BarZone::Right)
        } else {
            None
        }
    }

    /// Returns `(zone, index, len)` for `module` within its active zone.
    #[must_use]
    pub fn position_in_zone(&self, module: BarModule) -> Option<(BarZone, usize, usize)> {
        for zone in BarZone::ALL {
            let list = self.zone_slice(zone);
            if let Some(idx) = list.iter().position(|&m| m == module) {
                return Some((zone, idx, list.len()));
            }
        }
        None
    }

    /// Moves `module` to `target_zone` (or disables it when `None`), guaranteeing no duplicates.
    pub fn set_module_zone(&mut self, module: BarModule, target_zone: Option<BarZone>) {
        if self.zone_of(module) == target_zone {
            return;
        }
        self.left.retain(|&m| m != module);
        self.center.retain(|&m| m != module);
        self.right.retain(|&m| m != module);
        if let Some(zone) = target_zone {
            self.zone_mut(zone).push(module);
        }
    }

    /// Cycles `module` across `None -> Left -> Center -> Right -> None` (or reverse when `dir < 0`).
    pub fn cycle_module_zone(&mut self, module: BarModule, dir: i32) {
        const STATES: [Option<BarZone>; 4] = [
            None,
            Some(BarZone::Left),
            Some(BarZone::Center),
            Some(BarZone::Right),
        ];
        let cur = self.zone_of(module);
        let pos = STATES.iter().position(|&s| s == cur).unwrap_or(0);
        let next = if dir < 0 {
            (pos + STATES.len() - 1) % STATES.len()
        } else {
            (pos + 1) % STATES.len()
        };
        self.set_module_zone(module, STATES[next]);
    }

    /// Swaps `module` one position earlier (`dir < 0`) or later (`dir >= 0`) inside its zone.
    pub fn move_module_in_zone(&mut self, module: BarModule, dir: i32) -> bool {
        let Some(zone) = self.zone_of(module) else {
            return false;
        };
        let list = self.zone_mut(zone);
        let Some(pos) = list.iter().position(|&m| m == module) else {
            return false;
        };
        if dir < 0 {
            if pos == 0 {
                return false;
            }
            list.swap(pos - 1, pos);
            true
        } else {
            if pos + 1 >= list.len() {
                return false;
            }
            list.swap(pos, pos + 1);
            true
        }
    }

    /// Migrates a legacy flat `bars.top` list into historical Left / Right zones.
    #[must_use]
    pub fn from_legacy_top(modules: &[BarModule]) -> Self {
        let mut out = Self::default();
        for &m in modules {
            if out.zone_of(m).is_some() {
                continue;
            }
            match m {
                BarModule::Launcher
                | BarModule::Workspaces
                | BarModule::PinnedApps
                | BarModule::Apps => out.left.push(m),
                BarModule::Metrics
                | BarModule::Volume
                | BarModule::Clock
                | BarModule::Battery
                | BarModule::Tray
                | BarModule::PowerProfile
                | BarModule::Power => out.right.push(m),
            }
        }
        out
    }

    /// Migrates a legacy flat `bars.bottom` list into historical Left / Center / Right zones.
    #[must_use]
    pub fn from_legacy_bottom(modules: &[BarModule]) -> Self {
        let mut out = Self::default();
        for &m in modules {
            if out.zone_of(m).is_some() {
                continue;
            }
            match m {
                BarModule::Workspaces
                | BarModule::Apps
                | BarModule::PinnedApps
                | BarModule::Metrics => out.left.push(m),
                BarModule::Launcher => out.center.push(m),
                BarModule::Volume
                | BarModule::Clock
                | BarModule::Battery
                | BarModule::Tray
                | BarModule::PowerProfile
                | BarModule::Power => out.right.push(m),
            }
        }
        out
    }

    /// Migrates legacy `bars.top` + `bars.bottom` lists into vertical rail Top/Center/Bottom zones.
    #[must_use]
    pub fn from_legacy_rail(top: &[BarModule], bottom: &[BarModule]) -> Self {
        let mut out = Self::default();
        let has = |m: BarModule| top.contains(&m) || bottom.contains(&m);
        for m in [
            BarModule::Launcher,
            BarModule::Workspaces,
            BarModule::PinnedApps,
            BarModule::Apps,
        ] {
            if has(m) {
                out.left.push(m);
            }
        }
        for m in [BarModule::Tray, BarModule::Clock] {
            if has(m) {
                out.center.push(m);
            }
        }
        for m in [
            BarModule::Metrics,
            BarModule::Volume,
            BarModule::Battery,
            BarModule::PowerProfile,
            BarModule::Power,
        ] {
            if has(m) {
                out.right.push(m);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BarLayout, Config, ProfileMeta, RiceProfile, apply_profile_to_config};

    #[test]
    fn legacy_migration_maps_top_bottom_and_rail_zones() {
        let legacy_toml = r#"
[bars]
top = ["workspaces", "apps", "clock", "power"]
bottom = ["metrics", "launcher", "volume"]
"#;
        let cfg = Config::from_toml_str(legacy_toml).expect("parse legacy config");
        assert!(cfg.bars.top_zones.is_empty());
        assert!(cfg.bars.bottom_zones.is_empty());

        let top = cfg.bars.effective_top_zones();
        assert_eq!(top.left, vec![BarModule::Workspaces, BarModule::Apps]);
        assert!(top.center.is_empty());
        assert_eq!(top.right, vec![BarModule::Clock, BarModule::Power]);

        let bottom = cfg.bars.effective_bottom_zones();
        assert_eq!(bottom.left, vec![BarModule::Metrics]);
        assert_eq!(bottom.center, vec![BarModule::Launcher]);
        assert_eq!(bottom.right, vec![BarModule::Volume]);

        let rail = cfg.bars.effective_rail_zones();
        assert_eq!(
            rail.left,
            vec![BarModule::Launcher, BarModule::Workspaces, BarModule::Apps]
        );
        assert_eq!(rail.center, vec![BarModule::Clock]);
        assert_eq!(
            rail.right,
            vec![BarModule::Metrics, BarModule::Volume, BarModule::Power]
        );
    }

    #[test]
    fn move_workspaces_to_right_reorder_and_persist_per_layout_and_profile() {
        let mut cfg = Config::default();
        let mut zones = cfg.bars.effective_top_zones();
        zones.set_module_zone(BarModule::Workspaces, Some(BarZone::Right));
        zones.set_module_zone(BarModule::Clock, Some(BarZone::Left));
        assert!(zones.move_module_in_zone(BarModule::Clock, -1));
        assert_eq!(zones.left.first(), Some(&BarModule::Clock));
        assert_eq!(zones.right.last(), Some(&BarModule::Workspaces));

        // Reordering Workspaces leftwards within Right moves it before Power.
        assert!(zones.move_module_in_zone(BarModule::Workspaces, -1));
        assert_eq!(
            zones.right.get(zones.right.len() - 2),
            Some(&BarModule::Workspaces)
        );
        cfg.bars.set_zones(BarTarget::Top, zones.clone());
        assert_eq!(cfg.bars.effective_top_zones(), zones);

        // Switching layout saves zones in Edge preset and restores them when switching back.
        cfg.bars.switch_layout(BarLayout::Floating);
        assert_ne!(cfg.bars.effective_top_zones(), zones);
        cfg.bars.switch_layout(BarLayout::Edge);
        assert_eq!(cfg.bars.effective_top_zones(), zones);

        // RiceProfile preserves zone placement end-to-end.
        let profile = RiceProfile::from_config(
            &cfg,
            ProfileMeta {
                name: "zones-test".to_owned(),
                ..ProfileMeta::default()
            },
            None,
        );
        let raw = profile.to_toml_string().expect("serialize profile");
        let parsed = RiceProfile::from_toml_str(&raw).expect("parse profile");
        let merged = apply_profile_to_config(&Config::default(), &parsed).expect("apply");
        assert_eq!(merged.bars.effective_top_zones(), zones);
    }

    #[test]
    fn cycle_module_zone_bidirectional() {
        let mut zones = BarZoneConfig::default();
        zones.cycle_module_zone(BarModule::Clock, 1);
        assert_eq!(zones.zone_of(BarModule::Clock), Some(BarZone::Left));
        zones.cycle_module_zone(BarModule::Clock, 1);
        assert_eq!(zones.zone_of(BarModule::Clock), Some(BarZone::Center));
        zones.cycle_module_zone(BarModule::Clock, 1);
        assert_eq!(zones.zone_of(BarModule::Clock), Some(BarZone::Right));
        zones.cycle_module_zone(BarModule::Clock, 1);
        assert_eq!(zones.zone_of(BarModule::Clock), None);
        zones.cycle_module_zone(BarModule::Clock, -1);
        assert_eq!(zones.zone_of(BarModule::Clock), Some(BarZone::Right));
        zones.cycle_module_zone(BarModule::Clock, -1);
        assert_eq!(zones.zone_of(BarModule::Clock), Some(BarZone::Center));
    }
}
