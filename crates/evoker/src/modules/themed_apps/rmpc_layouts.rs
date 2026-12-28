//! Layout, progress-bar title, cava visualizer, and `config.ron` builders for `rmpc`.

use std::fmt::Write as _;

use super::backend::ThemedAppsPaths;
use super::rmpc::{RmpcCavaColor, RmpcCavaShape, RmpcCavaSymbols, RmpcLayout, RmpcOptions};

pub(super) fn ron_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

pub(super) fn render_progress_title(acc1: &str, acc2: &str, brd: &str) -> String {
    format!(
        r#"[(kind: Text(" ")), (kind: Property(Status(Elapsed))), (kind: Text(" / ")), (kind: Property(Status(Duration))), (kind: Group([(kind: Text(" (")), (kind: Property(Status(Bitrate))), (kind: Text(" kbps)"))])), (kind: Text(" [")), (kind: Property(Status(RepeatV2(on_label: "R", off_label: "R", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"))))), (kind: Text(" ")), (kind: Property(Status(RandomV2(on_label: "z", off_label: "z", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"))))), (kind: Text(" ")), (kind: Property(Status(ConsumeV2(on_label: "c", off_label: "c", oneshot_label: "c", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"), oneshot_style: (fg: "{acc2}", modifiers: "Bold"))))), (kind: Text(" ")), (kind: Property(Status(SingleV2(on_label: "1", off_label: "1", oneshot_label: "1", on_style: (fg: "{acc1}", modifiers: "Bold"), off_style: (fg: "{brd}", modifiers: "Dim"), oneshot_style: (fg: "{acc2}", modifiers: "Bold"))))), (kind: Text("] "))]"#
    )
}

pub(super) fn render_cava_block(
    bg: &str,
    muted: &str,
    acc1: &str,
    acc2: &str,
    opts: &RmpcOptions,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "    cava: (");
    let _ = writeln!(out, "        bg_color: \"{bg}\",");
    match opts.cava_shape {
        RmpcCavaShape::Mirror => {
            let _ = writeln!(out, "        orientation: Horizontal,");
        }
        RmpcCavaShape::Top => {
            let _ = writeln!(out, "        orientation: Top,");
        }
        RmpcCavaShape::Dense => {
            let _ = writeln!(out, "        bar_spacing: 0,");
        }
        RmpcCavaShape::DenseMirror => {
            let _ = writeln!(out, "        orientation: Horizontal,");
            let _ = writeln!(out, "        bar_spacing: 0,");
        }
        RmpcCavaShape::Chunky => {
            let _ = writeln!(out, "        bar_width: 2,");
        }
        RmpcCavaShape::Spectrum => {}
    }
    match opts.cava_symbols {
        RmpcCavaSymbols::Braille => {
            let _ = writeln!(
                out,
                "        bar_symbols: ['⡀', '⣀', '⣄', '⣤', '⣦', '⣶', '⣷', '⣿'],"
            );
            let _ = writeln!(
                out,
                "        inverted_bar_symbols: ['⠁', '⠉', '⠋', '⠛', '⠟', '⠿', '⡿', '⣿'],"
            );
        }
        RmpcCavaSymbols::Shades => {
            let _ = writeln!(
                out,
                "        bar_symbols: ['░', '░', '▒', '▒', '▓', '▓', '█', '█'],"
            );
            let _ = writeln!(
                out,
                "        inverted_bar_symbols: ['░', '░', '▒', '▒', '▓', '▓', '█', '█'],"
            );
        }
        RmpcCavaSymbols::Blocks => {}
    }
    match opts.cava_color {
        RmpcCavaColor::Layers => {
            let _ = writeln!(
                out,
                "        bar_color: Rows([\"{muted}\", \"{acc1}\", \"{acc2}\"]),"
            );
        }
        RmpcCavaColor::Solid => {
            let _ = writeln!(out, "        bar_color: Single(\"{acc1}\"),");
        }
        RmpcCavaColor::Gradient => {
            let _ = writeln!(out, "        bar_color: Gradient({{");
            let _ = writeln!(out, "            0: \"{muted}\",");
            let _ = writeln!(out, "            50: \"{acc1}\",");
            let _ = writeln!(out, "            100: \"{acc2}\",");
            let _ = writeln!(out, "        }}),");
        }
        RmpcCavaColor::Rainbow => {
            let _ = writeln!(out, "        bar_color: Gradient({{");
            let _ = writeln!(out, "            0: \"#FF3B3B\",");
            let _ = writeln!(out, "            20: \"#FF9F1C\",");
            let _ = writeln!(out, "            40: \"#FFE74C\",");
            let _ = writeln!(out, "            60: \"#4CD964\",");
            let _ = writeln!(out, "            80: \"#2F8BFF\",");
            let _ = writeln!(out, "            100: \"#B266FF\",");
            let _ = writeln!(out, "        }}),");
        }
    }
    out.push_str("    ),");
    out
}

pub(super) fn render_layout_block(
    layout: RmpcLayout,
    border_sym: &str,
    prog_title: &str,
) -> String {
    let info_panes = r#"(size: "1", pane: Component("title")),
                                (size: "1", pane: Component("artist_and_album")),
                                (size: "1", pane: Pane(Property(content: [(kind: Property(Status(QueueLength()))), (kind: Text(" songs / ")), (kind: Property(Status(QueueTimeTotal()))), (kind: Text(" total"))], align: Center))),"#;
    match layout {
        RmpcLayout::Full => format!(
            r#"    layout: Split(
        direction: Horizontal,
        panes: [
            (
                size: "38",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "16", borders: "ALL", border_symbols: {border_sym}, pane: Pane(AlbumArt)),
                        (size: "5", borders: "ALL", border_symbols: {border_sym}, pane: Split(
                            direction: Vertical,
                            panes: [
                                {info_panes}
                            ],
                        )),
                        (size: "100%", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Lyrics)),
                    ],
                ),
            ),
            (
                size: "100%",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "3", borders: "ALL", border_symbols: {border_sym}, border_title: {prog_title}, border_title_alignment: Left, pane: Pane(ProgressBar)),
                        (size: "1", pane: Pane(Tabs)),
                        (size: "100%", pane: Pane(TabContent)),
                        (size: "6", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Cava)),
                    ],
                ),
            ),
        ],
    ),"#
        ),
        RmpcLayout::Compact => format!(
            r#"    layout: Split(
        direction: Horizontal,
        panes: [
            (
                size: "24",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "12", borders: "ALL", border_symbols: {border_sym}, pane: Pane(AlbumArt)),
                        (size: "100%", borders: "ALL", border_symbols: {border_sym}, pane: Split(
                            direction: Vertical,
                            panes: [
                                {info_panes}
                            ],
                        )),
                    ],
                ),
            ),
            (
                size: "100%",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "5", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Cava)),
                        (size: "1", pane: Pane(Tabs)),
                        (
                            size: "100%",
                            pane: Split(
                                direction: Horizontal,
                                panes: [
                                    (size: "20", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Lyrics)),
                                    (size: "100%", pane: Pane(TabContent)),
                                ],
                            ),
                        ),
                        (size: "3", borders: "ALL", border_symbols: {border_sym}, border_title: {prog_title}, border_title_alignment: Left, pane: Pane(ProgressBar)),
                    ],
                ),
            ),
        ],
    ),"#
        ),
        RmpcLayout::Wide => format!(
            r#"    layout: Split(
        direction: Vertical,
        panes: [
            (
                size: "100%",
                pane: Split(
                    direction: Horizontal,
                    panes: [
                        (
                            size: "42",
                            pane: Split(
                                direction: Vertical,
                                panes: [
                                    (size: "20", borders: "ALL", border_symbols: {border_sym}, pane: Pane(AlbumArt)),
                                    (size: "100%", borders: "ALL", border_symbols: {border_sym}, pane: Split(
                                        direction: Vertical,
                                        panes: [
                                            {info_panes}
                                        ],
                                    )),
                                ],
                            ),
                        ),
                        (
                            size: "100%",
                            pane: Split(
                                direction: Vertical,
                                panes: [
                                    (size: "3", borders: "ALL", border_symbols: {border_sym}, border_title: {prog_title}, border_title_alignment: Left, pane: Pane(ProgressBar)),
                                    (size: "1", pane: Pane(Tabs)),
                                    (size: "100%", pane: Pane(TabContent)),
                                ],
                            ),
                        ),
                        (size: "38", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Lyrics)),
                    ],
                ),
            ),
            (size: "8", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Cava)),
        ],
    ),"#
        ),
        RmpcLayout::Mini => format!(
            r#"    layout: Split(
        direction: Horizontal,
        panes: [
            (size: "22", borders: "ALL", border_symbols: {border_sym}, pane: Pane(AlbumArt)),
            (
                size: "100%",
                pane: Split(
                    direction: Vertical,
                    panes: [
                        (size: "4", borders: "ALL", border_symbols: {border_sym}, pane: Split(
                            direction: Vertical,
                            panes: [
                                (size: "1", pane: Component("title")),
                                (size: "1", pane: Component("artist_and_album")),
                            ],
                        )),
                        (size: "3", borders: "ALL", border_symbols: {border_sym}, border_title: {prog_title}, border_title_alignment: Left, pane: Pane(ProgressBar)),
                        (size: "100%", pane: Pane(TabContent)),
                        (size: "4", borders: "ALL", border_symbols: {border_sym}, pane: Pane(Cava)),
                    ],
                ),
            ),
        ],
    ),"#
        ),
    }
}

fn resolve_mpd_address(paths: &ThemedAppsPaths, opts: &RmpcOptions) -> String {
    if let Some(ref addr) = opts.mpd_address {
        return addr.clone();
    }
    let cfg_sock = paths.config_home.join("mpd/socket");
    if cfg_sock.exists() {
        return cfg_sock.to_string_lossy().into_owned();
    }
    if let Some(ref rt) = paths.runtime_dir {
        let rt_sock = rt.join("mpd/socket");
        if rt_sock.exists() {
            return rt_sock.to_string_lossy().into_owned();
        }
    }
    "127.0.0.1:6600".to_owned()
}

fn resolve_lyrics_dir(paths: &ThemedAppsPaths, opts: &RmpcOptions) -> String {
    if let Some(ref dir) = opts.lyrics_dir {
        return dir.clone();
    }
    let xdg_lyrics = paths.data_home.join("rmpc/lyrics");
    if xdg_lyrics.is_dir() {
        return xdg_lyrics.to_string_lossy().into_owned();
    }
    "~/Music".to_owned()
}

fn resolve_cava_fifo(paths: &ThemedAppsPaths, opts: &RmpcOptions) -> String {
    if let Some(ref fifo) = opts.cava_fifo {
        return fifo.clone();
    }
    paths.runtime_dir.as_ref().map_or_else(
        || "/tmp/mpd.fifo".to_owned(),
        |rt| rt.join("mpd.fifo").to_string_lossy().into_owned(),
    )
}

fn resolve_on_song_change(paths: &ThemedAppsPaths, opts: &RmpcOptions) -> Option<String> {
    if let Some(ref script) = opts.on_song_change {
        return Some(script.clone());
    }
    let managed = paths.data_home.join("evoker/extras/rmpc/on-song-change.sh");
    managed
        .is_file()
        .then(|| managed.to_string_lossy().into_owned())
}

/// Renders `~/.config/evoker/rmpc/config.ron` with all 7 tabs, double borders, and portable paths.
#[must_use]
pub fn render_rmpc_config(paths: &ThemedAppsPaths, opts: &RmpcOptions) -> String {
    let mpd_address = ron_escape(&resolve_mpd_address(paths, opts));
    let lyrics_dir = ron_escape(&resolve_lyrics_dir(paths, opts));
    let cache_dir = ron_escape(&paths.cache_home.join("rmpc").to_string_lossy());
    let cava_fifo = ron_escape(&resolve_cava_fifo(paths, opts));
    let on_song_change_line = resolve_on_song_change(paths, opts)
        .map(|p| format!("    on_song_change: [\"{}\"],\n", ron_escape(&p)))
        .unwrap_or_default();
    let border_sym = opts.borders.ron_symbol();
    let (join_l, join_r) = opts.borders.queue_header_joins();
    let fps = opts.cava_framerate;
    let sr = opts.cava_sample_rate;
    let ch = opts.cava_channels;

    let mut simple_tabs = String::new();
    for (name, pane) in [
        ("Directories", "Directories"),
        ("Artists", "Artists"),
        ("Album Artists", "AlbumArtists"),
        ("Albums", "Albums"),
        ("Playlists", "Playlists"),
        ("Search", "Search"),
    ] {
        let _ = write!(
            simple_tabs,
            "        (\n\
             \x20           name: \"{name}\",\n\
             \x20           borders: \"ALL\",\n\
             \x20           border_symbols: {border_sym},\n\
             \x20           pane: Split(\n\
             \x20               size: \"100%\",\n\
             \x20               direction: Vertical,\n\
             \x20               panes: [(pane: Pane({pane}), size: \"100%\", borders: \"ALL\", border_symbols: {border_sym})],\n\
             \x20           ),\n\
             \x20       ),\n"
        );
    }

    format!(
        r#"#![enable(implicit_some)]
#![enable(unwrap_newtypes)]
#![enable(unwrap_variant_newtypes)]
(
    address: "{mpd_address}",
    password: None,
    theme: Some("evoker"),
    cava: (
        framerate: {fps},
        input: (method: Fifo, source: "{cava_fifo}", sample_rate: {sr}, channels: {ch}),
    ),
    cache_dir: Some("{cache_dir}"),
    lyrics_dir: Some("{lyrics_dir}"),
{on_song_change_line}    volume_step: 5,
    max_fps: 30,
    scrolloff: 2,
    wrap_navigation: false,
    enable_mouse: true,
    enable_config_hot_reload: true,
    status_update_interval_ms: 1000,
    keep_state_on_song_change: true,
    select_current_song_on_change: true,
    browser_song_sort: [Disc, Track, Artist, Title],
    directories_sort: SortFormat(group_by_type: true, reverse: false),
    album_art: (
        method: Auto,
        max_size_px: (width: 900, height: 900),
        disabled_protocols: ["http://", "https://"],
        vertical_align: Center,
        horizontal_align: Center,
    ),
    keybinds: (
        global: {{
            "q": Quit, "?": ShowHelp, ":": CommandMode,
            "z": ToggleRepeat, "x": ToggleRandom, "c": ToggleConsume, "v": ToggleSingle,
            "p": TogglePause, "s": Stop, ">": NextTrack, "<": PreviousTrack,
            "f": SeekForward, "b": SeekBack, ".": VolumeUp, ",": VolumeDown,
            "<Tab>": NextTab, "<S-Tab>": PreviousTab,
            "1": SwitchToTab("Queue"), "2": SwitchToTab("Directories"),
            "3": SwitchToTab("Artists"), "4": SwitchToTab("Album Artists"),
            "5": SwitchToTab("Albums"), "6": SwitchToTab("Playlists"), "7": SwitchToTab("Search"),
        }},
    ),
    tabs: [
        (
            name: "Queue",
            pane: Split(
                direction: Vertical,
                panes: [
                    (size: "3", borders: "ALL", border_symbols: Inherited(parent: {border_sym}, bottom_left: "{join_l}", bottom_right: "{join_r}"), pane: Pane(QueueHeader())),
                    (size: "100%", borders: "LEFT | RIGHT | BOTTOM", border_symbols: {border_sym}, pane: Pane(Queue)),
                ],
            ),
        ),
{simple_tabs}    ],
)
"#
    )
}
