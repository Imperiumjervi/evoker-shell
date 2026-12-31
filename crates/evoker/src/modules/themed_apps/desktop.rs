//! Direct-config themed apps (`btop`, terminals + `fish`, `GTK 3/4`, `Vesktop / Spicetify`)
//! with automatic one-time backups in `~/.local/state/evoker/backups/apps/` and clean
//! session suspend/resume so no Evoker theme leaks when switching to another shell.

use std::fs;
use std::path::Path;
#[cfg(not(test))]
use std::process::{Command, Stdio};

use evoker_core::palette::Palette;
use serde_json::Value;

use super::backend::{ThemedAppsPaths, backup_once, restore_or_remove, write_atomic};
use super::generators::{
    render_alacritty_colors, render_btop_theme, render_fish_palette, render_foot_colors,
    render_gtk_css, render_kitty_theme, render_spicetify_color_ini, render_spicetify_user_css,
    render_terminal_sequences, render_vesktop_css,
};

const KITTY_WRAPPER_SH: &str = include_str!("../../../../../config/apps/kitty/evoker-kitty.sh");
const FISH_THEME_SCRIPT: &str = include_str!("../../../../../config/apps/fish/evoker-theme.fish");

#[cfg(not(test))]
pub(super) fn signal_proc(signal: &str, name: &str) {
    let _ = Command::new("pkill")
        .args([signal, "-x", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
pub(super) fn signal_proc(_signal: &str, _name: &str) {}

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

/// Writes Evoker's isolated terminal & fish palette assets under `~/.local/state/evoker/themes/`
/// (plus `~/.cache/evoker/` compatibility files) without modifying any global app configs.
pub fn write_isolated_terminal_themes(
    paths: &ThemedAppsPaths,
    palette: &Palette,
) -> Result<(), String> {
    write_atomic(
        &paths.isolated_kitty_theme(),
        render_kitty_theme(palette).as_bytes(),
        false,
    )
    .map_err(|e| e.to_string())?;
    write_atomic(
        &paths.isolated_foot_theme(),
        render_foot_colors(palette).as_bytes(),
        false,
    )
    .map_err(|e| e.to_string())?;
    write_atomic(
        &paths.isolated_alacritty_theme(),
        render_alacritty_colors(palette).as_bytes(),
        false,
    )
    .map_err(|e| e.to_string())?;
    let seq = render_terminal_sequences(palette);
    write_atomic(&paths.isolated_terminal_sequences(), seq.as_bytes(), false)
        .map_err(|e| e.to_string())?;
    let fish_pal = render_fish_palette(palette);
    write_atomic(&paths.isolated_fish_palette(), fish_pal.as_bytes(), false)
        .map_err(|e| e.to_string())?;
    // Mirror to `~/.cache/evoker/` for backward compatibility with existing `config.fish` hooks.
    let _ = write_atomic(
        &paths.cache_home.join("evoker/palette.fish"),
        fish_pal.as_bytes(),
        false,
    );
    let _ = write_atomic(
        &paths.cache_home.join("evoker/terminal-sequences.txt"),
        seq.as_bytes(),
        false,
    );
    Ok(())
}

pub fn set_btop_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        apply_btop_live(paths, palette)?;
        write_atomic(&paths.marker_file("btop"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("btop tematizado (cuadrado + paleta viva)")
    } else {
        suspend_btop(paths);
        let _ = fs::remove_file(paths.btop_theme());
        let _ = fs::remove_file(paths.marker_file("btop"));
        Ok("btop restaurado desde respaldo")
    }
}

pub fn apply_btop_live(paths: &ThemedAppsPaths, palette: &Palette) -> Result<(), String> {
    let bak = paths.backup_dir();
    let conf = paths.btop_conf();
    let theme = render_btop_theme(palette);
    write_atomic(&paths.btop_theme(), theme.as_bytes(), false).map_err(|e| e.to_string())?;
    let (orig, existed) = if conf.is_file() {
        backup_once(&conf, &bak, "btop.conf").map_err(|e| e.to_string())?;
        (
            fs::read_to_string(&conf).map_err(|e| format!("no se pudo leer btop.conf: {e}"))?,
            true,
        )
    } else {
        (String::new(), false)
    };
    let patched = patch_btop_conf(&orig, "evoker", "false");
    if !existed || patched != orig {
        write_atomic(&conf, patched.as_bytes(), false).map_err(|e| e.to_string())?;
    }
    signal_proc("-USR2", "btop");
    Ok(())
}

pub fn suspend_btop(paths: &ThemedAppsPaths) {
    let _ = restore_or_remove(&paths.btop_conf(), &paths.backup_dir(), "btop.conf");
    signal_proc("-USR2", "btop");
}

pub fn set_terminals_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        apply_terminals_live(paths, palette)?;
        write_atomic(&paths.marker_file("terminals"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("Terminales (Foot/Kitty/Alacritty + Fish) tematizadas")
    } else {
        suspend_terminals(paths);
        let _ = fs::remove_file(paths.kitty_bin());
        let _ = fs::remove_file(paths.marker_file("terminals"));
        Ok("Terminales restauradas desde respaldo")
    }
}

pub fn apply_terminals_live(paths: &ThemedAppsPaths, palette: &Palette) -> Result<(), String> {
    write_isolated_terminal_themes(paths, palette)?;
    write_atomic(&paths.kitty_bin(), KITTY_WRAPPER_SH.as_bytes(), true)
        .map_err(|e| e.to_string())?;
    write_atomic(&paths.fish_theme(), FISH_THEME_SCRIPT.as_bytes(), false)
        .map_err(|e| e.to_string())?;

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
    for (dst, bak_name, content) in targets {
        if dst.parent().is_some_and(Path::is_dir) {
            backup_once(&dst, &bak, bak_name).map_err(|e| e.to_string())?;
            write_atomic(&dst, content.as_bytes(), false).map_err(|e| e.to_string())?;
        }
    }
    signal_proc("-USR1", "kitty");
    Ok(())
}

pub fn suspend_terminals(paths: &ThemedAppsPaths) {
    let bak = paths.backup_dir();
    let targets = [
        (paths.foot_colors(), "foot-colors.ini"),
        (paths.kitty_theme(), "kitty-theme.conf"),
        (paths.alacritty_colors(), "alacritty-colors.toml"),
    ];
    for (dst, bak_name) in targets {
        if bak.join(bak_name).is_file() || dst == paths.foot_colors() {
            let _ = restore_or_remove(&dst, &bak, bak_name);
        }
    }
    signal_proc("-USR1", "kitty");
}

pub fn set_gtk_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        apply_gtk_live(paths, palette)?;
        write_atomic(&paths.marker_file("gtk"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("GTK 3 & 4 tematizados (TUI cuadrado)")
    } else {
        suspend_gtk(paths);
        let _ = fs::remove_file(paths.marker_file("gtk"));
        Ok("GTK 3 & 4 restaurados desde respaldo")
    }
}

pub fn apply_gtk_live(paths: &ThemedAppsPaths, palette: &Palette) -> Result<(), String> {
    let bak = paths.backup_dir();
    let css = render_gtk_css(palette);
    for (dst, bak_name) in [
        (paths.gtk3_css(), "gtk3.css"),
        (paths.gtk4_css(), "gtk4.css"),
    ] {
        backup_once(&dst, &bak, bak_name).map_err(|e| e.to_string())?;
        write_atomic(&dst, css.as_bytes(), false).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn suspend_gtk(paths: &ThemedAppsPaths) {
    let bak = paths.backup_dir();
    for (dst, bak_name) in [
        (paths.gtk3_css(), "gtk3.css"),
        (paths.gtk4_css(), "gtk4.css"),
    ] {
        if bak.join(bak_name).is_file() {
            let _ = restore_or_remove(&dst, &bak, bak_name);
        } else if dst
            .is_file()
            .then(|| fs::read_to_string(&dst).ok())
            .flatten()
            .is_some_and(|s| s.starts_with("/* Evoker Shell TUI palette */"))
        {
            let _ = fs::remove_file(&dst);
        }
    }
}

fn parse_spicetify_ini_pair(raw: &str) -> (String, String) {
    let mut theme = String::new();
    let mut scheme = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key == "current_theme" && theme.is_empty() {
                theme = val.to_owned();
            } else if key == "color_scheme" && scheme.is_empty() {
                scheme = val.to_owned();
            }
        }
    }
    (theme, scheme)
}

#[cfg(not(test))]
fn spawn_spicetify_apply(theme: &str, scheme: &str, refresh_only: bool) {
    if !theme.is_empty() {
        let mut cmd = Command::new("spicetify");
        cmd.args(["config", "current_theme", theme]);
        if !scheme.is_empty() {
            cmd.args(["color_scheme", scheme]);
        }
        let _ = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let arg = if refresh_only { "refresh" } else { "apply" };
    let mut cmd = Command::new("spicetify");
    cmd.arg(arg);
    if !refresh_only {
        cmd.arg("-n");
    }
    let _ = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
fn spawn_spicetify_apply(_theme: &str, _scheme: &str, _refresh_only: bool) {}

fn backup_and_apply_spicetify(paths: &ThemedAppsPaths) {
    let conf = paths.spicetify_conf();
    let Ok(raw) = fs::read_to_string(&conf) else {
        return;
    };
    let (cur_t, cur_c) = parse_spicetify_ini_pair(&raw);
    let bak_file = paths.backup_dir().join("spicetify-prev.txt");
    if !bak_file.is_file() && cur_t != "EvokerTUI" && !cur_t.is_empty() {
        let content = format!("{cur_t}\n{cur_c}\n");
        let _ = write_atomic(&bak_file, content.as_bytes(), false);
    }
    let already_evoker = cur_t == "EvokerTUI" && cur_c == "evoker";
    spawn_spicetify_apply("EvokerTUI", "evoker", already_evoker);
}

fn restore_spicetify_backup(paths: &ThemedAppsPaths) {
    let bak_file = paths.backup_dir().join("spicetify-prev.txt");
    let Ok(raw) = fs::read_to_string(&bak_file) else {
        return;
    };
    let mut lines = raw.lines();
    let prev_t = lines.next().unwrap_or("").trim();
    let prev_c = lines.next().unwrap_or("").trim();
    let _ = fs::remove_file(&bak_file);
    if !prev_t.is_empty() {
        spawn_spicetify_apply(prev_t, prev_c, false);
    }
}

pub fn set_desktop_apps_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        apply_desktop_apps_live(paths, palette)?;
        write_atomic(&paths.marker_file("desktop_apps"), b"1\n", false)
            .map_err(|e| e.to_string())?;
        Ok("Vesktop / Spicetify tematizados")
    } else {
        suspend_desktop_apps(paths);
        let sp_dir = paths.spicetify_dir();
        let _ = fs::remove_file(sp_dir.join("color.ini"));
        let _ = fs::remove_file(sp_dir.join("user.css"));
        let _ = fs::remove_dir(&sp_dir);
        let _ = fs::remove_file(paths.marker_file("desktop_apps"));
        Ok("Vesktop / Spicetify restaurados")
    }
}

pub fn apply_desktop_apps_live(paths: &ThemedAppsPaths, palette: &Palette) -> Result<(), String> {
    let bak = paths.backup_dir();
    let v_theme = paths.vesktop_theme();
    let v_settings = paths.vesktop_settings();
    let sp_dir = paths.spicetify_dir();

    if paths.config_home.join("vesktop").is_dir() {
        let css = render_vesktop_css(palette);
        write_atomic(&v_theme, css.as_bytes(), false).map_err(|e| e.to_string())?;
        if v_settings.is_file() {
            backup_once(&v_settings, &bak, "vesktop-settings.json").map_err(|e| e.to_string())?;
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
        backup_and_apply_spicetify(paths);
    }
    Ok(())
}

pub fn suspend_desktop_apps(paths: &ThemedAppsPaths) {
    let bak = paths.backup_dir();
    if bak.join("vesktop-settings.json").is_file() {
        let _ = restore_or_remove(&paths.vesktop_settings(), &bak, "vesktop-settings.json");
    }
    let _ = fs::remove_file(paths.vesktop_theme());
    restore_spicetify_backup(paths);
}
