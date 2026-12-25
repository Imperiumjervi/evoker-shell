//! Opt-in Obsidian dynamic CSS theme snippet (`evoker-theme.css`) with automatic multi-vault
//! discovery (native, Flatpak, Snap, and bounded `$HOME` scan) and live palette synchronization.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use evoker_core::palette::Palette;
use serde_json::{Map, Value};

use super::backend::{ThemedAppsPaths, write_atomic};
use super::generators::{contrast_on, hex, is_light};

/// Snippet identifier registered inside each vault's `.obsidian/appearance.json`.
pub const OBSIDIAN_SNIPPET_NAME: &str = "evoker-theme";
/// Snippet filename inside `<vault>/.obsidian/snippets/`.
pub const OBSIDIAN_SNIPPET_FILE: &str = "evoker-theme.css";

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".cache",
    ".local",
    ".cargo",
    ".rustup",
    ".npm",
    ".mozilla",
    ".var",
    ".stversions",
    ".trash",
    "node_modules",
    "target",
    "__pycache__",
];

/// Renders the dynamic Evoker TUI CSS snippet for Obsidian (supports both dark & light palettes).
#[must_use]
pub fn render_obsidian_css(p: &Palette) -> String {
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
    let light = is_light(p.bg);
    let err = if light { "#B42318" } else { "#E06C75" };
    let warn = if light { "#9A6700" } else { "#E5C07B" };
    let sel_bg = if light {
        format!(
            "rgba({}, {}, {}, 0.28)",
            p.accent1.r, p.accent1.g, p.accent1.b
        )
    } else {
        format!(
            "rgba({}, {}, {}, 0.30)",
            p.accent1.r, p.accent1.g, p.accent1.b
        )
    };
    let accent_rgb = format!("{}, {}, {}", p.accent1.r, p.accent1.g, p.accent1.b);
    let accent2_rgb = format!("{}, {}, {}", p.accent2.r, p.accent2.g, p.accent2.b);
    let color_scheme = if light { "light" } else { "dark" };

    format!(
        r#"/* Auto-generado por Evoker Shell (opt-in · Apps tematizadas -> Obsidian)
 * Sincronizado en vivo con la paleta actual de Evoker (~/.cache/evoker/palette.json).
 * Para desactivar: Ajustes -> Apps tematizadas -> Obsidian [OFF].
 */

.theme-dark,
.theme-light {{
  color-scheme: {color_scheme};

  /* Paleta base Evoker */
  --evoker-bg: {bg};
  --evoker-surface: {surf};
  --evoker-chip: {chip};
  --evoker-border: {brd};
  --evoker-fg: {fg};
  --evoker-muted: {muted};
  --evoker-accent1: {acc1};
  --evoker-accent2: {acc2};
  --evoker-on-accent1: {on_acc1};

  /* Fondos */
  --background-primary: {bg};
  --background-primary-alt: {surf};
  --background-secondary: {surf};
  --background-secondary-alt: {chip};
  --background-modifier-hover: {chip};
  --background-modifier-active-hover: {chip};
  --background-modifier-border: {brd};
  --background-modifier-border-hover: {acc1};
  --background-modifier-border-focus: {acc1};
  --background-modifier-form-field: {chip};
  --background-modifier-success: {acc2};
  --background-modifier-error: {err};
  --background-modifier-message: {surf};

  /* Texto */
  --text-normal: {fg};
  --text-muted: {muted};
  --text-faint: {muted};
  --text-on-accent: {on_acc1};
  --text-on-accent-inverted: {bg};
  --text-accent: {acc1};
  --text-accent-hover: {acc2};
  --text-selection: {sel_bg};
  --text-error: {err};
  --text-warning: {warn};
  --text-success: {acc2};

  /* Acentos e interactivos */
  --color-accent: {acc1};
  --color-accent-1: {acc1};
  --color-accent-2: {acc2};
  --interactive-normal: {chip};
  --interactive-hover: {surf};
  --interactive-accent: {acc1};
  --interactive-accent-hover: {acc2};
  --interactive-accent-rgb: {accent_rgb};

  /* Superficies específicas */
  --titlebar-background: {surf};
  --titlebar-background-focused: {surf};
  --ribbon-background: {chip};
  --ribbon-background-collapsed: {chip};
  --status-bar-background: {surf};
  --status-bar-border-color: {brd};
  --status-bar-text-color: {muted};
  --tab-container-background: {chip};
  --tab-background-active: {bg};
  --tab-text-color: {muted};
  --tab-text-color-focused: {fg};
  --tab-text-color-focused-active: {acc1};
  --tab-text-color-focused-active-current: {acc1};
  --tab-outline-color: {brd};
  --divider-color: {brd};
  --divider-color-hover: {acc1};
  --prompt-border-color: {acc1};
  --modal-background: {bg};
  --modal-border-color: {acc1};

  /* Encabezados, enlaces, código y etiquetas */
  --h1-color: {acc1};
  --h2-color: {acc2};
  --h3-color: {fg};
  --h4-color: {fg};
  --h5-color: {muted};
  --h6-color: {muted};
  --link-color: {acc1};
  --link-color-hover: {acc2};
  --link-external-color: {acc2};
  --link-unresolved-color: {muted};
  --code-background: {surf};
  --code-normal: {fg};
  --code-comment: {muted};
  --code-keyword: {acc1};
  --code-function: {acc2};
  --code-string: {acc2};
  --blockquote-border-color: {acc1};
  --blockquote-background-color: {surf};
  --tag-color: {acc1};
  --tag-background: {chip};
  --tag-background-hover: {surf};
  --tag-border-color: {brd};
  --checkbox-color: {acc1};
  --checkbox-color-hover: {acc2};
  --checkbox-border-color: {brd};
  --table-header-background: {surf};
  --table-border-color: {brd};
  --callout-default: {accent_rgb};
  --callout-info: {accent_rgb};
  --callout-tip: {accent2_rgb};
  --graph-line: {brd};
  --graph-node: {acc1};
  --graph-node-focused: {acc2};
  --graph-node-tag: {acc2};
  --scrollbar-bg: {bg};
  --scrollbar-thumb-bg: {brd};
  --scrollbar-active-thumb-bg: {acc1};

  /* Geometría TUI Evoker (r = 0, bordes nítidos 1px) */
  --radius-s: 0px;
  --radius-m: 0px;
  --radius-l: 0px;
  --radius-xl: 0px;
  --input-radius: 0px;
  --button-radius: 0px;
  --tab-radius: 0px;
  --tab-radius-active: 0px;
  --tag-radius: 0px;
  --callout-radius: 0px;
  --checkbox-radius: 0px;
  --modal-radius: 0px;
  --font-monospace-theme: "JetBrains Mono", monospace;
}}

/* Refuerzo visual TUI en pestañas, botones, paneles y modales */
.workspace-tab-header.is-active {{
  border-top: 2px solid var(--evoker-accent1) !important;
  color: var(--evoker-accent1) !important;
}}

.nav-file-title.is-active,
.nav-folder-title.is-active {{
  background-color: var(--evoker-chip) !important;
  color: var(--evoker-accent1) !important;
  border-left: 2px solid var(--evoker-accent1) !important;
}}

.modal,
.prompt,
.menu,
.suggestion-container {{
  border: 1px solid var(--evoker-accent1) !important;
  border-radius: 0px !important;
}}

.markdown-rendered pre,
.HyperMD-codeblock-bg {{
  border: 1px solid var(--evoker-border) !important;
  border-radius: 0px !important;
}}

.cm-s-obsidian .cm-inline-code,
.markdown-rendered code {{
  border-radius: 0px !important;
  border: 1px solid var(--evoker-border);
}}

button.mod-cta {{
  background-color: var(--evoker-accent1) !important;
  color: var(--evoker-on-accent1) !important;
  border-radius: 0px !important;
}}
"#
    )
}

/// Discovers all Obsidian vault directories (`.obsidian` parents) from:
/// 1. Native, Flatpak (`md.obsidian.Obsidian`), and Snap `obsidian.json` registries.
/// 2. Bounded scan (depth <= 3) of `$HOME` & standard document folders so vaults work even
///    when Flatpak/Obsidian has not yet written `obsidian.json`.
#[must_use]
pub fn discover_obsidian_vaults(home: &Path, config_home: &Path) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut vaults = Vec::new();
    let mut push_vault = |vault: PathBuf| {
        if !vault.join(".obsidian").is_dir() {
            return;
        }
        if vault
            .components()
            .any(|c| c.as_os_str() == ".stversions" || c.as_os_str() == ".trash")
        {
            return;
        }
        let canon = fs::canonicalize(&vault).unwrap_or(vault);
        if seen.insert(canon.clone()) {
            vaults.push(canon);
        }
    };

    // 1. Registered vaults from obsidian.json (native, Flatpak, Snap)
    let registries = [
        config_home.join("obsidian/obsidian.json"),
        home.join(".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json"),
        home.join("snap/obsidian/current/.config/obsidian/obsidian.json"),
    ];
    for reg in registries {
        if let Ok(raw) = fs::read_to_string(&reg)
            && let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&raw)
            && let Some(Value::Object(map)) = root.get("vaults")
        {
            for entry in map.values() {
                if let Some(p) = entry.get("path").and_then(Value::as_str)
                    && !p.trim().is_empty()
                {
                    push_vault(PathBuf::from(p));
                }
            }
        }
    }

    // 2. Bounded directory scan under $HOME (depth <= 3, skipping caches/vcs/stversions)
    let roots = [
        home.to_path_buf(),
        home.join("Documents"),
        home.join("Documentos"),
        home.join("Obsidian"),
        home.join("Obsidiana"),
        home.join("Notes"),
        home.join("Notas"),
        home.join("Vaults"),
        home.join("Sync"),
    ];
    let mut scanned = HashSet::new();
    for root in roots {
        if root.is_dir() {
            let max_depth = if root == home { 2 } else { 3 };
            scan_for_obsidian(&root, 0, max_depth, &mut scanned, &mut push_vault);
        }
    }

    vaults.sort();
    vaults
}

fn scan_for_obsidian(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    scanned: &mut HashSet<PathBuf>,
    push_vault: &mut impl FnMut(PathBuf),
) {
    let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if !scanned.insert(canon) {
        return;
    }
    if dir.join(".obsidian").is_dir() {
        push_vault(dir.to_path_buf());
    }
    if depth >= max_depth {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || SKIP_DIRS.contains(&name) {
            continue;
        }
        scan_for_obsidian(&path, depth + 1, max_depth, scanned, push_vault);
    }
}

fn patch_appearance_json(appearance_path: &Path, enable: bool) -> Result<(), String> {
    let mut map: Map<String, Value> = if appearance_path.is_file() {
        let raw = fs::read_to_string(appearance_path)
            .map_err(|e| format!("no se pudo leer `{}`: {e}", appearance_path.display()))?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|e| {
            format!(
                "`{}` contiene JSON inválido o comentarios JSONC ({e}); se omite para no sobrescribirlo",
                appearance_path.display()
            )
        })?;
        parsed.as_object().cloned().ok_or_else(|| {
            format!(
                "`{}` no es un objeto JSON; se omite para no sobrescribirlo",
                appearance_path.display()
            )
        })?
    } else if enable {
        Map::new()
    } else {
        return Ok(());
    };

    let mut list: Vec<Value> = map
        .get("enabledCssSnippets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if enable {
        let already = list
            .iter()
            .any(|v| v.as_str() == Some(OBSIDIAN_SNIPPET_NAME));
        if !already {
            list.push(Value::String(OBSIDIAN_SNIPPET_NAME.to_owned()));
        }
    } else {
        list.retain(|v| v.as_str() != Some(OBSIDIAN_SNIPPET_NAME));
    }

    map.insert("enabledCssSnippets".to_owned(), Value::Array(list));
    let mut text = serde_json::to_string_pretty(&Value::Object(map))
        .map_err(|e| format!("appearance.json serialize: {e}"))?;
    text.push('\n');
    write_atomic(appearance_path, text.as_bytes(), false)
        .map_err(|e| format!("appearance.json write: {e}"))
}

/// Enables or disables the dynamic Evoker CSS theme across all discovered Obsidian vaults
/// (plus writes a master copy in `~/.config/evoker/obsidian/evoker-theme.css`).
type VaultCacheEntry = ((PathBuf, PathBuf), std::time::Instant, Vec<PathBuf>);
static OBSIDIAN_VAULT_CACHE: std::sync::Mutex<Option<VaultCacheEntry>> =
    std::sync::Mutex::new(None);
const OBSIDIAN_VAULT_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(60);

fn cached_obsidian_vaults(home: &Path, config_home: &Path) -> Vec<PathBuf> {
    let key = (home.to_path_buf(), config_home.to_path_buf());
    if let Ok(guard) = OBSIDIAN_VAULT_CACHE.lock()
        && let Some((ref cached_key, at, ref vaults)) = *guard
        && *cached_key == key
        && at.elapsed() < OBSIDIAN_VAULT_CACHE_TTL
    {
        return vaults.clone();
    }
    let vaults = discover_obsidian_vaults(home, config_home);
    if let Ok(mut guard) = OBSIDIAN_VAULT_CACHE.lock() {
        *guard = Some((key, std::time::Instant::now(), vaults.clone()));
    }
    vaults
}

pub fn set_obsidian_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if let Ok(mut guard) = OBSIDIAN_VAULT_CACHE.lock() {
        *guard = None;
    }
    let vaults = discover_obsidian_vaults(&paths.home_dir, &paths.config_home);
    let master_css = paths.obsidian_master_css();

    if enabled {
        let css = render_obsidian_css(palette);
        write_atomic(&master_css, css.as_bytes(), false)
            .map_err(|e| format!("obsidian master css: {e}"))?;

        let mut updated = 0_usize;
        for vault in &vaults {
            let snippet_path = vault.join(".obsidian/snippets").join(OBSIDIAN_SNIPPET_FILE);
            if write_atomic(&snippet_path, css.as_bytes(), false).is_ok() {
                let _ = patch_appearance_json(&vault.join(".obsidian/appearance.json"), true);
                updated += 1;
            }
        }
        write_atomic(&paths.marker_file("obsidian"), b"1\n", false).map_err(|e| e.to_string())?;
        if updated > 0 {
            Ok("Obsidian tematizado (evoker-theme.css activado en bóvedas)")
        } else {
            Ok("Obsidian CSS listo en ~/.config/evoker/obsidian/evoker-theme.css")
        }
    } else {
        for vault in &vaults {
            let snippet_path = vault.join(".obsidian/snippets").join(OBSIDIAN_SNIPPET_FILE);
            let _ = fs::remove_file(snippet_path);
            let _ = patch_appearance_json(&vault.join(".obsidian/appearance.json"), false);
        }
        let _ = fs::remove_file(&master_css);
        let _ = fs::remove_dir(paths.obsidian_dir());
        let _ = fs::remove_file(paths.marker_file("obsidian"));
        Ok("Obsidian restaurado (snippet evoker-theme eliminado)")
    }
}

/// Re-renders `evoker-theme.css` across all vaults when Obsidian theming is active.
/// Uses a 60 s vault-discovery cache so wallpaper changes never walk `$HOME` synchronously.
pub fn sync_obsidian_palette(paths: &ThemedAppsPaths, palette: &Palette) {
    let css = render_obsidian_css(palette);
    let _ = write_atomic(&paths.obsidian_master_css(), css.as_bytes(), false);
    for vault in cached_obsidian_vaults(&paths.home_dir, &paths.config_home) {
        let snippet_path = vault.join(".obsidian/snippets").join(OBSIDIAN_SNIPPET_FILE);
        let _ = write_atomic(&snippet_path, css.as_bytes(), false);
    }
}
