//! Opt-in Niri system manager (`$XDG_CONFIG_HOME/evoker/niri-system.kdl`):
//! multi-monitor layout (`output`), mouse/touchpad/keyboard (`input`), and Evoker + Niri window shortcuts (`binds`).
//!
//! Zero background threads or polling: queries `niri msg -j outputs` on demand, writes
//! `niri-system.kdl` atomically (validated via `niri validate`), and applies live output changes.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use evoker_core::config::{EvokerPaths, MonitorConfig, OutputTransform, SystemConfig};
use serde_json::Value;

/// One physical monitor reported by `niri msg -j outputs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedOutput {
    pub name: String,
    pub mode_label: String,
    pub logical_w: u32,
    pub logical_h: u32,
    pub x: i32,
    pub y: i32,
    pub scale_pct: u16,
    pub transform: OutputTransform,
    pub enabled: bool,
}

/// Result of synchronizing `[system]` with `$XDG_CONFIG_HOME/evoker/niri-system.kdl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemSyncStatus {
    /// `niri-system.kdl` updated and already included by `~/.config/niri/config.kdl`.
    ActiveInNiri,
    /// `niri-system.kdl` updated, but `~/.config/niri/config.kdl` does not include it yet.
    NeedsNiriInclude,
    /// `[system].enabled == false`: written as commented no-op fragment.
    Disabled,
}

/// Queries live connected monitors via `niri msg -j outputs` (empty if `niri` is unavailable).
#[must_use]
pub fn detect_niri_outputs() -> Vec<DetectedOutput> {
    let Ok(out) = Command::new("niri")
        .args(["msg", "-j", "outputs"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let Ok(text) = String::from_utf8(out.stdout) else {
        return Vec::new();
    };
    parse_niri_outputs_json(&text)
}

/// Parses `niri msg -j outputs` JSON into a deterministic sorted list of [`DetectedOutput`].
#[must_use]
pub fn parse_niri_outputs_json(raw: &str) -> Vec<DetectedOutput> {
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut outputs = Vec::with_capacity(map.len());
    for (name, val) in map {
        let logical = val.get("logical").and_then(Value::as_object);
        let enabled = logical.is_some();
        let scale_f = logical
            .and_then(|l| l.get("scale"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let scale_pct = ((scale_f * 100.0).round().clamp(50.0, 300.0)) as u16;
        let transform = logical
            .and_then(|l| l.get("transform"))
            .and_then(Value::as_str)
            .map_or(OutputTransform::Normal, OutputTransform::from_niri_str);
        let x = logical
            .and_then(|l| l.get("x"))
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0);
        let y = logical
            .and_then(|l| l.get("y"))
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(0);

        let cur_mode = val
            .get("current_mode")
            .and_then(Value::as_u64)
            .and_then(|idx| usize::try_from(idx).ok())
            .and_then(|idx| val.get("modes")?.as_array()?.get(idx));
        let phys_w = cur_mode
            .and_then(|m| m.get("width"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1920);
        let phys_h = cur_mode
            .and_then(|m| m.get("height"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(1080);
        let logical_w = logical
            .and_then(|l| l.get("width"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(phys_w)
            .max(320);
        let logical_h = logical
            .and_then(|l| l.get("height"))
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(phys_h)
            .max(240);
        let mode_label = cur_mode
            .map(|m| {
                let hz = m.get("refresh_rate").and_then(Value::as_u64).unwrap_or(0) / 1000;
                format!("{phys_w}x{phys_h}@{hz}Hz")
            })
            .unwrap_or_else(|| format!("{logical_w}x{logical_h}"));

        outputs.push(DetectedOutput {
            name,
            mode_label,
            logical_w,
            logical_h,
            x,
            y,
            scale_pct,
            transform,
            enabled,
        });
    }
    outputs.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    outputs
}

/// Renders the Niri KDL fragment for `[system]` (`input`, `output` per monitor, and `binds`).
#[must_use]
fn escape_kdl_string(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n', '\0'], "")
}

fn is_safe_kdl_keybind_combo(combo: &str) -> bool {
    !combo.is_empty()
        && combo
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'.' | b'-'))
}

#[cfg(test)]
pub fn render_niri_system_kdl(cfg: &SystemConfig, terminal: &str) -> String {
    render_niri_system_kdl_with_user_binds(cfg, terminal, &HashSet::new())
}

/// Renders the Niri KDL fragment for `[system]`, skipping built-in binds whose key combo
/// already exists in `existing_user_binds` (lowercased) so Evoker never silently overrides
/// existing user Niri keybinds (e.g. `Mod+D { maximize-column; }`). Explicit `custom_binds`
/// are always emitted.
#[must_use]
pub fn render_niri_system_kdl_with_user_binds(
    cfg: &SystemConfig,
    terminal: &str,
    existing_user_binds: &HashSet<String>,
) -> String {
    let mut out = String::with_capacity(960);
    out.push_str("// Auto-generado por Evoker Shell ([system] en config.toml).\n");
    out.push_str(
        "// Incluir en ~/.config/niri/config.kdl con: include \"../evoker/niri-system.kdl\"\n",
    );

    if !cfg.enabled {
        out.push_str("// Gestor de sistema Niri desactivado en [system].\n");
        return out;
    }

    let mouse_spd = f64::from(cfg.mouse_speed_pct) / 100.0;
    let tp_spd = f64::from(cfg.touchpad_speed_pct) / 100.0;
    let layout = cfg.keyboard_layout.trim();

    out.push_str("\ninput {\n");
    out.push_str("    keyboard {\n");
    if !layout.is_empty() {
        let escaped_layout = escape_kdl_string(layout);
        out.push_str("        xkb {\n");
        let _ = writeln!(out, "            layout \"{escaped_layout}\"");
        out.push_str("        }\n");
    }
    let _ = writeln!(out, "        repeat-delay {}", cfg.repeat_delay_ms);
    let _ = writeln!(out, "        repeat-rate {}", cfg.repeat_rate);
    out.push_str("    }\n\n");

    out.push_str("    touchpad {\n");
    if cfg.touchpad_tap {
        out.push_str("        tap\n");
    }
    if cfg.touchpad_natural_scroll {
        out.push_str("        natural-scroll\n");
    }
    let _ = writeln!(out, "        accel-speed {tp_spd:.2}");
    out.push_str("    }\n\n");

    out.push_str("    mouse {\n");
    if cfg.mouse_natural_scroll {
        out.push_str("        natural-scroll\n");
    }
    let _ = writeln!(out, "        accel-speed {mouse_spd:.2}");
    if cfg.mouse_accel_flat {
        out.push_str("        accel-profile \"flat\"\n");
    } else {
        out.push_str("        accel-profile \"adaptive\"\n");
    }
    out.push_str("    }\n");
    if cfg.focus_follows_mouse {
        out.push_str("\n    focus-follows-mouse max-scroll-amount=\"0%\"\n");
    }
    out.push_str("}\n");

    for mon in &cfg.monitors {
        let name = mon.name.trim();
        if name.is_empty() {
            continue;
        }
        let escaped_name = escape_kdl_string(name);
        let scale = f64::from(mon.scale_pct) / 100.0;
        let _ = writeln!(out, "\noutput \"{escaped_name}\" {{");
        if !mon.enabled {
            out.push_str("    off\n");
        }
        let _ = writeln!(out, "    scale {scale:.2}");
        let _ = writeln!(out, "    transform \"{}\"", mon.transform.as_niri_str());
        let _ = writeln!(out, "    position x={} y={}", mon.x, mon.y);
        out.push_str("}\n");
    }

    let term = terminal.trim();
    let term_bin = if term.is_empty() { "alacritty" } else { term };
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut push_dedup = |combo: &str, line: String| {
        let key_norm = combo.trim();
        if !is_safe_kdl_keybind_combo(key_norm) {
            return;
        }
        if let Some(pos) = entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key_norm))
        {
            entries[pos] = (key_norm.to_owned(), line);
        } else {
            entries.push((key_norm.to_owned(), line));
        }
    };

    let mut skipped_user_binds: Vec<String> = Vec::new();
    for (combo, action) in [
        (
            cfg.bind_launcher.trim(),
            "spawn \"evoker\" \"ctl\" \"launcher\";",
        ),
        (
            cfg.bind_quick_panel.trim(),
            "spawn \"evoker\" \"ctl\" \"quick\";",
        ),
        (
            cfg.bind_settings.trim(),
            "spawn \"evoker\" \"ctl\" \"settings\";",
        ),
        (
            cfg.bind_gallery.trim(),
            "spawn \"evoker\" \"ctl\" \"gallery\";",
        ),
        (cfg.bind_lock.trim(), "spawn \"evoker\" \"ctl\" \"lock\";"),
        (
            cfg.bind_capture.trim(),
            "spawn \"evoker\" \"ctl\" \"cap\" \"ui\";",
        ),
        (cfg.bind_power.trim(), "spawn \"evoker\" \"ctl\" \"power\";"),
        (cfg.bind_apps.trim(), "spawn \"evoker\" \"ctl\" \"apps\";"),
        (cfg.bind_close_window.trim(), "close-window;"),
        (cfg.bind_toggle_floating.trim(), "toggle-window-floating;"),
        (cfg.bind_fullscreen.trim(), "fullscreen-window;"),
        (cfg.bind_overview.trim(), "toggle-overview;"),
        (cfg.bind_column_width.trim(), "switch-preset-column-width;"),
        (cfg.bind_workspace_up.trim(), "focus-workspace-up;"),
        (cfg.bind_workspace_down.trim(), "focus-workspace-down;"),
    ] {
        if !combo.is_empty() {
            if existing_user_binds.contains(&combo.to_ascii_lowercase()) {
                skipped_user_binds.push(combo.to_owned());
            } else {
                push_dedup(combo, format!("    {combo} {{ {action} }}"));
            }
        }
    }
    let term_combo = cfg.bind_terminal.trim();
    if is_safe_kdl_keybind_combo(term_combo) {
        if existing_user_binds.contains(&term_combo.to_ascii_lowercase()) {
            skipped_user_binds.push(term_combo.to_owned());
        } else {
            let escaped_term = escape_kdl_string(term_bin);
            push_dedup(
                term_combo,
                format!("    {term_combo} {{ spawn \"{escaped_term}\"; }}"),
            );
        }
    }

    for custom in &cfg.custom_binds {
        let key = custom.key.trim();
        let body = crate::sources::niri_binds_parser::format_niri_bind_kdl_action(&custom.action);
        if !is_safe_kdl_keybind_combo(key) || body.is_empty() {
            continue;
        }
        let lbl = custom.label.trim();
        let line = if lbl.is_empty() {
            format!("    {key} {{ {body} }}")
        } else {
            let escaped_lbl = escape_kdl_string(lbl);
            format!("    {key} hotkey-overlay-title=\"{escaped_lbl}\" {{ {body} }}")
        };
        push_dedup(key, line);
    }

    if !skipped_user_binds.is_empty() {
        let _ = writeln!(
            out,
            "\n// Atajos base omitidos para no sobrescribir binds del usuario en Niri: {}",
            skipped_user_binds.join(", ")
        );
    }
    if !entries.is_empty() {
        out.push_str("\nbinds {\n");
        for (_, line) in entries {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str("}\n");
    }

    out
}

/// Atomically writes `niri-system.kdl` while preserving existing user Niri binds,
/// validating syntax with `niri validate` first.
pub fn write_niri_system_atomic_with_user_binds(
    path: &Path,
    cfg: &SystemConfig,
    terminal: &str,
    existing_user_binds: &HashSet<String>,
) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let content = render_niri_system_kdl_with_user_binds(cfg, terminal, existing_user_binds);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("niri-system.kdl");
    let tmp = path.with_file_name(format!(".{base}.{}.{seq}.tmp", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }

    if let Ok(status) = Command::new("niri")
        .args(["validate", "-c"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        && !status.success()
    {
        let _ = fs::remove_file(&tmp);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "niri validate rechazó niri-system.kdl (revisa los atajos o distribución)",
        ));
    }

    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Applies all monitor positions, scales, rotations, and power states immediately via `niri msg output`.
pub fn apply_niri_outputs_live(monitors: &[MonitorConfig]) {
    let run = |args: &[&str]| {
        let _ = Command::new("niri")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    };
    for mon in monitors {
        let name = mon.name.trim();
        if name.is_empty() {
            continue;
        }
        if !mon.enabled {
            run(&["msg", "output", name, "off"]);
            continue;
        }
        run(&["msg", "output", name, "on"]);
        let scale = format!("{:.2}", f64::from(mon.scale_pct) / 100.0);
        let xs = mon.x.to_string();
        let ys = mon.y.to_string();
        run(&["msg", "output", name, "scale", &scale]);
        run(&[
            "msg",
            "output",
            name,
            "transform",
            mon.transform.as_niri_str(),
        ]);
        run(&["msg", "output", name, "position", "set", &xs, &ys]);
    }
}

/// Synchronizes `[system]` with `niri-system.kdl` and reports whether `~/.config/niri/config.kdl` includes it.
pub fn sync_niri_system(
    cfg: &SystemConfig,
    terminal: &str,
    paths: &EvokerPaths,
) -> io::Result<SystemSyncStatus> {
    sync_niri_system_opts(cfg, terminal, paths, true)
}

/// Synchronizes `[system]` with `niri-system.kdl`, optionally skipping live `niri msg output`
/// calls when only keybinds changed, and never overriding existing user Niri binds.
pub fn sync_niri_system_opts(
    cfg: &SystemConfig,
    terminal: &str,
    paths: &EvokerPaths,
    sync_outputs: bool,
) -> io::Result<SystemSyncStatus> {
    let target = paths.config_dir.join("niri-system.kdl");
    let niri_cfg = paths
        .config_dir
        .parent()
        .map(|p| p.join("niri/config.kdl"))
        .unwrap_or_else(|| PathBuf::from("niri/config.kdl"));
    let existing_user_binds =
        crate::sources::niri_binds_parser::discover_user_niri_bind_keys(&niri_cfg);
    write_niri_system_atomic_with_user_binds(&target, cfg, terminal, &existing_user_binds)?;
    if !cfg.enabled {
        return Ok(SystemSyncStatus::Disabled);
    }
    if sync_outputs {
        apply_niri_outputs_live(&cfg.monitors);
    }
    let included = fs::read_to_string(&niri_cfg)
        .ok()
        .is_some_and(|txt| txt.contains("niri-system.kdl"));
    Ok(if included {
        SystemSyncStatus::ActiveInNiri
    } else {
        SystemSyncStatus::NeedsNiriInclude
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_niri_outputs_json_with_positions() {
        let raw = r#"{"eDP-1":{"modes":[{"width":1920,"height":1080,"refresh_rate":60008}],"current_mode":0,"logical":{"x":0,"y":0,"width":1536,"height":864,"scale":1.25,"transform":"90"}},"HDMI-A-1":{"modes":[{"width":1920,"height":1080,"refresh_rate":60000}],"current_mode":0,"logical":{"x":1536,"y":0,"width":1920,"height":1080,"scale":1.0,"transform":"Normal"}}}"#;
        let list = parse_niri_outputs_json(raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "eDP-1");
        assert_eq!(list[0].logical_w, 1536);
        assert_eq!(list[0].scale_pct, 125);
        assert_eq!(list[1].name, "HDMI-A-1");
        assert_eq!(list[1].x, 1536);
    }

    #[test]
    fn renders_valid_kdl_with_monitors_and_window_keybinds() {
        let cfg = SystemConfig {
            enabled: true,
            monitors: vec![MonitorConfig {
                name: "eDP-1".to_owned(),
                scale_pct: 125,
                transform: OutputTransform::Normal,
                enabled: true,
                x: 0,
                y: 0,
            }],
            mouse_speed_pct: 40,
            mouse_accel_flat: true,
            keyboard_layout: "latam,us".to_owned(),
            ..SystemConfig::default()
        };
        let kdl = render_niri_system_kdl(&cfg, "foot");
        assert!(kdl.contains("output \"eDP-1\""));
        assert!(kdl.contains("position x=0 y=0"));
        assert!(kdl.contains("Mod+Q { close-window; }"));
        assert!(kdl.contains("Mod+O { toggle-overview; }"));
        assert!(kdl.contains("Mod+Return { spawn \"foot\"; }"));
    }

    #[test]
    fn skips_builtin_binds_that_collide_with_existing_user_niri_binds() {
        let mut cfg = SystemConfig {
            enabled: true,
            ..SystemConfig::default()
        };
        cfg.custom_binds
            .push(evoker_core::config::CustomBindConfig {
                key: "Mod+B".to_owned(),
                label: "Browser".to_owned(),
                action: "firefox".to_owned(),
            });
        let user_binds: HashSet<String> = ["mod+d", "mod+return"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let kdl = render_niri_system_kdl_with_user_binds(&cfg, "kitty", &user_binds);
        assert!(!kdl.contains("Mod+D {"));
        assert!(!kdl.contains("Mod+Return {"));
        assert!(kdl.contains("Mod+P {"));
        assert!(kdl.contains("Mod+B hotkey-overlay-title=\"Browser\""));
    }
}
