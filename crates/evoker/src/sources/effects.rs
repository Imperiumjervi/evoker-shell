//! Opt-in Niri compositor blur rules (`$XDG_CONFIG_HOME/evoker/niri-effects.kdl`).
//!
//! Pure atomic KDL generation with zero background threads or timers: Niri automatically
//! hot-reloads included `.kdl` files whenever `niri-effects.kdl` is atomically replaced.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use evoker_core::config::{EffectsConfig, EvokerPaths};

/// Layer-shell namespace regex covering interactive Evoker surfaces (never wallpaper/backdrop/lock).
pub const NIRI_BLUR_NAMESPACE_REGEX: &str = "^evoker:(bar-|launcher|quick|settings|apps|monitors|keybinds|media|lyrics|calendar|audio|metrics|power|tray|osd|notifications|widget-|gallery)";

/// Outcome of synchronizing `[effects]` with `$XDG_CONFIG_HOME/evoker/niri-effects.kdl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectsSyncStatus {
    /// `niri-effects.kdl` updated and already referenced by `~/.config/niri/config.kdl`.
    ActiveInNiri,
    /// `niri-effects.kdl` updated with blur enabled, but `niri/config.kdl` does not include it yet.
    NeedsNiriInclude,
    /// `niri-effects.kdl` updated with compositor blur disabled.
    Disabled,
}

/// Renders the Niri `layer-rule` KDL fragment for `[effects]`.
///
/// Always produces valid KDL syntax even when `compositor_blur == false` so an `include`
/// directive in `~/.config/niri/config.kdl` never fails `niri validate`.
#[must_use]
pub fn render_niri_effects_kdl(effects: &EffectsConfig) -> String {
    let mut out = String::with_capacity(384);
    out.push_str("// Auto-generado por Evoker Shell ([effects] en config.toml).\n");
    out.push_str(
        "// Incluir en ~/.config/niri/config.kdl con: include \"../evoker/niri-effects.kdl\"\n",
    );

    if !effects.compositor_blur {
        out.push_str("// Blur del compositor desactivado en [effects].\n");
        return out;
    }

    let noise = f64::from(effects.blur_noise_pct) / 100.0;
    let saturation = f64::from(effects.blur_saturation_pct) / 100.0;
    let xray = if effects.blur_xray { "true" } else { "false" };

    out.push_str("\nlayer-rule {\n");
    let _ = writeln!(out, "    match namespace=\"{NIRI_BLUR_NAMESPACE_REGEX}\"");
    out.push_str("    background-effect {\n");
    out.push_str("        blur true\n");
    let _ = writeln!(out, "        xray {xray}");
    let _ = writeln!(out, "        noise {noise:.2}");
    let _ = writeln!(out, "        saturation {saturation:.2}");
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

/// Atomically writes `niri-effects.kdl` into `path` using a sibling temporary file + `rename`.
pub fn write_niri_effects_atomic(path: &Path, effects: &EffectsConfig) -> io::Result<()> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let content = render_niri_effects_kdl(effects);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let base = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("niri-effects.kdl");
    let tmp_name = format!(".{base}.{}.{seq}.tmp", std::process::id());
    let tmp_path = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_res = (|| -> io::Result<()> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Returns `true` if the sibling Niri config (`<config_home>/niri/config.kdl`) references
/// `niri-effects.kdl` in an uncommented `include` line.
#[must_use]
pub fn niri_config_includes_effects(paths: &EvokerPaths) -> bool {
    let Some(config_home) = paths.config_dir.parent() else {
        return false;
    };
    let niri_cfg = config_home.join("niri").join("config.kdl");
    let Ok(text) = fs::read_to_string(niri_cfg) else {
        return false;
    };
    text.lines().any(|line| {
        let trimmed = line.trim();
        !trimmed.starts_with("//")
            && trimmed.starts_with("include")
            && trimmed.contains("niri-effects.kdl")
    })
}

/// Regenerates `niri-effects.kdl` atomically and reports whether Niri already includes it.
pub fn sync_niri_effects(
    effects: &EffectsConfig,
    paths: &EvokerPaths,
) -> Result<EffectsSyncStatus, String> {
    let kdl_path = paths.niri_effects_file();
    write_niri_effects_atomic(&kdl_path, effects)
        .map_err(|err| format!("error al escribir niri-effects.kdl: {err}"))?;

    if !effects.compositor_blur {
        return Ok(EffectsSyncStatus::Disabled);
    }
    if niri_config_includes_effects(paths) {
        Ok(EffectsSyncStatus::ActiveInNiri)
    } else {
        Ok(EffectsSyncStatus::NeedsNiriInclude)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kdl_rendering_handles_disabled_and_enabled_states() {
        let disabled = render_niri_effects_kdl(&EffectsConfig::default());
        assert!(!disabled.contains("layer-rule"));
        assert!(disabled.contains("desactivado"));

        let enabled = render_niri_effects_kdl(&EffectsConfig {
            compositor_blur: true,
            blur_xray: true,
            blur_noise_pct: 4,
            blur_saturation_pct: 135,
            ..EffectsConfig::default()
        });
        assert!(enabled.contains("layer-rule {"));
        assert!(enabled.contains("blur true"));
        assert!(enabled.contains("xray true"));
        assert!(enabled.contains("noise 0.04"));
        assert!(enabled.contains("saturation 1.35"));
        assert!(!enabled.contains("lock"));
        assert!(!enabled.contains("wallpaper"));
    }

    #[test]
    fn atomic_write_and_include_detection_work() {
        let root = std::env::temp_dir().join(format!("evoker-effects-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let evoker_dir = root.join("evoker");
        let niri_dir = root.join("niri");
        fs::create_dir_all(&niri_dir).expect("create niri dir");
        let paths = EvokerPaths {
            config_dir: evoker_dir.clone(),
            cache_dir: root.join("cache"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            runtime_dir: None,
        };

        let mut cfg = EffectsConfig {
            compositor_blur: true,
            ..EffectsConfig::default()
        };
        assert_eq!(
            sync_niri_effects(&cfg, &paths),
            Ok(EffectsSyncStatus::NeedsNiriInclude)
        );
        assert!(paths.niri_effects_file().is_file());

        fs::write(
            niri_dir.join("config.kdl"),
            "// include \"../evoker/niri-effects.kdl\"\ninclude \"../evoker/niri-effects.kdl\"\n",
        )
        .expect("write niri config");
        assert_eq!(
            sync_niri_effects(&cfg, &paths),
            Ok(EffectsSyncStatus::ActiveInNiri)
        );

        cfg.compositor_blur = false;
        assert_eq!(
            sync_niri_effects(&cfg, &paths),
            Ok(EffectsSyncStatus::Disabled)
        );

        let _ = fs::remove_dir_all(&root);
    }
}
