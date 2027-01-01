//! Evoker TUI Chrome renderer for `evoker-walls` (clean & legible at `1366×768`).

use evoker_core::palette::Rgb;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use ratatui_image::{Resize, StatefulImage};

use crate::env::{collapse_home_tilde, rgb_to_hex};
use crate::model::{CURATED_COLORS, ProviderId, parse_hex_color};
use crate::packs::CURATED_PACKS;

use super::{Modal, TuiApp};

fn to_color(c: Rgb) -> Color {
    Color::Rgb(c.r, c.g, c.b)
}

pub(super) fn draw(frame: &mut Frame, app: &mut TuiApp) {
    let area = frame.area();
    let bg = to_color(app.palette.bg);
    let surface = to_color(app.palette.surface);
    let border = to_color(app.palette.border);
    let fg = to_color(app.palette.fg);
    let muted = to_color(app.palette.muted);
    let accent1 = to_color(app.palette.accent1);
    let accent2 = to_color(app.palette.accent2);

    frame.render_widget(Block::default().style(Style::default().bg(bg)), area);

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(2),
        ])
        .split(area);

    draw_header(frame, root[0], app, surface, border, fg, accent1, accent2);
    draw_body(
        frame, root[1], app, surface, border, fg, muted, accent1, accent2,
    );
    draw_footer(frame, root[2], app, surface, fg, muted, accent1, accent2);

    match app.modal {
        Modal::None => {}
        Modal::Search => draw_input_modal(
            frame,
            area,
            "[ SEARCH WALLPAPERS ]",
            &app.search_input,
            "Type keywords (e.g. genshin impact, minimal dark) · Enter to search · Esc cancel",
            app,
        ),
        Modal::SaveToCollection => draw_input_modal(
            frame,
            area,
            "[ SAVE TO COLLECTION ]",
            &app.collection_input,
            "Collection name (a-z, 0-9, -, _) · Enter to save · Esc cancel",
            app,
        ),
        Modal::Filters => draw_filters_modal(frame, area, app),
        Modal::Color => draw_color_modal(frame, area, app),
        Modal::Provider => draw_provider_modal(frame, area, app),
        Modal::PacksAndCollections => draw_packs_modal(frame, area, app),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_header(
    frame: &mut Frame,
    area: Rect,
    app: &TuiApp,
    surface: Color,
    border: Color,
    fg: Color,
    accent1: Color,
    accent2: Color,
) {
    let prov = app.active_collection.as_ref().map_or_else(
        || app.filter.provider.label().to_owned(),
        |c| format!("COL:{c}"),
    );
    let color_chip = match (&app.filter.color_hex, app.filter.match_evoker_palette) {
        (Some(hex), true) => format!("EVOKER:#{hex}"),
        (Some(hex), false) => format!("#{hex}"),
        (None, _) => "ANY".to_owned(),
    };
    let query_disp = if app.filter.query.is_empty() {
        "top"
    } else {
        app.filter.query.as_str()
    };

    let mut spans = vec![
        Span::styled(
            " [ EVOKER-WALLS ] ",
            Style::default().fg(accent1).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("Q:{query_disp} "), Style::default().fg(fg)),
        chip(&format!("PROV:{prov}"), accent2, surface),
        Span::raw(" "),
        chip(
            &format!("CAT:{}", app.filter.category.label()),
            accent1,
            surface,
        ),
        Span::raw(" "),
        chip(&format!("COL:{color_chip}"), accent2, surface),
        Span::raw(" "),
        chip(
            &format!("RES:{}", app.filter.resolution.label()),
            fg,
            surface,
        ),
        Span::raw(" "),
        chip(&format!("SORT:{}", app.filter.sort.label()), fg, surface),
    ];
    if app.cfg.allow_nsfw {
        spans.push(Span::raw(" "));
        spans.push(chip(
            &format!("PUR:{}", app.filter.effective_purity().label()),
            accent1,
            surface,
        ));
    }
    let line = Line::from(spans);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(app.border_type)
        .border_style(Style::default().fg(border))
        .style(Style::default().bg(surface));
    frame.render_widget(Paragraph::new(line).block(block), area);
}

fn chip(text: &str, fg: Color, bg: Color) -> Span<'static> {
    Span::styled(
        format!("[{text}]"),
        Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_body(
    frame: &mut Frame,
    area: Rect,
    app: &mut TuiApp,
    surface: Color,
    border: Color,
    fg: Color,
    muted: Color,
    accent1: Color,
    accent2: Color,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
        .split(area);

    // Left: Results list.
    let list_title = app.active_collection.as_ref().map_or_else(
        || {
            format!(
                " [ RESULTS ({}) · PAGE {} ] ",
                app.items.len(),
                app.filter.page
            )
        },
        |c| format!(" [ COLLECTION: {c} ({}) ] ", app.items.len()),
    );
    let items: Vec<ListItem> = if app.items.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            if app.busy {
                "  Fetching wallpapers..."
            } else {
                "  No wallpapers found. Press / to search or f to relax filters."
            },
            Style::default().fg(muted),
        )))]
    } else {
        app.items
            .iter()
            .map(|it| {
                let badge = provider_badge(&it.provider);
                let res = it.resolution_label();
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("[{badge}] "),
                        Style::default().fg(accent2).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(it.title.clone(), Style::default().fg(fg)),
                    Span::styled(format!("  {res}"), Style::default().fg(muted)),
                ]))
            })
            .collect()
    };

    let mut list_state = ListState::default();
    if !app.items.is_empty() {
        list_state.select(Some(app.selected));
    }
    let list = List::new(items)
        .block(
            Block::default()
                .title(list_title)
                .borders(Borders::ALL)
                .border_type(app.border_type)
                .border_style(Style::default().fg(border))
                .style(Style::default().bg(surface)),
        )
        .highlight_style(
            Style::default()
                .bg(accent1)
                .fg(to_color(app.palette.bg))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, cols[0], &mut list_state);

    // Right: Generous preview top (~75% height on 1366x768) + compact Metadata bottom.
    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(12), Constraint::Length(7)])
        .split(cols[1]);

    let preview_block = Block::default()
        .title(" [ PREVIEW ] ")
        .borders(Borders::ALL)
        .border_type(app.border_type)
        .border_style(Style::default().fg(border))
        .style(Style::default().bg(surface));
    let preview_inner = preview_block.inner(right[0]);
    frame.render_widget(preview_block, right[0]);

    if let Some(ref mut proto) = app.preview_state {
        // Resize::Scale preserves aspect ratio and scales up to fill the inner preview rect.
        let widget = StatefulImage::default().resize(Resize::Scale(None));
        frame.render_stateful_widget(widget, preview_inner, proto);
    } else {
        let msg = Paragraph::new(app.preview_status.as_str())
            .style(Style::default().fg(muted))
            .wrap(Wrap { trim: true });
        frame.render_widget(msg, preview_inner);
    }

    // Metadata box.
    let meta_lines = if let Some(it) = app.current_item() {
        let tags_str = if it.tags.is_empty() {
            "-".to_owned()
        } else {
            it.tags
                .iter()
                .take(10)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut color_spans = vec![Span::styled("Colors: ", Style::default().fg(muted))];
        if it.colors.is_empty() {
            color_spans.push(Span::styled("-", Style::default().fg(muted)));
        } else {
            for hex in it.colors.iter().take(5) {
                if let Some((_, (r, g, b))) = parse_hex_color(hex) {
                    color_spans.push(Span::styled(
                        "██ ",
                        Style::default().fg(Color::Rgb(r, g, b)),
                    ));
                }
            }
        }
        vec![
            Line::from(vec![
                Span::styled("Title: ", Style::default().fg(muted)),
                Span::styled(
                    it.title.as_str(),
                    Style::default().fg(fg).add_modifier(Modifier::BOLD),
                ),
            ]),
            Line::from(vec![
                Span::styled("Source: ", Style::default().fg(muted)),
                Span::styled(it.provider.as_str(), Style::default().fg(accent2)),
                Span::styled("  Res: ", Style::default().fg(muted)),
                Span::styled(it.resolution_label(), Style::default().fg(accent1)),
                Span::styled("  Size: ", Style::default().fg(muted)),
                Span::styled(it.size_label(), Style::default().fg(fg)),
            ]),
            Line::from(color_spans),
            Line::from(vec![
                Span::styled("Tags: ", Style::default().fg(muted)),
                Span::styled(tags_str, Style::default().fg(fg)),
            ]),
        ]
    } else {
        let shown = collapse_home_tilde(&app.paths.wallpaper_dir, app.paths.home_dir.as_deref());
        vec![Line::from(Span::styled(
            format!("Wallpapers dir: {shown}"),
            Style::default().fg(muted),
        ))]
    };

    let meta = Paragraph::new(meta_lines)
        .block(
            Block::default()
                .title(" [ METADATA ] ")
                .borders(Borders::ALL)
                .border_type(app.border_type)
                .border_style(Style::default().fg(border))
                .style(Style::default().bg(surface)),
        )
        .wrap(Wrap { trim: true });
    frame.render_widget(meta, right[1]);
}

#[allow(clippy::too_many_arguments)]
fn draw_footer(
    frame: &mut Frame,
    area: Rect,
    app: &TuiApp,
    surface: Color,
    fg: Color,
    muted: Color,
    accent1: Color,
    accent2: Color,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    if let Some((done, total)) = app.batch_progress {
        let ratio = if total == 0 {
            0.0
        } else {
            (done as f64 / total as f64).clamp(0.0, 1.0)
        };
        let gauge = Gauge::default()
            .gauge_style(Style::default().fg(accent2).bg(surface))
            .ratio(ratio)
            .label(app.status.as_str());
        frame.render_widget(gauge, rows[0]);
    } else {
        frame.render_widget(
            Paragraph::new(format!(" {}", app.status))
                .style(Style::default().fg(accent1).bg(surface)),
            rows[0],
        );
    }

    let keys = Line::from(vec![
        Span::styled(
            " /",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" search  ", Style::default().fg(muted)),
        Span::styled(
            "f",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" filter  ", Style::default().fg(muted)),
        Span::styled(
            "c",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" color  ", Style::default().fg(muted)),
        Span::styled(
            "p",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" provider  ", Style::default().fg(muted)),
        Span::styled(
            "b",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" packs/col  ", Style::default().fg(muted)),
        Span::styled(
            "a",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" save  ", Style::default().fg(muted)),
        Span::styled(
            "d",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" download  ", Style::default().fg(muted)),
        Span::styled(
            "Enter",
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" apply  ", Style::default().fg(muted)),
        Span::styled(
            "q",
            Style::default().fg(accent2).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" quit", Style::default().fg(muted)),
    ]);
    frame.render_widget(
        Paragraph::new(keys).style(Style::default().bg(surface)),
        rows[1],
    );
}

fn draw_input_modal(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    value: &str,
    hint: &str,
    app: &TuiApp,
) {
    let rect = centered_rect(64, 7, area);
    frame.render_widget(Clear, rect);
    let block = modal_block(title, app);
    let text = vec![
        Line::from(Span::styled(
            format!(" > {value}_"),
            Style::default()
                .fg(to_color(app.palette.accent1))
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!(" {hint}"),
            Style::default().fg(to_color(app.palette.muted)),
        )),
    ];
    frame.render_widget(
        Paragraph::new(text).block(block).wrap(Wrap { trim: true }),
        rect,
    );
}

fn draw_filters_modal(frame: &mut Frame, area: Rect, app: &TuiApp) {
    let mut rows = vec![
        format!("Category   : {}", app.filter.category.label()),
        format!("Resolution : {}", app.filter.resolution.label()),
        format!("Sort Order : {}", app.filter.sort.label()),
    ];
    if app.cfg.allow_nsfw {
        rows.push(format!(
            "Purity     : {}",
            app.filter.effective_purity().label()
        ));
    }
    rows.push("Reset all filters".to_owned());
    let rect = centered_rect(54, (rows.len() as u16 + 4).max(9), area);
    frame.render_widget(Clear, rect);
    render_modal_list(
        frame,
        rect,
        " [ FILTERS · Enter/Space cycle · Esc close ] ",
        &rows,
        app.modal_idx,
        app,
    );
}

fn draw_color_modal(frame: &mut Frame, area: Rect, app: &TuiApp) {
    let rect = centered_rect(68, 13, area);
    frame.render_widget(Clear, rect);
    let accent = rgb_to_hex(app.palette.accent1);
    let mut lines = vec![Line::from(Span::styled(
        format!(
            " [m] Match Evoker Palette (#{accent})   [x] Clear color   [Enter] Pick   [Esc] Close"
        ),
        Style::default().fg(to_color(app.palette.accent2)),
    ))];
    lines.push(Line::from(""));
    for chunk_idx in 0..CURATED_COLORS.len().div_ceil(5) {
        let mut spans = Vec::new();
        for col in 0..5 {
            let idx = chunk_idx * 5 + col;
            let Some((hex, name)) = CURATED_COLORS.get(idx) else {
                continue;
            };
            let (_, (r, g, b)) = parse_hex_color(hex).unwrap_or_default();
            let marker = if idx == app.modal_idx { ">" } else { " " };
            spans.push(Span::styled(
                format!("{marker}██"),
                Style::default().fg(Color::Rgb(r, g, b)),
            ));
            let style = if idx == app.modal_idx {
                Style::default()
                    .fg(to_color(app.palette.accent1))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(to_color(app.palette.fg))
            };
            spans.push(Span::styled(format!(" {name:<9}"), style));
        }
        lines.push(Line::from(spans));
    }
    frame.render_widget(
        Paragraph::new(lines).block(modal_block(" [ COLOR FILTER ] ", app)),
        rect,
    );
}

fn draw_provider_modal(frame: &mut Frame, area: Rect, app: &TuiApp) {
    let mut rows: Vec<String> = ProviderId::choices(app.cfg.allow_nsfw)
        .iter()
        .map(|p| format!("Provider: {}", p.label()))
        .collect();
    for c in &app.collections {
        rows.push(format!("Collection: {c}"));
    }
    let rect = centered_rect(50, (rows.len() as u16 + 4).clamp(8, 16), area);
    frame.render_widget(Clear, rect);
    render_modal_list(
        frame,
        rect,
        " [ PROVIDER / COLLECTION · Enter select ] ",
        &rows,
        app.modal_idx,
        app,
    );
}

fn draw_packs_modal(frame: &mut Frame, area: Rect, app: &TuiApp) {
    let (title, rows): (&str, Vec<String>) = if app.packs_tab_collections {
        let r = if app.collections.is_empty() {
            vec!["(No collections yet — press 'a' on a wallpaper to create one)".to_owned()]
        } else {
            app.collections
                .iter()
                .map(|c| format!("{c}  [Enter: batch download · o: browse]"))
                .collect()
        };
        (" [ COLLECTIONS · Tab->Packs ] ", r)
    } else {
        let r = CURATED_PACKS
            .iter()
            .map(|p| format!("{} ({} walls) — {}", p.name, p.default_count, p.description))
            .collect();
        (" [ CURATED PACKS · Tab->Collections · Enter download ] ", r)
    };
    let rect = centered_rect(76, (rows.len() as u16 + 4).clamp(8, 14), area);
    frame.render_widget(Clear, rect);
    render_modal_list(frame, rect, title, &rows, app.modal_idx, app);
}

fn render_modal_list(
    frame: &mut Frame,
    rect: Rect,
    title: &str,
    rows: &[String],
    selected: usize,
    app: &TuiApp,
) {
    let items: Vec<ListItem> = rows
        .iter()
        .map(|r| {
            ListItem::new(Line::from(Span::styled(
                r.as_str(),
                Style::default().fg(to_color(app.palette.fg)),
            )))
        })
        .collect();
    let mut state = ListState::default();
    if !rows.is_empty() {
        state.select(Some(selected.min(rows.len() - 1)));
    }
    let list = List::new(items)
        .block(modal_block(title, app))
        .highlight_style(
            Style::default()
                .bg(to_color(app.palette.accent1))
                .fg(to_color(app.palette.bg))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, rect, &mut state);
}

fn modal_block<'a>(title: &'a str, app: &TuiApp) -> Block<'a> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_type(app.border_type)
        .border_style(Style::default().fg(to_color(app.palette.accent1)))
        .style(Style::default().bg(to_color(app.palette.surface)))
}

fn centered_rect(max_w: u16, height: u16, area: Rect) -> Rect {
    let w = max_w.min(area.width.saturating_sub(4)).max(24);
    let h = height.min(area.height.saturating_sub(2)).max(5);
    let x = area.x + area.width.saturating_sub(w) / 2;
    let y = area.y + area.height.saturating_sub(h) / 2;
    Rect::new(x, y, w, h)
}

fn provider_badge(provider: &str) -> &'static str {
    match provider {
        "wallhaven" => "WH",
        "konachan" => "KC",
        "safebooru" => "SB",
        "danbooru" => "DB",
        "yande.re" => "YR",
        "local" => "LOC",
        _ => "WL",
    }
}
