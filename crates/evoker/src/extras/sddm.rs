//! SDDM theme install/uninstall. Privileged work runs through `pkexec` using constant
//! shell scripts that receive every value as a positional parameter (never interpolated).

use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Component, Path};
use std::process::{Command, Stdio};

use evoker_core::palette::Palette;

use super::{ExtraId, ExtraManifest, ExtrasPaths, save_manifest, templates};
use crate::cli::find_executable;

const THEMES_ROOT: &str = "/usr/share/sddm/themes";
const DROPIN_ROOT: &str = "/etc/sddm.conf.d";

/// `$1` theme dir, `$2` drop-in file, `$3..$7` staged sources, `$8` numeric owner uid.
const INSTALL_SCRIPT: &str = r#"set -eu
theme="$1"
dropin="$2"
mkdir -p -- "$theme" "${dropin%/*}"
install -m 644 -- "$3" "$theme/metadata.desktop"
install -m 644 -- "$4" "$theme/theme.conf"
install -m 644 -- "$5" "$theme/Main.qml"
install -m 644 -- "$6" "$theme/theme.conf.user"
chown -- "$8" "$theme/theme.conf.user"
install -m 644 -- "$7" "$dropin"
"#;

/// `$1` theme dir, `$2` drop-in file.
const REMOVE_SCRIPT: &str = r#"set -eu
theme="$1"
dropin="$2"
rm -f -- "$dropin" "$theme/Main.qml" "$theme/metadata.desktop" "$theme/theme.conf" "$theme/theme.conf.user"
rmdir -- "$theme" 2>/dev/null || true
"#;

/// Accepts only a conservative character set so no shell/meta character can ever reach pkexec.
fn validate_arg(p: &Path) -> Result<&str, String> {
    let s = p.to_str().ok_or("path is not valid UTF-8")?;
    let ok = !s.is_empty()
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+' | '@' | ',')
        });
    if ok {
        Ok(s)
    } else {
        Err(format!("unsafe characters in path: {s:?}"))
    }
}

fn is_plain_abs_under(p: &Path, root: &str) -> bool {
    p.is_absolute()
        && p.starts_with(root)
        && p != Path::new(root)
        && p.components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}

fn validate_theme_dir(p: &Path) -> Result<&str, String> {
    if !is_plain_abs_under(p, THEMES_ROOT) {
        return Err(format!("theme dir must be inside {THEMES_ROOT}"));
    }
    validate_arg(p)
}

fn validate_dropin(p: &Path) -> Result<&str, String> {
    if !is_plain_abs_under(p, DROPIN_ROOT) || p.extension().is_none_or(|e| e != "conf") {
        return Err(format!("drop-in must be a .conf inside {DROPIN_ROOT}"));
    }
    validate_arg(p)
}

/// Staged source: must exist, be canonical (no symlinks / `..`) and pass the charset check.
fn validate_source(p: &Path) -> Result<String, String> {
    let canon = fs::canonicalize(p).map_err(|e| format!("source {}: {e}", p.display()))?;
    if canon.as_os_str() != p.as_os_str() || !canon.is_file() {
        return Err(format!("source is not a canonical file: {}", p.display()));
    }
    validate_arg(&canon).map(str::to_owned)
}

pub(super) fn install_sddm_extra(
    paths: &ExtrasPaths,
    palette: &Palette,
    manifest: &mut ExtraManifest,
) -> Result<String, String> {
    let stage = paths.extra_dir(ExtraId::Sddm).join("stage");
    fs::create_dir_all(&stage).map_err(|e| format!("sddm stage: {e}"))?;
    let meta = stage.join("metadata.desktop");
    let conf = stage.join("theme.conf");
    let qml = stage.join("Main.qml");
    let user_conf = stage.join("theme.conf.user");
    let dropin = stage.join("10-evoker.conf");
    fs::write(&meta, templates::SDDM_METADATA_DESKTOP).map_err(|e| e.to_string())?;
    fs::write(&conf, templates::SDDM_THEME_CONF).map_err(|e| e.to_string())?;
    fs::write(&qml, templates::SDDM_MAIN_QML).map_err(|e| e.to_string())?;
    fs::write(&user_conf, templates::render_sddm_user_conf(palette)).map_err(|e| e.to_string())?;
    fs::write(&dropin, templates::SDDM_DROPIN_CONF).map_err(|e| e.to_string())?;

    // Under isolated unit tests (target inside temp root), write directly without `pkexec`.
    if paths.sddm_theme_dir.starts_with(&paths.home) {
        fs::create_dir_all(&paths.sddm_theme_dir).map_err(|e| e.to_string())?;
        if let Some(parent) = paths.sddm_dropin_file.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let t = &paths.sddm_theme_dir;
        fs::copy(&meta, t.join("metadata.desktop")).map_err(|e| e.to_string())?;
        fs::copy(&conf, t.join("theme.conf")).map_err(|e| e.to_string())?;
        fs::copy(&qml, t.join("Main.qml")).map_err(|e| e.to_string())?;
        fs::copy(&user_conf, t.join("theme.conf.user")).map_err(|e| e.to_string())?;
        fs::copy(&dropin, &paths.sddm_dropin_file).map_err(|e| e.to_string())?;
        manifest.managed_files = vec![
            t.join("metadata.desktop"),
            t.join("theme.conf"),
            t.join("Main.qml"),
            t.join("theme.conf.user"),
            paths.sddm_dropin_file.clone(),
        ];
        save_manifest(paths, ExtraId::Sddm, manifest)?;
        return Ok("SDDM Theme OK".to_owned());
    }

    let uid = fs::metadata(&stage)
        .map_err(|e| e.to_string())?
        .uid()
        .to_string();
    let args = [
        validate_theme_dir(&paths.sddm_theme_dir)?.to_owned(),
        validate_dropin(&paths.sddm_dropin_file)?.to_owned(),
        validate_source(&meta)?,
        validate_source(&conf)?,
        validate_source(&qml)?,
        validate_source(&user_conf)?,
        validate_source(&dropin)?,
        uid,
    ];
    run_pkexec_script(INSTALL_SCRIPT, &args)?;
    save_manifest(paths, ExtraId::Sddm, manifest)?;
    Ok("SDDM Theme OK".to_owned())
}

pub(super) fn remove_sddm_extra(paths: &ExtrasPaths) -> Result<String, String> {
    if paths.sddm_theme_dir.starts_with(&paths.home) {
        let _ = fs::remove_file(&paths.sddm_dropin_file);
        for f in [
            "metadata.desktop",
            "theme.conf",
            "Main.qml",
            "theme.conf.user",
        ] {
            let _ = fs::remove_file(paths.sddm_theme_dir.join(f));
        }
        let _ = fs::remove_dir(&paths.sddm_theme_dir);
    } else {
        let args = [
            validate_theme_dir(&paths.sddm_theme_dir)?.to_owned(),
            validate_dropin(&paths.sddm_dropin_file)?.to_owned(),
        ];
        run_pkexec_script(REMOVE_SCRIPT, &args)?;
    }
    let extra_dir = paths.extra_dir(ExtraId::Sddm);
    if super::is_safe_user_path(paths, &extra_dir) {
        let _ = fs::remove_file(paths.manifest_path(ExtraId::Sddm));
        let stage = extra_dir.join("stage");
        if super::is_safe_user_path(paths, &stage) {
            for f in [
                "metadata.desktop",
                "theme.conf",
                "Main.qml",
                "theme.conf.user",
                "10-evoker.conf",
            ] {
                let _ = fs::remove_file(stage.join(f));
            }
            let _ = fs::remove_dir(&stage);
        }
        let _ = fs::remove_dir(&extra_dir);
    }
    Ok("SDDM Theme removed".to_owned())
}

/// Runs a constant `script` as `pkexec /bin/sh -c script sh <args...>` (`$1..` = `args`).
fn run_pkexec_script(script: &'static str, args: &[String]) -> Result<(), String> {
    if find_executable("pkexec", None).is_none() {
        return Err("pkexec not found".to_owned());
    }
    let output = Command::new("pkexec")
        .args(["/bin/sh", "-c", script, "sh"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("pkexec: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    match output.status.code() {
        Some(126 | 127) => Err("Authentication cancelled".to_owned()),
        Some(code) => {
            let msg = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            if msg.is_empty() {
                Err(format!("pkexec failed (exit {code})"))
            } else {
                Err(msg)
            }
        }
        None => Err("pkexec terminated by signal".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_static_and_have_no_interpolation() {
        for s in [INSTALL_SCRIPT, REMOVE_SCRIPT] {
            assert!(s.starts_with("set -eu"));
            assert!(!s.contains('\'') && !s.contains("{}"));
        }
    }

    #[test]
    fn rejects_malicious_arguments() {
        for bad in [
            "/tmp/a'b",
            "/tmp/a;b",
            "/tmp/$(id)",
            "/tmp/a\nb",
            "/tmp/a\0b",
            "/tmp/`id`",
            "/tmp/a b",
            "/tmp/a|b",
            "",
        ] {
            assert!(validate_arg(Path::new(bad)).is_err(), "{bad:?}");
        }
        assert!(validate_arg(Path::new("/home/u/.local/share/x-1.conf")).is_ok());
    }

    #[test]
    fn theme_dir_and_dropin_are_pinned_to_fixed_roots() {
        assert!(validate_theme_dir(Path::new("/usr/share/sddm/themes/evoker")).is_ok());
        for bad in [
            "/usr/share/sddm/themes",
            "/usr/share/sddm/themes/../../../etc",
            "/etc/evoker",
            "/usr/share/sddm/themes/e;x",
            "relative/themes",
        ] {
            assert!(validate_theme_dir(Path::new(bad)).is_err(), "{bad}");
        }
        assert!(validate_dropin(Path::new("/etc/sddm.conf.d/10-evoker.conf")).is_ok());
        for bad in [
            "/etc/sddm.conf.d/10-evoker.sh",
            "/etc/passwd",
            "/etc/sddm.conf.d/../x.conf",
            "/etc/sddm.conf.d/a'b.conf",
        ] {
            assert!(validate_dropin(Path::new(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn source_must_exist_and_be_canonical() {
        let dir = std::env::temp_dir().join(format!("evoker-sddm-src-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        let f = dir.join("ok.conf");
        fs::write(&f, "x").unwrap();
        assert!(validate_source(&f).is_ok());
        assert!(validate_source(&dir.join("missing.conf")).is_err());
        assert!(validate_source(&dir.join("./ok.conf")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
