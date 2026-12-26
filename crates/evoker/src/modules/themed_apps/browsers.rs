//! Opt-in dynamic theming for Linux browsers:
//! - Gecko (Firefox, Zen, LibreWolf, Floorp, Waterfox — native & Flatpak): `userChrome.css`,
//!   `userContent.css`, and `user.js` (`toolkit.legacyUserProfileCustomizations.stylesheets`).
//! - Chromium/Brave/Chrome/Vivaldi (native & Flatpak, incl. `com.brave.Origin`): Manifest V3
//!   theme extension (`manifest.json`) + sandboxed Flatpak `gtk-3.0`/`gtk-4.0` CSS sync.
//!
//! 100 % opt-in, zero extra crates, atomic writes, and clean reversible restoration.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use evoker_core::palette::{Palette, Rgb};
use serde_json::json;

use super::backend::{ThemedAppsPaths, backup_once, restore_or_remove, write_atomic};
use super::generators::{contrast_on, hex, is_light, render_gtk_css};

const CHROME_IMPORT_LINE: &str = "@import url(\"evoker-theme.css\"); /* evoker-theme */";
const CONTENT_IMPORT_LINE: &str = "@import url(\"evoker-content.css\"); /* evoker-theme */";
const USER_JS_BEGIN: &str = "// BEGIN evoker-theme";
const USER_JS_END: &str = "// END evoker-theme";

const FLATPAK_BROWSER_IDS: &[&str] = &[
    "com.brave.Origin",
    "com.brave.Browser",
    "org.chromium.Chromium",
    "com.google.Chrome",
    "com.vivaldi.Vivaldi",
    "org.mozilla.firefox",
    "app.zen_browser.zen",
    "io.gitlab.librewolf-community",
];

fn rgb_arr(c: Rgb) -> [u8; 3] {
    [c.r, c.g, c.b]
}

/// Renders a standard Chromium / Brave Manifest V3 `"theme"` JSON from Evoker's active palette.
#[must_use]
pub fn render_chromium_theme_manifest(p: &Palette) -> String {
    let manifest = json!({
        "manifest_version": 3,
        "version": "1.0.0",
        "name": "Evoker Shell Dynamic TUI",
        "description": "Paleta dinámica sincronizada con Evoker Shell (opt-in)",
        "theme": {
            "colors": {
                "frame": rgb_arr(p.bg),
                "frame_inactive": rgb_arr(p.surface),
                "frame_incognito": rgb_arr(p.chip_bg),
                "frame_incognito_inactive": rgb_arr(p.bg),
                "toolbar": rgb_arr(p.surface),
                "tab_text": rgb_arr(p.fg),
                "tab_background_text": rgb_arr(p.muted),
                "tab_background_text_inactive": rgb_arr(p.muted),
                "bookmark_text": rgb_arr(p.fg),
                "ntp_background": rgb_arr(p.bg),
                "ntp_text": rgb_arr(p.fg),
                "ntp_link": rgb_arr(p.accent1),
                "omnibox_background": rgb_arr(p.chip_bg),
                "omnibox_text": rgb_arr(p.fg),
                "button_background": rgb_arr(p.chip_bg),
                "toolbar_button_icon": rgb_arr(p.accent1),
                "toolbar_top_separator": rgb_arr(p.border),
                "toolbar_bottom_separator": rgb_arr(p.border),
                "toolbar_vertical_separator": rgb_arr(p.border)
            }
        }
    });
    let mut text = serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    text
}

/// Renders `evoker-theme.css` imported by Gecko `userChrome.css` (Firefox / Zen / LibreWolf).
#[must_use]
pub fn render_gecko_user_chrome_css(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let scheme = if is_light(p.bg) { "light" } else { "dark" };
    format!(
        r#"/* Auto-generado por Evoker Shell (opt-in · Apps tematizadas -> Navegadores) */
:root {{
  color-scheme: {scheme} !important;
  --evoker-bg: {bg};
  --evoker-surface: {surf};
  --evoker-chip: {chip};
  --evoker-border: {brd};
  --evoker-fg: {fg};
  --evoker-muted: {muted};
  --evoker-accent1: {acc1};
  --evoker-accent2: {acc2};
  --evoker-on-accent1: {on_acc1};

  --lwt-accent-color: {bg} !important;
  --lwt-text-color: {fg} !important;
  --toolbar-bgcolor: {surf} !important;
  --toolbar-color: {fg} !important;
  --toolbar-field-background-color: {chip} !important;
  --toolbar-field-color: {fg} !important;
  --toolbar-field-border-color: {brd} !important;
  --toolbar-field-focus-background-color: {bg} !important;
  --toolbar-field-focus-color: {fg} !important;
  --toolbar-field-focus-border-color: {acc1} !important;
  --lwt-selected-tab-background-color: {bg} !important;
  --tab-selected-bgcolor: {bg} !important;
  --tab-selected-textcolor: {acc1} !important;
  --arrowpanel-background: {surf} !important;
  --arrowpanel-color: {fg} !important;
  --arrowpanel-border-color: {acc1} !important;
  --sidebar-background-color: {surf} !important;
  --sidebar-text-color: {fg} !important;
  --sidebar-border-color: {brd} !important;
  --chrome-content-separator-color: {brd} !important;
  --focus-outline-color: {acc1} !important;
  --tab-border-radius: 0px !important;
  --toolbarbutton-border-radius: 0px !important;
  --arrowpanel-border-radius: 0px !important;
  --urlbar-icon-border-radius: 0px !important;
}}

#navigator-toolbox,
#TabsToolbar,
#nav-bar,
#PersonalToolbar {{
  background-color: var(--evoker-surface) !important;
  color: var(--evoker-fg) !important;
  border-color: var(--evoker-border) !important;
}}

.tabbrowser-tab[selected="true"] .tab-background {{
  background-color: var(--evoker-bg) !important;
  border-top: 2px solid var(--evoker-accent1) !important;
  border-radius: 0px !important;
}}

#urlbar-background,
.urlbarView,
menupopup,
panel {{
  border-radius: 0px !important;
  border-color: var(--evoker-border) !important;
}}

#urlbar[focused="true"] > #urlbar-background {{
  border: 1px solid var(--evoker-accent1) !important;
}}
"#
    )
}

/// Renders `evoker-content.css` imported by Gecko `userContent.css` (`about:newtab`/`home`/`blank`).
#[must_use]
pub fn render_gecko_user_content_css(p: &Palette) -> String {
    let (bg, surf, chip, brd, fg, muted, acc1) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.chip_bg),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
    );
    format!(
        r#"/* Auto-generado por Evoker Shell (opt-in · páginas internas del navegador) */
@-moz-document url("about:home"), url("about:newtab"), url("about:blank"), url("about:privatebrowsing") {{
  body,
  html {{
    background-color: {bg} !important;
    color: {fg} !important;
  }}
  .search-wrapper input,
  .top-site-outer .tile,
  .card-outer {{
    background-color: {surf} !important;
    color: {fg} !important;
    border: 1px solid {brd} !important;
    border-radius: 0px !important;
  }}
  .search-wrapper input:focus {{
    border-color: {acc1} !important;
    background-color: {chip} !important;
  }}
  a, .section-title {{
    color: {acc1} !important;
  }}
  .title, .context-menu-button {{
    color: {muted} !important;
  }}
}}
"#
    )
}

/// Discovers Gecko browser profiles (directories containing `prefs.js`).
#[must_use]
pub fn discover_gecko_profiles(home: &Path) -> Vec<PathBuf> {
    let roots = [
        home.join(".mozilla/firefox"),
        home.join(".zen"),
        home.join(".librewolf"),
        home.join(".floorp"),
        home.join(".waterfox"),
        home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
        home.join(".var/app/app.zen_browser.zen/.zen"),
        home.join(".var/app/io.gitlab.librewolf-community/.librewolf"),
    ];
    let mut seen = HashSet::new();
    let mut profiles = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && p.join("prefs.js").is_file() {
                let canon = fs::canonicalize(&p).unwrap_or(p);
                if seen.insert(canon.clone()) {
                    profiles.push(canon);
                }
            }
        }
    }
    profiles.sort();
    profiles
}

/// Discovers existing Flatpak browser config roots (`~/.var/app/<id>/config`).
#[must_use]
pub fn discover_flatpak_browser_configs(home: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    for id in FLATPAK_BROWSER_IDS {
        let app_root = home.join(".var/app").join(id);
        if app_root.is_dir() {
            found.push(((*id).to_owned(), app_root.join("config")));
        }
    }
    found
}

fn read_optional_utf8(path: &Path) -> Result<String, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(format!("no se pudo leer `{}`: {err}", path.display())),
    }
}

fn patch_css_import(file_path: &Path, import_line: &str, enable: bool) -> Result<(), String> {
    let existing = read_optional_utf8(file_path)?;
    let mut lines: Vec<&str> = existing
        .lines()
        .filter(|l| l.trim() != import_line)
        .collect();
    if enable {
        lines.insert(0, import_line);
    }
    if lines.is_empty() && !enable {
        let _ = fs::remove_file(file_path);
        return Ok(());
    }
    let mut out = lines.join("\n");
    out.push('\n');
    write_atomic(file_path, out.as_bytes(), false).map_err(|e| e.to_string())
}

fn patch_user_js(path: &Path, enable: bool) -> Result<(), String> {
    let existing = read_optional_utf8(path)?;
    let mut kept = Vec::new();
    let mut inside = false;
    for line in existing.lines() {
        let t = line.trim();
        if t == USER_JS_BEGIN {
            inside = true;
            continue;
        }
        if t == USER_JS_END {
            inside = false;
            continue;
        }
        if !inside {
            kept.push(line);
        }
    }
    if enable {
        kept.push(USER_JS_BEGIN);
        kept.push("user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);");
        kept.push(USER_JS_END);
    }
    if kept.is_empty() && !enable {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    let mut out = kept.join("\n");
    out.push('\n');
    write_atomic(path, out.as_bytes(), false).map_err(|e| e.to_string())
}

/// Enables or disables dynamic Evoker theming across Gecko & Chromium/Brave browsers.
pub fn set_browsers_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    let gecko_profiles = discover_gecko_profiles(&paths.home_dir);
    let flatpaks = discover_flatpak_browser_configs(&paths.home_dir);
    let master_manifest = paths.browser_theme_manifest();
    let bak = paths.backup_dir();

    if enabled {
        let manifest = render_chromium_theme_manifest(palette);
        let chrome_css = render_gecko_user_chrome_css(palette);
        let content_css = render_gecko_user_content_css(palette);
        let gtk_css = render_gtk_css(palette);

        write_atomic(&master_manifest, manifest.as_bytes(), false)
            .map_err(|e| format!("browser manifest: {e}"))?;

        for prof in &gecko_profiles {
            let chrome_dir = prof.join("chrome");
            write_atomic(
                &chrome_dir.join("evoker-theme.css"),
                chrome_css.as_bytes(),
                false,
            )
            .map_err(|e| e.to_string())?;
            write_atomic(
                &chrome_dir.join("evoker-content.css"),
                content_css.as_bytes(),
                false,
            )
            .map_err(|e| e.to_string())?;
            patch_css_import(&chrome_dir.join("userChrome.css"), CHROME_IMPORT_LINE, true)?;
            patch_css_import(
                &chrome_dir.join("userContent.css"),
                CONTENT_IMPORT_LINE,
                true,
            )?;
            patch_user_js(&prof.join("user.js"), true)?;
        }

        for (id, cfg_root) in &flatpaks {
            let fp_manifest = cfg_root.join("evoker-theme/manifest.json");
            let _ = write_atomic(&fp_manifest, manifest.as_bytes(), false);
            for (sub, tag) in [("gtk-3.0/gtk.css", "gtk3"), ("gtk-4.0/gtk.css", "gtk4")] {
                let dst = cfg_root.join(sub);
                let bak_name = format!("flatpak-{id}-{tag}.css");
                let _ = backup_once(&dst, &bak, &bak_name);
                let _ = write_atomic(&dst, gtk_css.as_bytes(), false);
            }
        }

        write_atomic(&paths.marker_file("browsers"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("Navegadores tematizados (CSS + extensión Chromium/Brave)")
    } else {
        for prof in &gecko_profiles {
            let chrome_dir = prof.join("chrome");
            let _ = fs::remove_file(chrome_dir.join("evoker-theme.css"));
            let _ = fs::remove_file(chrome_dir.join("evoker-content.css"));
            let _ = patch_css_import(
                &chrome_dir.join("userChrome.css"),
                CHROME_IMPORT_LINE,
                false,
            );
            let _ = patch_css_import(
                &chrome_dir.join("userContent.css"),
                CONTENT_IMPORT_LINE,
                false,
            );
            let _ = patch_user_js(&prof.join("user.js"), false);
        }

        for (id, cfg_root) in &flatpaks {
            let _ = fs::remove_file(cfg_root.join("evoker-theme/manifest.json"));
            let _ = fs::remove_dir(cfg_root.join("evoker-theme"));
            for (sub, tag) in [("gtk-3.0/gtk.css", "gtk3"), ("gtk-4.0/gtk.css", "gtk4")] {
                let dst = cfg_root.join(sub);
                let bak_name = format!("flatpak-{id}-{tag}.css");
                let _ = restore_or_remove(&dst, &bak, &bak_name);
            }
        }

        let _ = fs::remove_file(&master_manifest);
        let _ = fs::remove_dir(paths.browser_theme_dir());
        let _ = fs::remove_file(paths.marker_file("browsers"));
        Ok("Navegadores restaurados desde respaldo")
    }
}

/// Re-renders all active browser theme files whenever Evoker's palette changes.
pub fn sync_browsers_palette(paths: &ThemedAppsPaths, palette: &Palette) {
    let manifest = render_chromium_theme_manifest(palette);
    let chrome_css = render_gecko_user_chrome_css(palette);
    let content_css = render_gecko_user_content_css(palette);
    let gtk_css = render_gtk_css(palette);

    let _ = write_atomic(&paths.browser_theme_manifest(), manifest.as_bytes(), false);
    for prof in discover_gecko_profiles(&paths.home_dir) {
        let chrome_dir = prof.join("chrome");
        let _ = write_atomic(
            &chrome_dir.join("evoker-theme.css"),
            chrome_css.as_bytes(),
            false,
        );
        let _ = write_atomic(
            &chrome_dir.join("evoker-content.css"),
            content_css.as_bytes(),
            false,
        );
    }
    for (_, cfg_root) in discover_flatpak_browser_configs(&paths.home_dir) {
        let _ = write_atomic(
            &cfg_root.join("evoker-theme/manifest.json"),
            manifest.as_bytes(),
            false,
        );
        let _ = write_atomic(&cfg_root.join("gtk-3.0/gtk.css"), gtk_css.as_bytes(), false);
        let _ = write_atomic(&cfg_root.join("gtk-4.0/gtk.css"), gtk_css.as_bytes(), false);
    }
}
