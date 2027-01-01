//! Multi-style launcher renderer dispatcher (`classic`, `strip`, `split`, `hub`, `showcase`)
//! and shared drawing helpers to keep every style file crisp and well under 800 lines.

mod hub;
mod showcase;
mod split;
mod strip;

use evoker_core::config::{LauncherStyle, TuiConfig};
use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};
use evoker_core::ipc::LauncherTab;
use evoker_core::palette::{Palette, Rgb};

use super::*;
use crate::render::{Pixmap, TextEngine, draw_text_in_band, fill_rect};
use crate::sources::desktop_entries::DesktopEntry;
use crate::wayland::output::ScaleFactor;

/// Dispatches rendering to the active [`LauncherStyle`] while keeping `classic` 100 % intact.
#[allow(clippy::too_many_arguments)]
pub fn draw_launcher_styled(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    state: &LauncherState,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    lang: ResolvedLang,
    ctx: &LauncherContext<'_>,
) -> LauncherLayout {
    match state.style() {
        LauncherStyle::Classic => {
            draw_launcher(pixmap, text_engine, state, palette, scale, tui, lang)
        }
        LauncherStyle::Strip => {
            strip::draw_strip(pixmap, text_engine, state, palette, scale, tui, lang)
        }
        LauncherStyle::Split => {
            split::draw_split(pixmap, text_engine, state, palette, scale, tui, lang, ctx)
        }
        LauncherStyle::Hub => {
            hub::draw_hub(pixmap, text_engine, state, palette, scale, tui, lang, ctx)
        }
        LauncherStyle::Showcase => {
            showcase::draw_showcase(pixmap, text_engine, state, palette, scale, tui, lang, ctx)
        }
    }
}

/// Truncates `text` to fit inside `max_w` pixels with `…`.
pub(super) fn truncate_px(text_engine: &mut TextEngine, text: &str, max_w: u32) -> String {
    if max_w < 8 || text.is_empty() {
        return String::new();
    }
    if text_engine.measure_line_width(text) <= max_w {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len().min(64) + 3);
    let mut best_len = 0usize;
    for ch in text.chars() {
        out.truncate(best_len);
        out.push(ch);
        let next_len = out.len();
        out.push('…');
        if text_engine.measure_line_width(&out) > max_w {
            break;
        }
        best_len = next_len;
    }
    out.truncate(best_len);
    out.push('…');
    out
}

/// Extracts a concise executable binary tag (e.g. `kitty`, `firefox`) capped cleanly for rows.
pub(super) fn short_exec_tag(entry: &DesktopEntry) -> String {
    let raw = entry
        .exec_argv
        .first()
        .and_then(|arg| std::path::Path::new(arg).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_else(|| {
            entry
                .desktop_id
                .strip_suffix(".desktop")
                .unwrap_or(&entry.desktop_id)
        });
    if raw.chars().count() <= 18 {
        raw.to_owned()
    } else {
        let mut s: String = raw.chars().take(17).collect();
        s.push('…');
        s
    }
}

/// Formats the single-line status label & color for `=`, `$`, or `?` prefix modes.
pub(super) fn prefix_banner_text(
    state: &LauncherState,
    palette: &Palette,
    lang: ResolvedLang,
) -> Option<(String, Rgb)> {
    let prefix = state.prefix_action()?;
    match prefix {
        PrefixAction::Calc(expr) => Some(match calc::eval_expression(expr) {
            calc::CalcOutcome::Empty => (
                tr_for(lang, TextKey::LauncherCalcPlaceholder).to_owned(),
                palette.muted,
            ),
            calc::CalcOutcome::Value(val) => (
                format!(
                    "[ = ] {val}  ·  {}",
                    tr_for(lang, TextKey::LauncherCalcCopyHint)
                ),
                palette.accent1,
            ),
            calc::CalcOutcome::Error(err) => {
                (format!("[ = ] {}", err.message(lang)), palette.muted)
            }
        }),
        PrefixAction::Shell("") => Some((
            tr_for(lang, TextKey::LauncherShellPlaceholder).to_owned(),
            palette.muted,
        )),
        PrefixAction::Shell(cmd) => Some((
            format!("{} {cmd}", tr_for(lang, TextKey::LauncherShellRunPrefix)),
            palette.accent1,
        )),
        PrefixAction::Web("") => Some((
            tr_for(lang, TextKey::LauncherWebPlaceholder).to_owned(),
            palette.muted,
        )),
        PrefixAction::Web(q) => Some((
            format!("{} {q}", tr_for(lang, TextKey::LauncherWebSearchPrefix)),
            palette.accent2,
        )),
        PrefixAction::Ipc(_) => None,
    }
}

/// Renders clean horizontal tab selectors (`APPS  ASCII  CLIP`) and registers their hit regions.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_clean_tabs(
    pixmap: &mut Pixmap,
    text_engine: &mut TextEngine,
    layout: &mut LauncherLayout,
    state: &LauncherState,
    palette: &Palette,
    x: i32,
    y: i32,
    h: u32,
    gap: i32,
) -> i32 {
    let tabs = [
        (LauncherTab::Apps, "APPS"),
        (LauncherTab::Ascii, "ASCII"),
        (LauncherTab::Clip, "CLIP"),
    ];
    let mut cx = x;
    for (tab, label) in tabs {
        let active = state.tab() == tab;
        let hovered = state.hovered() == Some(LauncherHitTarget::Tab(tab));
        let txt = if active {
            format!("[ {label} ]")
        } else {
            format!("  {label}  ")
        };
        let tw = text_engine.measure_line_width(&txt).saturating_add(4);
        let fg = if active {
            palette.accent1
        } else if hovered {
            palette.fg
        } else {
            palette.muted
        };
        if active {
            fill_rect(pixmap, cx, y, tw, h, palette.chip_bg);
            let bar_y = y
                .saturating_add(i32::try_from(h).unwrap_or(20))
                .saturating_sub(2);
            fill_rect(pixmap, cx, bar_y, tw, 2, palette.accent1);
        } else if hovered {
            fill_rect(pixmap, cx, y, tw, h, palette.surface);
        }
        let _ = draw_text_in_band(pixmap, text_engine, cx + 2, y, h, &txt, fg);
        layout.regions.push(LauncherHitRegion {
            x: cx,
            y,
            w: tw,
            h,
            target: LauncherHitTarget::Tab(tab),
        });
        cx = cx
            .saturating_add(i32::try_from(tw).unwrap_or(50))
            .saturating_add(gap);
    }
    cx
}

/// Wraps plain text greedily to at most `max_lines` lines fitting inside `max_w` pixels.
pub(super) fn wrap_text_lines(
    text_engine: &mut TextEngine,
    text: &str,
    max_w: u32,
    max_lines: usize,
) -> Vec<String> {
    if max_lines == 0 || max_w < 16 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in trimmed.split_whitespace() {
            let cand = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if text_engine.measure_line_width(&cand) <= max_w {
                current = cand;
            } else {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    if lines.len() >= max_lines {
                        return lines;
                    }
                }
                current = truncate_px(text_engine, word, max_w);
            }
        }
        if !current.is_empty() {
            lines.push(current);
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    lines
}
