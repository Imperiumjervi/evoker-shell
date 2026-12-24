//! File- and environment-based diagnostic checks for `evoker fixer` (config, logs, fonts, PAM, idle).

use std::fs;
use std::path::{Path, PathBuf};

use evoker_core::config::{Config, EvokerPaths};

use crate::render::text::candidate_font_paths;
use crate::sources::pam_auth::resolve_pam_service_in;

use super::fixer::{CheckStatus, DiagnosticCheck};
use super::{CliEnv, find_executable};

const CJK_FALLBACK_CANDIDATES: [&str; 5] = [
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto/NotoSansCJK-Regular.ttc",
];

/// Evaluates `config.toml` syntax and schema without mutating anything.
pub fn check_config(config_path: Option<PathBuf>) -> (DiagnosticCheck, Config) {
    let Some(path) = config_path else {
        return (
            DiagnosticCheck {
                id: "config".to_owned(),
                category: "config".to_owned(),
                status: CheckStatus::Warn,
                message: "no se pudo resolver XDG_CONFIG_HOME/HOME; usando valores por defecto"
                    .to_owned(),
                hint: None,
            },
            Config::default(),
        );
    };
    if !path.is_file() {
        return (
            DiagnosticCheck {
                id: "config".to_owned(),
                category: "config".to_owned(),
                status: CheckStatus::Warn,
                message: format!("no existe `{}`; usando valores por defecto", path.display()),
                hint: Some(
                    "Copia `config/config.example.toml` o guarda cambios desde `evoker ctl settings`."
                        .to_owned(),
                ),
            },
            Config::default(),
        );
    }
    match Config::from_file(&path) {
        Ok(cfg) => (
            DiagnosticCheck {
                id: "config".to_owned(),
                category: "config".to_owned(),
                status: CheckStatus::Ok,
                message: format!("configuración válida en `{}`", path.display()),
                hint: None,
            },
            cfg,
        ),
        Err(err) => (
            DiagnosticCheck {
                id: "config".to_owned(),
                category: "config".to_owned(),
                status: CheckStatus::Fail,
                message: format!("`{}` tiene errores: {err}", path.display()),
                hint: Some(
                    "Corrige la clave reportada en config.toml (se rechazan campos desconocidos)."
                        .to_owned(),
                ),
            },
            Config::default(),
        ),
    }
}

/// Evaluates `crash.log` without modifying it.
#[must_use]
pub fn evaluate_crash_log(crash_log: Option<&Path>) -> DiagnosticCheck {
    let Some(path) = crash_log else {
        return DiagnosticCheck {
            id: "crash_log".to_owned(),
            category: "logs".to_owned(),
            status: CheckStatus::Warn,
            message: "no se pudo resolver XDG_STATE_HOME/HOME para revisar crash.log".to_owned(),
            hint: None,
        };
    };
    if !path.is_file() {
        return DiagnosticCheck {
            id: "crash_log".to_owned(),
            category: "logs".to_owned(),
            status: CheckStatus::Ok,
            message: format!("sin crashes registrados (`{}` ausente)", path.display()),
            hint: None,
        };
    }
    let Ok(contents) = fs::read_to_string(path) else {
        return DiagnosticCheck {
            id: "crash_log".to_owned(),
            category: "logs".to_owned(),
            status: CheckStatus::Warn,
            message: format!("no se pudo leer `{}`", path.display()),
            hint: Some("Verifica permisos de lectura del archivo de log.".to_owned()),
        };
    };
    if contents.trim().is_empty() {
        return DiagnosticCheck {
            id: "crash_log".to_owned(),
            category: "logs".to_owned(),
            status: CheckStatus::Ok,
            message: format!("`{}` vacío (sin crashes)", path.display()),
            hint: None,
        };
    }
    let entries = contents
        .lines()
        .filter(|l| l.starts_with("=== ") && (l.contains("panic") || l.contains("fatal")))
        .count()
        .max(1);
    let last_msg = contents
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("message: "))
        .unwrap_or("revisa el contenido del log");
    DiagnosticCheck {
        id: "crash_log".to_owned(),
        category: "logs".to_owned(),
        status: CheckStatus::Warn,
        message: format!(
            "{entries} registro(s) en `{}` ({} B) — último: {last_msg}",
            path.display(),
            contents.len()
        ),
        hint: Some(format!(
            "Inspecciona con `tail -n 40 {}` y bórralo si ya se resolvió.",
            path.display()
        )),
    }
}

#[must_use]
pub fn evaluate_daemon_log(path: &Path) -> DiagnosticCheck {
    let size = fs::metadata(path).map_or(0, |m| m.len());
    DiagnosticCheck {
        id: "daemon_log".to_owned(),
        category: "logs".to_owned(),
        status: CheckStatus::Ok,
        message: format!(
            "log de daemon disponible en `{}` ({size} B)",
            path.display()
        ),
        hint: None,
    }
}

/// Checks fixed primary + cross-distro fallback font paths without fontconfig scanning.
#[must_use]
pub fn evaluate_fonts(configured_primary: &Path) -> DiagnosticCheck {
    let candidates = candidate_font_paths(configured_primary);
    if let Some(found) = candidates.iter().find(|p| p.is_file()) {
        let fallback_note = if found == configured_primary {
            String::new()
        } else {
            format!(" (respaldo de `{}`)", configured_primary.display())
        };
        DiagnosticCheck {
            id: "fonts".to_owned(),
            category: "fuentes".to_owned(),
            status: CheckStatus::Ok,
            message: format!(
                "fuente fija encontrada: `{}`{fallback_note}",
                found.display()
            ),
            hint: None,
        }
    } else {
        DiagnosticCheck {
            id: "fonts".to_owned(),
            category: "fuentes".to_owned(),
            status: CheckStatus::Fail,
            message: format!(
                "no se encontró ninguna fuente fija usable (principal: `{}`)",
                configured_primary.display()
            ),
            hint: Some(
                "Instala `JetBrains Mono` o `DejaVu Sans Mono` (ej. `sh scripts/install.sh --install-deps`)."
                    .to_owned(),
            ),
        }
    }
}

#[must_use]
pub fn evaluate_cjk_font() -> DiagnosticCheck {
    if let Some(found) = CJK_FALLBACK_CANDIDATES
        .iter()
        .map(Path::new)
        .find(|p| p.is_file())
    {
        DiagnosticCheck {
            id: "fonts_cjk".to_owned(),
            category: "fuentes".to_owned(),
            status: CheckStatus::Ok,
            message: format!("respaldo CJK opcional disponible: `{}`", found.display()),
            hint: None,
        }
    } else {
        DiagnosticCheck {
            id: "fonts_cjk".to_owned(),
            category: "fuentes".to_owned(),
            status: CheckStatus::Warn,
            message: "sin fuente CJK opcional (Noto Sans CJK)".to_owned(),
            hint: Some(
                "Opcional: instala `noto-fonts-cjk` / `media-fonts/noto-cjk` para títulos en japonés/chino/coreano."
                    .to_owned(),
            ),
        }
    }
}

/// Evaluates PAM lockscreen service configuration inside `pam_dir` (`/etc/pam.d`).
#[must_use]
pub fn evaluate_pam_dir(pam_dir: &Path) -> DiagnosticCheck {
    let service = resolve_pam_service_in(pam_dir);
    let service_path = pam_dir.join(service);
    if !service_path.is_file() {
        return DiagnosticCheck {
            id: "pam".to_owned(),
            category: "pam".to_owned(),
            status: CheckStatus::Fail,
            message: format!(
                "no existe configuración PAM `{}` ni `{}`",
                pam_dir.join("evoker").display(),
                service_path.display()
            ),
            hint: Some(
                "Instala/configura PAM (`/etc/pam.d/login` o `/etc/pam.d/evoker`) para desbloquear la pantalla."
                    .to_owned(),
            ),
        };
    }

    match fs::File::open(&service_path) {
        Ok(_) => DiagnosticCheck {
            id: "pam".to_owned(),
            category: "pam".to_owned(),
            status: CheckStatus::Ok,
            message: format!(
                "servicio PAM `{service}` legible en `{}`",
                service_path.display()
            ),
            hint: None,
        },
        Err(err) => DiagnosticCheck {
            id: "pam".to_owned(),
            category: "pam".to_owned(),
            status: CheckStatus::Warn,
            message: format!(
                "servicio PAM `{service}` existe en `{}` pero no es legible por el usuario ({err})",
                service_path.display()
            ),
            hint: Some("Verifica permisos de `/etc/pam.d` si el desbloqueo falla.".to_owned()),
        },
    }
}

#[must_use]
pub fn check_idle_tooling(
    env: &CliEnv,
    cfg: &Config,
    paths: Option<&EvokerPaths>,
) -> DiagnosticCheck {
    let idle_active = cfg.idle.lock_timeout_secs > 0
        || cfg.idle.dpms_timeout_secs > 0
        || cfg.idle.suspend_timeout_secs > 0
        || cfg.idle.lock_before_sleep;
    let has_swayidle = find_executable("swayidle", env.home.as_deref()).is_some();
    let conf_exists = paths.is_some_and(|p| p.config_dir.join("swayidle.conf").is_file());

    if has_swayidle {
        let note = if conf_exists {
            "swayidle disponible y swayidle.conf presente"
        } else {
            "swayidle disponible (swayidle.conf se generará al guardar en 5:ENERGÍA)"
        };
        DiagnosticCheck {
            id: "idle".to_owned(),
            category: "energia".to_owned(),
            status: CheckStatus::Ok,
            message: note.to_owned(),
            hint: None,
        }
    } else if idle_active {
        DiagnosticCheck {
            id: "idle".to_owned(),
            category: "energia".to_owned(),
            status: CheckStatus::Warn,
            message: "bloqueo/suspensión automática configurados, pero falta `swayidle`".to_owned(),
            hint: Some(
                "Instala `swayidle` para activar los temporizadores de `5:ENERGÍA`.".to_owned(),
            ),
        }
    } else {
        DiagnosticCheck {
            id: "idle".to_owned(),
            category: "energia".to_owned(),
            status: CheckStatus::Ok,
            message: "swayidle opcional no instalado (temporizadores de inactividad desactivados)"
                .to_owned(),
            hint: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{check_config, evaluate_crash_log, evaluate_fonts, evaluate_pam_dir};
    use crate::cli::fixer::{CheckStatus, DiagnosticCheck, DiagnosticReport, format_human_report};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(format!("/tmp/evoker-fixer-{label}-{}-{n}", process::id()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn evaluates_crash_log_absent_empty_and_populated() {
        let dir = temp_dir("crash");
        let log = dir.join("crash.log");

        let absent = evaluate_crash_log(Some(&log));
        assert_eq!(absent.status, CheckStatus::Ok);

        let _ = fs::write(&log, "");
        let empty = evaluate_crash_log(Some(&log));
        assert_eq!(empty.status, CheckStatus::Ok);

        let _ = fs::write(
            &log,
            "=== evoker fatal error ===\nmessage: font missing\n====================\n",
        );
        let populated = evaluate_crash_log(Some(&log));
        assert_eq!(populated.status, CheckStatus::Warn);
        assert!(populated.message.contains("font missing"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn evaluates_pam_directory_fallback_and_missing() {
        let dir = temp_dir("pam");
        assert_eq!(evaluate_pam_dir(&dir).status, CheckStatus::Fail);

        let _ = fs::write(dir.join("login"), "auth required pam_unix.so\n");
        let fallback = evaluate_pam_dir(&dir);
        assert_eq!(fallback.status, CheckStatus::Ok);
        assert!(fallback.message.contains("`login`"));

        let _ = fs::write(dir.join("evoker"), "auth include system-auth\n");
        let dedicated = evaluate_pam_dir(&dir);
        assert_eq!(dedicated.status, CheckStatus::Ok);
        assert!(dedicated.message.contains("`evoker`"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn evaluates_config_valid_and_invalid_and_formats_report() {
        let dir = temp_dir("cfg");
        let cfg_path = dir.join("config.toml");

        let _ = fs::write(&cfg_path, "[general]\nfont_size = 13\n");
        let (ok_check, loaded) = check_config(Some(cfg_path.clone()));
        assert_eq!(ok_check.status, CheckStatus::Ok);
        assert_eq!(loaded.general.font_size, 13);

        let _ = fs::write(&cfg_path, "[general]\nunknown_key = 42\n");
        let (bad_check, _) = check_config(Some(cfg_path));
        assert_eq!(bad_check.status, CheckStatus::Fail);

        let font_file = dir.join("TestFont.ttf");
        let _ = fs::write(&font_file, b"font");
        assert_eq!(evaluate_fonts(&font_file).status, CheckStatus::Ok);

        let report = DiagnosticReport::from_checks(vec![
            ok_check,
            bad_check,
            DiagnosticCheck {
                id: "sample".to_owned(),
                category: "logs".to_owned(),
                status: CheckStatus::Warn,
                message: "aviso".to_owned(),
                hint: Some("accion".to_owned()),
            },
        ]);
        assert_eq!(report.summary.ok, 1);
        assert_eq!(report.summary.warn, 1);
        assert_eq!(report.summary.fail, 1);
        let rendered = format_human_report(&report);
        assert!(rendered.contains("[OK  ]"));
        assert!(rendered.contains("[FAIL]"));
        assert!(rendered.contains("-> accion"));

        let _ = fs::remove_dir_all(&dir);
    }
}
