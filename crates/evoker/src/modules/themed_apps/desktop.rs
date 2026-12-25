//! Direct-config themed apps (`btop`, terminals, `GTK 3/4`, `Vesktop / Spicetify`)
//! with automatic one-time backup and clean restore.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use evoker_core::palette::Palette;
use serde_json::Value;

use super::backend::{ThemedAppsPaths, backup_once, restore_or_remove, write_atomic};
use super::generators::{
    render_alacritty_colors, render_btop_theme, render_foot_colors, render_gtk_css,
    render_kitty_theme, render_spicetify_color_ini, render_spicetify_user_css, render_vesktop_css,
};

pub(super) fn signal_proc(signal: &str, name: &str) {
    let _ = Command::new("pkill")
        .args([signal, "-x", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn patch_btop_conf(txt: &str, theme: &str, rounded: &str) -> String {
    let mut out = String::with_capacity(txt.len() + 32);
    let mut found_theme = false;
    let mut found_round = false;
    for line in txt.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("color_theme") && trimmed.contains('=') {
            out.push_str(&format!("color_theme = \"{theme}\"\n"));
            found_theme = true;
        } else if trimmed.starts_with("rounded_corners") && trimmed.contains('=') {
            out.push_str(&format!("rounded_corners = {rounded}\n"));
            found_round = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !found_theme {
        out.push_str(&format!("color_theme = \"{theme}\"\n"));
    }
    if !found_round {
        out.push_str(&format!("rounded_corners = {rounded}\n"));
    }
    out
}

pub fn set_btop_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    let bak = paths.backup_dir();
    let conf = paths.btop_conf();
    if enabled {
        let theme = render_btop_theme(palette);
        write_atomic(&paths.btop_theme(), theme.as_bytes(), false).map_err(|e| e.to_string())?;
        if conf.is_file() {
            backup_once(&conf, &bak, "btop.conf").map_err(|e| e.to_string())?;
            let orig =
                fs::read_to_string(&conf).map_err(|e| format!("no se pudo leer btop.conf: {e}"))?;
            let patched = patch_btop_conf(&orig, "evoker", "false");
            write_atomic(&conf, patched.as_bytes(), false).map_err(|e| e.to_string())?;
        }
        write_atomic(&paths.marker_file("btop"), b"1\n", false).map_err(|e| e.to_string())?;
        signal_proc("-USR2", "btop");
        Ok("btop tematizado (cuadrado + paleta viva)")
    } else {
        let _ = restore_or_remove(&conf, &bak, "btop.conf");
        let _ = fs::remove_file(paths.btop_theme());
        let _ = fs::remove_file(paths.marker_file("btop"));
        signal_proc("-USR2", "btop");
        Ok("btop restaurado desde respaldo")
    }
}

pub fn set_terminals_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    let bak = paths.backup_dir();
    let targets = [
        (
            paths.foot_colors(),
            "foot-colors.ini",
            render_foot_colors(palette),
        ),
        (
            paths.kitty_theme(),
            "kitty-theme.conf",
            render_kitty_theme(palette),
        ),
        (
            paths.alacritty_colors(),
            "alacritty-colors.toml",
            render_alacritty_colors(palette),
        ),
    ];
    if enabled {
        for (dst, bak_name, content) in targets {
            if dst.parent().is_some_and(Path::is_dir) {
                backup_once(&dst, &bak, bak_name).map_err(|e| e.to_string())?;
                write_atomic(&dst, content.as_bytes(), false).map_err(|e| e.to_string())?;
            }
        }
        write_atomic(&paths.marker_file("terminals"), b"1\n", false).map_err(|e| e.to_string())?;
        signal_proc("-USR1", "kitty");
        Ok("Terminales (Foot/Kitty/Alacritty) tematizadas")
    } else {
        for (dst, bak_name, _) in targets {
            let _ = restore_or_remove(&dst, &bak, bak_name);
        }
        let _ = fs::remove_file(paths.marker_file("terminals"));
        signal_proc("-USR1", "kitty");
        Ok("Terminales restauradas desde respaldo")
    }
}

pub fn set_gtk_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    let bak = paths.backup_dir();
    let css = render_gtk_css(palette);
    let targets = [
        (paths.gtk3_css(), "gtk3.css"),
        (paths.gtk4_css(), "gtk4.css"),
    ];
    if enabled {
        for (dst, bak_name) in targets {
            backup_once(&dst, &bak, bak_name).map_err(|e| e.to_string())?;
            write_atomic(&dst, css.as_bytes(), false).map_err(|e| e.to_string())?;
        }
        write_atomic(&paths.marker_file("gtk"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("GTK 3 & 4 tematizados (TUI cuadrado)")
    } else {
        for (dst, bak_name) in targets {
            let _ = restore_or_remove(&dst, &bak, bak_name);
        }
        let _ = fs::remove_file(paths.marker_file("gtk"));
        Ok("GTK 3 & 4 restaurados desde respaldo")
    }
}

pub fn set_desktop_apps_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    let bak = paths.backup_dir();
    let v_theme = paths.vesktop_theme();
    let v_settings = paths.vesktop_settings();
    let sp_dir = paths.spicetify_dir();
    if enabled {
        if paths.config_home.join("vesktop").is_dir() {
            let css = render_vesktop_css(palette);
            write_atomic(&v_theme, css.as_bytes(), false).map_err(|e| e.to_string())?;
            if v_settings.is_file() {
                backup_once(&v_settings, &bak, "vesktop-settings.json")
                    .map_err(|e| e.to_string())?;
                if let Ok(raw) = fs::read_to_string(&v_settings)
                    && let Ok(mut json) = serde_json::from_str::<Value>(&raw)
                    && let Some(obj) = json.as_object_mut()
                {
                    obj.insert(
                        "enabledThemes".to_owned(),
                        serde_json::json!(["evoker-dynamic.theme.css"]),
                    );
                    if let Ok(mut out) = serde_json::to_string_pretty(&json) {
                        out.push('\n');
                        let _ = write_atomic(&v_settings, out.as_bytes(), false);
                    }
                }
            }
        }
        if paths.config_home.join("spicetify").is_dir() {
            let ini = render_spicetify_color_ini(palette);
            write_atomic(&sp_dir.join("color.ini"), ini.as_bytes(), false)
                .map_err(|e| e.to_string())?;
            write_atomic(
                &sp_dir.join("user.css"),
                render_spicetify_user_css().as_bytes(),
                false,
            )
            .map_err(|e| e.to_string())?;
        }
        write_atomic(&paths.marker_file("desktop_apps"), b"1\n", false)
            .map_err(|e| e.to_string())?;
        Ok("Vesktop / Spicetify tematizados")
    } else {
        let _ = restore_or_remove(&v_settings, &bak, "vesktop-settings.json");
        let _ = fs::remove_file(&v_theme);
        let _ = fs::remove_file(sp_dir.join("color.ini"));
        let _ = fs::remove_file(sp_dir.join("user.css"));
        let _ = fs::remove_dir(&sp_dir);
        let _ = fs::remove_file(paths.marker_file("desktop_apps"));
        Ok("Vesktop / Spicetify restaurados")
    }
}
