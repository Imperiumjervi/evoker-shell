//! Customizable `rmpc` theme and lifecycle module modeled after `inir-hub/components/rmpc`.
//!
//! Driven dynamically by Evoker's `palette.json` and editable via `~/.config/evoker/rmpc/user.json`.

use std::fs;
use std::path::Path;
#[cfg(not(test))]
use std::process::{Command, Stdio};

use evoker_core::config::TuiFrameStyle;
use evoker_core::palette::Palette;
use serde_json::{Map, Value};

use super::backend::{ThemedAppsPaths, write_atomic};
use super::generators::{contrast_on, err_hex, hex};
use super::rmpc_layouts::{render_cava_block, render_layout_block, render_progress_title};

pub use super::rmpc_layouts::render_rmpc_config;

pub const RMPC_USER_EXAMPLE: &str =
    include_str!("../../../../../config/apps/rmpc/user.example.json");
const RMPC_WRAPPER_SH: &str = include_str!("../../../../../config/apps/rmpc/evoker-rmpc.sh");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcLayout {
    #[default]
    Full,
    Compact,
    Wide,
    Mini,
}

impl RmpcLayout {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Self::Compact,
            "wide" => Self::Wide,
            "mini" => Self::Mini,
            _ => Self::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcBorders {
    #[default]
    Double,
    Plain,
    Rounded,
    Thick,
}

impl RmpcBorders {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "plain" => Self::Plain,
            "rounded" => Self::Rounded,
            "thick" => Self::Thick,
            _ => Self::Double,
        }
    }

    /// Maps Evoker's `[tui].frame_style` to `rmpc`'s native `border_symbols` type.
    #[must_use]
    pub const fn from_tui_frame_style(style: TuiFrameStyle) -> Self {
        match style {
            TuiFrameStyle::Rounded => Self::Rounded,
            TuiFrameStyle::Double => Self::Double,
            TuiFrameStyle::Thick | TuiFrameStyle::Block => Self::Thick,
            TuiFrameStyle::Thin
            | TuiFrameStyle::Dashed
            | TuiFrameStyle::Ascii
            | TuiFrameStyle::None => Self::Plain,
        }
    }

    pub(super) const fn ron_symbol(self) -> &'static str {
        match self {
            Self::Double => "Double",
            Self::Plain => "Plain",
            Self::Rounded => "Rounded",
            Self::Thick => "Thick",
        }
    }

    pub(super) const fn queue_header_joins(self) -> (&'static str, &'static str) {
        match self {
            Self::Double => ("╠", "╣"),
            Self::Thick => ("┣", "┫"),
            Self::Plain | Self::Rounded => ("├", "┤"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcProgressStyle {
    #[default]
    Dotted,
    Pacman,
    Dots,
    Line,
    Rounded,
    Plain,
}

impl RmpcProgressStyle {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pacman" => Self::Pacman,
            "dots" => Self::Dots,
            "line" => Self::Line,
            "rounded" => Self::Rounded,
            "plain" => Self::Plain,
            _ => Self::Dotted,
        }
    }

    const fn ron_symbols(self) -> &'static str {
        match self {
            Self::Dotted => r#"["·", "·", "●", "·", "·"]"#,
            Self::Pacman => r#"[" ", " ", "ᗧ", "·", "ᗣ"]"#,
            Self::Dots => r#"["●", "●", "●", "○", "○"]"#,
            Self::Line => r#"["━", "━", "●", "─", "─"]"#,
            Self::Rounded => r#"["", "█", "█", "░", ""]"#,
            Self::Plain => r#"["█", "█", "█", " ", "█"]"#,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcCavaShape {
    #[default]
    Mirror,
    Spectrum,
    Top,
    Dense,
    Chunky,
    DenseMirror,
}

impl RmpcCavaShape {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "spectrum" => Self::Spectrum,
            "top" => Self::Top,
            "dense" => Self::Dense,
            "chunky" => Self::Chunky,
            "densemirror" => Self::DenseMirror,
            _ => Self::Mirror,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcCavaColor {
    #[default]
    Layers,
    Gradient,
    Solid,
    Rainbow,
}

impl RmpcCavaColor {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gradient" => Self::Gradient,
            "solid" => Self::Solid,
            "rainbow" => Self::Rainbow,
            _ => Self::Layers,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcCavaSymbols {
    #[default]
    Braille,
    Blocks,
    Shades,
}

impl RmpcCavaSymbols {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blocks" => Self::Blocks,
            "shades" => Self::Shades,
            _ => Self::Braille,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcDirsStyle {
    #[default]
    Tree,
    Columns,
}

impl RmpcDirsStyle {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "columns" => Self::Columns,
            _ => Self::Tree,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RmpcSelectionStyle {
    #[default]
    Filled,
    Soft,
}

impl RmpcSelectionStyle {
    fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "soft" => Self::Soft,
            _ => Self::Filled,
        }
    }
}

/// User-editable `rmpc` options loaded from `~/.config/evoker/rmpc/user.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RmpcOptions {
    pub layout: RmpcLayout,
    pub borders: RmpcBorders,
    pub progress: RmpcProgressStyle,
    pub cava_shape: RmpcCavaShape,
    pub cava_color: RmpcCavaColor,
    pub cava_symbols: RmpcCavaSymbols,
    pub dirs: RmpcDirsStyle,
    pub selection: RmpcSelectionStyle,
    pub mpd_address: Option<String>,
    pub lyrics_dir: Option<String>,
    pub cava_fifo: Option<String>,
    pub on_song_change: Option<String>,
    pub cava_framerate: u32,
    pub cava_sample_rate: u32,
    pub cava_channels: u32,
}

impl Default for RmpcOptions {
    fn default() -> Self {
        Self {
            layout: RmpcLayout::Full,
            borders: RmpcBorders::Double,
            progress: RmpcProgressStyle::Dotted,
            cava_shape: RmpcCavaShape::Mirror,
            cava_color: RmpcCavaColor::Layers,
            cava_symbols: RmpcCavaSymbols::Braille,
            dirs: RmpcDirsStyle::Tree,
            selection: RmpcSelectionStyle::Filled,
            mpd_address: None,
            lyrics_dir: None,
            cava_fifo: None,
            on_song_change: None,
            cava_framerate: 60,
            cava_sample_rate: 44_100,
            cava_channels: 2,
        }
    }
}

impl RmpcOptions {
    #[must_use]
    pub fn from_map(map: &Map<String, Value>) -> Self {
        let mut opts = Self::default();
        let str_key = |k: &str| {
            map.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        if let Some(v) = str_key("layout") {
            opts.layout = RmpcLayout::from_str_lossy(v);
        }
        if let Some(v) = str_key("borders") {
            opts.borders = RmpcBorders::from_str_lossy(v);
        }
        if let Some(v) = str_key("progress") {
            opts.progress = RmpcProgressStyle::from_str_lossy(v);
        }
        if let Some(v) = str_key("cava_shape").or_else(|| str_key("cava")) {
            opts.cava_shape = RmpcCavaShape::from_str_lossy(v);
        }
        if let Some(v) = str_key("cava_color").or_else(|| str_key("color")) {
            opts.cava_color = RmpcCavaColor::from_str_lossy(v);
        }
        if let Some(v) = str_key("cava_symbols").or_else(|| str_key("symbols")) {
            opts.cava_symbols = RmpcCavaSymbols::from_str_lossy(v);
        }
        if let Some(v) = str_key("dirs") {
            opts.dirs = RmpcDirsStyle::from_str_lossy(v);
        }
        if let Some(v) = str_key("selection") {
            opts.selection = RmpcSelectionStyle::from_str_lossy(v);
        }
        opts.mpd_address = str_key("mpd_address")
            .filter(|s| !s.eq_ignore_ascii_case("auto"))
            .map(str::to_owned);
        opts.lyrics_dir = str_key("lyrics_dir")
            .filter(|s| !s.eq_ignore_ascii_case("auto"))
            .map(str::to_owned);
        opts.cava_fifo = str_key("cava_fifo")
            .filter(|s| !s.eq_ignore_ascii_case("auto"))
            .map(str::to_owned);
        opts.on_song_change = str_key("on_song_change")
            .filter(|s| !s.eq_ignore_ascii_case("auto") && !s.eq_ignore_ascii_case("none"))
            .map(str::to_owned);
        if let Some(n) = map.get("cava_framerate").and_then(Value::as_u64) {
            opts.cava_framerate = u32::try_from(n.clamp(15, 120)).unwrap_or(60);
        }
        if let Some(n) = map.get("cava_sample_rate").and_then(Value::as_u64) {
            opts.cava_sample_rate = u32::try_from(n.clamp(8_000, 192_000)).unwrap_or(44_100);
        }
        if let Some(n) = map.get("cava_channels").and_then(Value::as_u64) {
            opts.cava_channels = u32::try_from(n.clamp(1, 2)).unwrap_or(2);
        }
        opts
    }
}

#[must_use]
pub fn read_rmpc_options_with_tui(
    paths: &ThemedAppsPaths,
    frame_style: Option<TuiFrameStyle>,
) -> RmpcOptions {
    let map = fs::read_to_string(paths.rmpc_user_overrides())
        .ok()
        .and_then(|txt| serde_json::from_str::<Value>(&txt).ok())
        .and_then(|v| v.as_object().cloned());
    let has_explicit_borders = map.as_ref().is_some_and(|m| {
        m.get("borders")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty() && !s.eq_ignore_ascii_case("auto"))
    });
    let mut opts = map
        .as_ref()
        .map_or_else(RmpcOptions::default, RmpcOptions::from_map);
    if !has_explicit_borders && let Some(style) = frame_style {
        opts.borders = RmpcBorders::from_tui_frame_style(style);
    }
    opts
}

/// Renders `~/.config/evoker/rmpc/themes/evoker.ron` using the active palette and user options.
#[must_use]
pub fn render_rmpc_theme_with_options(p: &Palette, opts: &RmpcOptions) -> String {
    let (bg, surf, brd, fg, muted, acc1, acc2) = (
        hex(p.bg),
        hex(p.surface),
        hex(p.border),
        hex(p.fg),
        hex(p.muted),
        hex(p.accent1),
        hex(p.accent2),
    );
    let on_acc1 = contrast_on(p.accent1);
    let err = err_hex(p.bg);
    let current_item = match opts.selection {
        RmpcSelectionStyle::Filled => {
            format!(r#"(fg: "{on_acc1}", bg: "{acc1}", modifiers: "Bold")"#)
        }
        RmpcSelectionStyle::Soft => {
            format!(r#"(fg: "{acc1}", bg: "{surf}", modifiers: "Bold")"#)
        }
    };
    let dirs_block = match opts.dirs {
        RmpcDirsStyle::Tree => format!(
            r#"    browser_column_widths: [18, 32, 50],
    symbols: (
        song: "├─ 󰎆 ",
        dir: " ",
        playlist: "P",
        marker: "M",
        ellipsis: "...",
        song_style: None,
        dir_style: (fg: "{muted}"),
        playlist_style: None,
    ),"#
        ),
        RmpcDirsStyle::Columns => "    browser_column_widths: [20, 38, 42],".to_owned(),
    };
    let cava_block = render_cava_block(&bg, &muted, &acc1, &acc2, opts);
    let prog_title = render_progress_title(&acc1, &acc2, &brd);
    let layout_block = render_layout_block(opts.layout, opts.borders.ron_symbol(), &prog_title);
    let prog_syms = opts.progress.ron_symbols();

    format!(
        r#"#![enable(implicit_some)]
#![enable(unwrap_newtypes)]
#![enable(unwrap_variant_newtypes)]
(
    background_color: "{bg}",
    text_color: "{fg}",
    header_background_color: "{bg}",
    modal_background_color: "{surf}",
    modal_backdrop: true,
    preview_label_style: (fg: "{acc2}"),
    preview_metadata_group_style: (fg: "{acc2}", modifiers: "Bold"),
    highlighted_item_style: (fg: "{acc1}", modifiers: "Bold"),
    current_item_style: {current_item},
    borders_style: (fg: "{brd}"),
    highlight_border_style: (fg: "{acc1}"),
    level_styles: (
        info: (fg: "{acc1}", bg: "{bg}"),
        warn: (fg: "{acc2}", bg: "{bg}"),
        error: (fg: "{err}", bg: "{bg}"),
        debug: (fg: "{muted}", bg: "{bg}"),
        trace: (fg: "{muted}", bg: "{bg}"),
    ),
    progress_bar: (
        symbols: {prog_syms},
        track_style: (fg: "{brd}"),
        elapsed_style: (fg: "{acc1}"),
        thumb_style: (fg: "{acc1}"),
        use_track_when_empty: true,
    ),
    scrollbar: (
        symbols: ["│", "█", "▲", "▼"],
        track_style: (fg: "{brd}"),
        ends_style: (fg: "{brd}"),
        thumb_style: (fg: "{acc1}"),
    ),
    tab_bar: (
        active_style: (fg: "{on_acc1}", bg: "{acc1}", modifiers: "Bold"),
        inactive_style: (fg: "{fg}"),
    ),
{dirs_block}
{cava_block}
{layout_block}
)
"#
    )
}

/// Renders `~/.config/evoker/rmpc/themes/evoker.ron` with Evoker's default `inir-hub` layout.
#[cfg(test)]
#[must_use]
pub fn render_rmpc_theme(p: &Palette) -> String {
    render_rmpc_theme_with_options(p, &RmpcOptions::default())
}

/// Reloads ONLY `rmpc` processes launched with Evoker's isolated config directory.
#[cfg(not(test))]
pub fn notify_evoker_rmpc(rmpc_dir: &Path, theme_path: &Path) {
    let target = rmpc_dir.to_string_lossy();
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let pid = entry.file_name();
        let Some(pid_str) = pid.to_str() else {
            continue;
        };
        if !pid_str.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let Ok(raw) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let args: Vec<String> = raw
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        let is_rmpc = args
            .first()
            .and_then(|a| Path::new(a).file_name())
            .and_then(|n| n.to_str())
            == Some("rmpc");
        if is_rmpc && args.iter().skip(1).any(|a| a.contains(target.as_ref())) {
            let _ = Command::new("rmpc")
                .args(["remote", "--pid", pid_str, "set", "theme"])
                .arg(theme_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(test)]
pub fn notify_evoker_rmpc(_rmpc_dir: &Path, _theme_path: &Path) {}

pub fn sync_rmpc_files(paths: &ThemedAppsPaths, palette: &Palette) -> Result<(), String> {
    sync_rmpc_files_with_tui(paths, palette, None)
}

pub fn sync_rmpc_files_with_tui(
    paths: &ThemedAppsPaths,
    palette: &Palette,
    frame_style: Option<TuiFrameStyle>,
) -> Result<(), String> {
    let opts = read_rmpc_options_with_tui(paths, frame_style);
    let cfg = render_rmpc_config(paths, &opts);
    write_atomic(&paths.rmpc_conf(), cfg.as_bytes(), false).map_err(|e| e.to_string())?;
    let theme = render_rmpc_theme_with_options(palette, &opts);
    write_atomic(&paths.rmpc_theme(), theme.as_bytes(), false).map_err(|e| e.to_string())?;
    notify_evoker_rmpc(&paths.rmpc_dir(), &paths.rmpc_theme());
    Ok(())
}

pub fn set_rmpc_enabled(
    paths: &ThemedAppsPaths,
    enabled: bool,
    palette: &Palette,
) -> Result<&'static str, String> {
    if enabled {
        let user_path = paths.rmpc_user_overrides();
        if !user_path.is_file() {
            write_atomic(&user_path, RMPC_USER_EXAMPLE.as_bytes(), false)
                .map_err(|e| format!("rmpc user.json: {e}"))?;
        }
        write_atomic(&paths.rmpc_bin(), RMPC_WRAPPER_SH.as_bytes(), true)
            .map_err(|e| e.to_string())?;
        sync_rmpc_files(paths, palette)?;
        write_atomic(&paths.marker_file("rmpc"), b"1\n", false).map_err(|e| e.to_string())?;
        Ok("rmpc activado (evoker-rmpc · user.json)")
    } else {
        let _ = fs::remove_file(paths.marker_file("rmpc"));
        let _ = fs::remove_file(paths.rmpc_bin());
        let _ = fs::remove_file(paths.rmpc_theme());
        let _ = fs::remove_file(paths.rmpc_conf());
        let _ = fs::remove_dir(paths.rmpc_dir().join("themes"));
        let _ = fs::remove_dir(paths.rmpc_dir());
        Ok("rmpc desactivado (user.json conservado)")
    }
}
