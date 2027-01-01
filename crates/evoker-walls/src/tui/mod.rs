//! Interactive `ratatui` TUI for `evoker-walls` with Kitty/halfblocks image preview,
//! Evoker TUI Chrome palette, modals, and non-blocking background workers.

mod render;

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use evoker_core::config::{Config, TuiFrameStyle};
use evoker_core::palette::Palette;
use image::DynamicImage;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::widgets::BorderType;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;

use crate::collections::{self, Collection};
use crate::env::{
    WallsConfig, WallsPaths, apply_wallpaper_via_evoker, collapse_home_tilde, load_evoker_palette,
    palette_fingerprint, rgb_to_hex,
};
use crate::http::{
    DownloadOutcome, HttpClient, REQUEST_TIMEOUT_SECS, download_wallpaper, fetch_thumbnail_cached,
};
use crate::model::{
    CURATED_COLORS, ProviderId, Purity, SearchFilter, SearchOutcome, WallpaperItem,
    nearest_wallhaven_hex,
};
use crate::packs::{BatchSummary, CURATED_PACKS, download_batch, download_curated_pack};
use crate::providers::search_wallpapers;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Modal {
    None,
    Search,
    Filters,
    Color,
    Provider,
    PacksAndCollections,
    SaveToCollection,
}

enum WorkerMsg {
    SearchDone {
        seq: u64,
        outcome: SearchOutcome,
    },
    ThumbLoaded {
        item_key: String,
        image: Result<DynamicImage, String>,
    },
    DownloadDone {
        result: Result<DownloadOutcome, String>,
        apply_after: bool,
    },
    BatchProgress(BatchSummary),
    BatchDone(Result<BatchSummary, String>),
}

pub(super) struct TuiApp {
    pub paths: WallsPaths,
    pub cfg: WallsConfig,
    pub palette: Palette,
    palette_fp: Option<(u128, u64)>,
    palette_watch_until: Option<Instant>,
    pub border_type: BorderType,
    pub filter: SearchFilter,
    pub active_collection: Option<String>,
    pub collections: Vec<String>,
    pub items: Vec<WallpaperItem>,
    pub selected: usize,
    pub modal: Modal,
    pub search_input: String,
    pub collection_input: String,
    pub modal_idx: usize,
    pub packs_tab_collections: bool,
    pub status: String,
    pub busy: bool,
    pub batch_progress: Option<(usize, usize)>,
    pub preview_state: Option<StatefulProtocol>,
    pub preview_key: Option<String>,
    pub preview_status: String,
    picker: Picker,
    client: HttpClient,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    search_seq: u64,
    should_quit: bool,
}

/// Launches the interactive TUI (restores terminal cleanly even on error).
pub fn run_tui(
    paths: WallsPaths,
    cfg: WallsConfig,
    initial_query: Option<String>,
) -> Result<(), String> {
    let picker = Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks());
    let palette = load_evoker_palette(&paths);
    let border_type = resolve_border_type(&paths);

    enable_raw_mode().map_err(|e| format!("raw mode: {e}"))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| format!("alt screen: {e}"))?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| format!("terminal init: {e}"))?;

    let mut app = TuiApp::new(paths, cfg, palette, border_type, picker, initial_query);
    app.trigger_search();

    let run_res = event_loop(&mut terminal, &mut app);

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();
    run_res
}

fn resolve_border_type(paths: &WallsPaths) -> BorderType {
    let cfg = Config::from_file(&paths.evoker.config_file()).unwrap_or_default();
    match cfg.tui.frame_style {
        TuiFrameStyle::Double => BorderType::Double,
        TuiFrameStyle::Thick | TuiFrameStyle::Block => BorderType::Thick,
        TuiFrameStyle::Rounded => BorderType::Rounded,
        _ => BorderType::Plain,
    }
}

impl TuiApp {
    fn new(
        paths: WallsPaths,
        cfg: WallsConfig,
        palette: Palette,
        border_type: BorderType,
        picker: Picker,
        initial_query: Option<String>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let collections = collections::list_collections(&paths.collections_dir).unwrap_or_default();
        let mut filter = SearchFilter {
            provider: cfg.default_provider,
            allow_nsfw: cfg.allow_nsfw,
            ..SearchFilter::default()
        };
        if !cfg.allow_nsfw && filter.provider.is_nsfw_only_provider() {
            filter.provider = ProviderId::All;
        }
        if let Some(q) = initial_query {
            filter.query = q;
        }
        let search_input = filter.query.clone();
        let palette_fp = palette_fingerprint(&paths.palette_json);
        Self {
            paths,
            cfg,
            palette,
            palette_fp,
            palette_watch_until: None,
            border_type,
            filter,
            active_collection: None,
            collections,
            items: Vec::new(),
            selected: 0,
            modal: Modal::None,
            search_input,
            collection_input: String::new(),
            modal_idx: 0,
            packs_tab_collections: false,
            status: "Ready · Press / to search or b for packs/collections".to_owned(),
            busy: false,
            batch_progress: None,
            preview_state: None,
            preview_key: None,
            preview_status: "No preview selected".to_owned(),
            picker,
            client: HttpClient::new(REQUEST_TIMEOUT_SECS),
            tx,
            rx,
            search_seq: 0,
            should_quit: false,
        }
    }

    fn sync_palette_if_changed(&mut self) -> bool {
        let fp = palette_fingerprint(&self.paths.palette_json);
        if fp != self.palette_fp {
            self.palette_fp = fp;
            self.palette = load_evoker_palette(&self.paths);
            self.palette_watch_until = None;
            return true;
        }
        false
    }

    fn watching_palette(&mut self) -> bool {
        if let Some(until) = self.palette_watch_until {
            if Instant::now() < until {
                return true;
            }
            self.palette_watch_until = None;
        }
        false
    }

    pub(super) fn current_item(&self) -> Option<&WallpaperItem> {
        self.items.get(self.selected)
    }

    fn refresh_collections(&mut self) {
        self.collections =
            collections::list_collections(&self.paths.collections_dir).unwrap_or_default();
    }

    fn trigger_search(&mut self) {
        if let Some(ref col_name) = self.active_collection.clone() {
            match collections::load_collection(&self.paths.collections_dir, col_name) {
                Ok(col) => {
                    self.items = col.items;
                    self.selected = 0;
                    self.busy = false;
                    self.status = format!("Collection '{col_name}': {} items", self.items.len());
                    self.request_preview_for_selected();
                }
                Err(e) => {
                    self.status = format!("Collection error: {e}");
                }
            }
            return;
        }
        self.search_seq = self.search_seq.wrapping_add(1);
        let seq = self.search_seq;
        let filter = self.filter.clone();
        let cfg = self.cfg.clone();
        let client = self.client.clone();
        let tx = self.tx.clone();
        self.busy = true;
        self.status = format!(
            "Searching {} for '{}'...",
            filter.provider.label(),
            if filter.query.is_empty() {
                "top"
            } else {
                &filter.query
            }
        );
        thread::spawn(move || {
            let outcome = search_wallpapers(&client, &filter, &cfg);
            let _ = tx.send(WorkerMsg::SearchDone { seq, outcome });
        });
    }

    fn request_preview_for_selected(&mut self) {
        let Some(item) = self.current_item().cloned() else {
            self.preview_state = None;
            self.preview_key = None;
            self.preview_status = "No results".to_owned();
            return;
        };
        let key = format!("{}:{}", item.provider, item.id);
        if self.preview_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.preview_key = Some(key.clone());
        self.preview_state = None;
        self.preview_status = "Loading preview...".to_owned();

        let tx = self.tx.clone();
        let client = self.client.clone();
        let thumbs_dir = self.paths.thumbs_dir.clone();
        let max_bytes = self.cfg.cache_max_bytes();
        thread::spawn(move || {
            let res = if let Some(ref local) = item.local_path {
                load_dynamic_image(&PathBuf::from(local))
            } else {
                let url = if !item.thumb_url.is_empty() {
                    &item.thumb_url
                } else {
                    &item.image_url
                };
                fetch_thumbnail_cached(&client, url, &thumbs_dir, max_bytes)
                    .and_then(|p| load_dynamic_image(&p))
            };
            let _ = tx.send(WorkerMsg::ThumbLoaded {
                item_key: key,
                image: res,
            });
        });
    }

    fn trigger_download(&mut self, apply_after: bool) {
        let Some(item) = self.current_item().cloned() else {
            self.status = "Nothing selected".to_owned();
            return;
        };
        let client = self.client.clone();
        let dest = self.paths.wallpaper_dir.clone();
        let tx = self.tx.clone();
        self.busy = true;
        self.status = format!("Downloading {}...", item.title);
        thread::spawn(move || {
            let result = download_wallpaper(&client, &item, &dest, None);
            let _ = tx.send(WorkerMsg::DownloadDone {
                result,
                apply_after,
            });
        });
    }

    fn trigger_pack_download(&mut self, pack_idx: usize) {
        let Some(pack) = CURATED_PACKS.get(pack_idx) else {
            return;
        };
        let client = self.client.clone();
        let cfg = self.cfg.clone();
        let dest = self.paths.wallpaper_dir.clone();
        let tx = self.tx.clone();
        self.busy = true;
        self.batch_progress = Some((0, pack.default_count));
        self.status = format!("Downloading pack '{}'...", pack.name);
        thread::spawn(move || {
            let tx_p = tx.clone();
            let res = download_curated_pack(&client, &cfg, pack, &dest, None, move |s| {
                let _ = tx_p.send(WorkerMsg::BatchProgress(s.clone()));
            });
            let _ = tx.send(WorkerMsg::BatchDone(res));
        });
    }

    fn trigger_collection_batch_download(&mut self, col_name: String) {
        let Ok(Collection { items, .. }) =
            collections::load_collection(&self.paths.collections_dir, &col_name)
        else {
            self.status = format!("Failed to load collection '{col_name}'");
            return;
        };
        let client = self.client.clone();
        let dest = self.paths.wallpaper_dir.clone();
        let tx = self.tx.clone();
        self.busy = true;
        self.batch_progress = Some((0, items.len()));
        self.status = format!("Downloading collection '{col_name}'...");
        thread::spawn(move || {
            let tx_p = tx.clone();
            let summary = download_batch(&client, &items, &dest, 3, move |s| {
                let _ = tx_p.send(WorkerMsg::BatchProgress(s.clone()));
            });
            let _ = tx.send(WorkerMsg::BatchDone(Ok(summary)));
        });
    }

    fn drain_messages(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            match msg {
                WorkerMsg::SearchDone { seq, outcome } => {
                    if seq != self.search_seq {
                        continue;
                    }
                    self.busy = false;
                    self.items = outcome.items;
                    self.selected = 0;
                    if outcome.warnings.is_empty() {
                        let shown_dir = collapse_home_tilde(
                            &self.paths.wallpaper_dir,
                            self.paths.home_dir.as_deref(),
                        );
                        self.status = format!(
                            "{} wallpapers (page {}) · Dir: {shown_dir}",
                            self.items.len(),
                            self.filter.page,
                        );
                    } else {
                        self.status = format!(
                            "{} wallpapers · Warn: {}",
                            self.items.len(),
                            outcome.warnings.join(" | ")
                        );
                    }
                    self.request_preview_for_selected();
                }
                WorkerMsg::ThumbLoaded { item_key, image } => {
                    if self.preview_key.as_deref() != Some(item_key.as_str()) {
                        continue;
                    }
                    match image {
                        Ok(img) => {
                            self.preview_state = Some(self.picker.new_resize_protocol(img));
                            self.preview_status.clear();
                        }
                        Err(e) => {
                            self.preview_status = format!("Preview unavailable: {e}");
                        }
                    }
                }
                WorkerMsg::DownloadDone {
                    result,
                    apply_after,
                } => {
                    self.busy = false;
                    match result {
                        Ok(outcome) => {
                            let p = outcome.path().to_path_buf();
                            let verb = match outcome {
                                DownloadOutcome::Downloaded(_) => "Saved",
                                DownloadOutcome::Skipped(_) => "Already exists",
                            };
                            if apply_after {
                                match apply_wallpaper_via_evoker(&p) {
                                    Ok(msg) => {
                                        self.status = format!("{verb} & applied: {msg}");
                                        if !self.sync_palette_if_changed() {
                                            // Evoker daemon extracts the new palette asynchronously.
                                            self.palette_watch_until =
                                                Some(Instant::now() + Duration::from_secs(4));
                                        }
                                    }
                                    Err(e) => {
                                        let shown =
                                            collapse_home_tilde(&p, self.paths.home_dir.as_deref());
                                        self.status =
                                            format!("{verb}: {shown} (apply skipped: {e})");
                                    }
                                }
                            } else {
                                let shown = collapse_home_tilde(&p, self.paths.home_dir.as_deref());
                                self.status = format!("{verb}: {shown}");
                            }
                        }
                        Err(e) => self.status = format!("Download failed: {e}"),
                    }
                }
                WorkerMsg::BatchProgress(s) => {
                    self.batch_progress = Some((s.done, s.total));
                    self.status = format!(
                        "Batch {}/{}: {} new, {} skipped, {} failed",
                        s.done, s.total, s.downloaded, s.skipped, s.failed
                    );
                }
                WorkerMsg::BatchDone(res) => {
                    self.busy = false;
                    self.batch_progress = None;
                    match res {
                        Ok(s) => {
                            self.status = format!(
                                "Batch done: {} downloaded, {} skipped, {} failed",
                                s.downloaded, s.skipped, s.failed
                            );
                        }
                        Err(e) => self.status = format!("Batch error: {e}"),
                    }
                }
            }
        }
        changed
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.modal {
            Modal::None => self.handle_main_key(key.code),
            Modal::Search => self.handle_search_key(key.code),
            Modal::Filters => self.handle_filters_key(key.code),
            Modal::Color => self.handle_color_key(key.code),
            Modal::Provider => self.handle_provider_key(key.code),
            Modal::PacksAndCollections => self.handle_packs_key(key.code),
            Modal::SaveToCollection => self.handle_save_col_key(key.code),
        }
    }

    fn handle_main_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => {
                if !self.items.is_empty() && self.selected + 1 < self.items.len() {
                    self.selected += 1;
                    self.request_preview_for_selected();
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.selected > 0 {
                    self.selected -= 1;
                    self.request_preview_for_selected();
                }
            }
            KeyCode::Char('/') => {
                self.search_input = self.filter.query.clone();
                self.modal = Modal::Search;
            }
            KeyCode::Char('f') => {
                self.modal_idx = 0;
                self.modal = Modal::Filters;
            }
            KeyCode::Char('c') => {
                self.modal_idx = 0;
                self.modal = Modal::Color;
            }
            KeyCode::Char('p') => {
                self.refresh_collections();
                self.modal_idx = 0;
                self.modal = Modal::Provider;
            }
            KeyCode::Char('b') => {
                self.refresh_collections();
                self.modal_idx = 0;
                self.modal = Modal::PacksAndCollections;
            }
            KeyCode::Char('a') => {
                if self.current_item().is_some() {
                    self.collection_input = self
                        .active_collection
                        .clone()
                        .unwrap_or_else(|| "favorites".to_owned());
                    self.modal = Modal::SaveToCollection;
                }
            }
            KeyCode::Char('d') => self.trigger_download(false),
            KeyCode::Enter => self.trigger_download(true),
            KeyCode::Char('n') | KeyCode::Right => {
                if self.active_collection.is_none() {
                    self.filter.page = self.filter.page.saturating_add(1);
                    self.trigger_search();
                }
            }
            KeyCode::Char('P') | KeyCode::Left => {
                if self.active_collection.is_none() && self.filter.page > 1 {
                    self.filter.page -= 1;
                    self.trigger_search();
                }
            }
            KeyCode::Char('r') => self.trigger_search(),
            _ => {}
        }
    }

    fn handle_search_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc => self.modal = Modal::None,
            KeyCode::Enter => {
                self.active_collection = None;
                self.filter.query = self.search_input.trim().to_owned();
                self.filter.page = 1;
                self.modal = Modal::None;
                self.trigger_search();
            }
            KeyCode::Backspace => {
                self.search_input.pop();
            }
            KeyCode::Char(ch) => self.search_input.push(ch),
            _ => {}
        }
    }

    fn handle_filters_key(&mut self, code: KeyCode) {
        let count = if self.cfg.allow_nsfw { 5 } else { 4 };
        match code {
            KeyCode::Esc | KeyCode::Char('f') => self.modal = Modal::None,
            KeyCode::Down | KeyCode::Char('j') => self.modal_idx = (self.modal_idx + 1) % count,
            KeyCode::Up | KeyCode::Char('k') => {
                self.modal_idx = (self.modal_idx + count - 1) % count;
            }
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right => {
                match self.modal_idx {
                    0 => self.filter.category = self.filter.category.next(),
                    1 => self.filter.resolution = self.filter.resolution.next(),
                    2 => self.filter.sort = self.filter.sort.next(),
                    3 if self.cfg.allow_nsfw => self.filter.purity = self.filter.purity.next(),
                    _ => {
                        self.filter.category = crate::model::Category::All;
                        self.filter.resolution = crate::model::ResolutionFilter::Any;
                        self.filter.sort = crate::model::SortOrder::Relevance;
                        self.filter.purity = Purity::Sfw;
                        self.filter.color_hex = None;
                        self.filter.match_evoker_palette = false;
                    }
                }
                self.filter.page = 1;
                self.trigger_search();
            }
            _ => {}
        }
    }

    fn handle_color_key(&mut self, code: KeyCode) {
        let len = CURATED_COLORS.len();
        match code {
            KeyCode::Esc | KeyCode::Char('c') => self.modal = Modal::None,
            KeyCode::Down | KeyCode::Char('j') => self.modal_idx = (self.modal_idx + 5) % len,
            KeyCode::Up | KeyCode::Char('k') => self.modal_idx = (self.modal_idx + len - 5) % len,
            KeyCode::Right | KeyCode::Char('l') => self.modal_idx = (self.modal_idx + 1) % len,
            KeyCode::Left | KeyCode::Char('h') => self.modal_idx = (self.modal_idx + len - 1) % len,
            KeyCode::Char('m') => {
                let accent = rgb_to_hex(self.palette.accent1);
                let matched = nearest_wallhaven_hex(&accent).unwrap_or(&accent).to_owned();
                self.filter.color_hex = Some(matched);
                self.filter.match_evoker_palette = true;
                self.active_collection = None;
                self.filter.page = 1;
                self.modal = Modal::None;
                self.trigger_search();
            }
            KeyCode::Char('x') => {
                self.filter.color_hex = None;
                self.filter.match_evoker_palette = false;
                self.filter.page = 1;
                self.modal = Modal::None;
                self.trigger_search();
            }
            KeyCode::Enter => {
                if let Some((hex, _)) = CURATED_COLORS.get(self.modal_idx) {
                    self.filter.color_hex = Some((*hex).to_owned());
                    self.filter.match_evoker_palette = false;
                    self.active_collection = None;
                    self.filter.page = 1;
                    self.modal = Modal::None;
                    self.trigger_search();
                }
            }
            _ => {}
        }
    }

    fn handle_provider_key(&mut self, code: KeyCode) {
        let choices = ProviderId::choices(self.cfg.allow_nsfw);
        let total = choices.len() + self.collections.len();
        match code {
            KeyCode::Esc | KeyCode::Char('p') => self.modal = Modal::None,
            KeyCode::Down | KeyCode::Char('j') if total > 0 => {
                self.modal_idx = (self.modal_idx + 1) % total;
            }
            KeyCode::Up | KeyCode::Char('k') if total > 0 => {
                self.modal_idx = (self.modal_idx + total - 1) % total;
            }
            KeyCode::Enter => {
                if let Some(&prov) = choices.get(self.modal_idx) {
                    self.active_collection = None;
                    self.filter.provider = prov;
                    self.filter.page = 1;
                } else if let Some(col) = self
                    .collections
                    .get(self.modal_idx.saturating_sub(choices.len()))
                {
                    self.active_collection = Some(col.clone());
                }
                self.modal = Modal::None;
                self.trigger_search();
            }
            _ => {}
        }
    }

    fn handle_packs_key(&mut self, code: KeyCode) {
        let total = if self.packs_tab_collections {
            self.collections.len()
        } else {
            CURATED_PACKS.len()
        };
        match code {
            KeyCode::Esc | KeyCode::Char('b') => self.modal = Modal::None,
            KeyCode::Tab | KeyCode::Left | KeyCode::Right => {
                self.packs_tab_collections = !self.packs_tab_collections;
                self.modal_idx = 0;
            }
            KeyCode::Down | KeyCode::Char('j') if total > 0 => {
                self.modal_idx = (self.modal_idx + 1) % total;
            }
            KeyCode::Up | KeyCode::Char('k') if total > 0 => {
                self.modal_idx = (self.modal_idx + total - 1) % total;
            }
            KeyCode::Enter => {
                self.modal = Modal::None;
                if self.packs_tab_collections {
                    if let Some(col) = self.collections.get(self.modal_idx).cloned() {
                        self.trigger_collection_batch_download(col);
                    }
                } else {
                    self.trigger_pack_download(self.modal_idx);
                }
            }
            KeyCode::Char('o') if self.packs_tab_collections => {
                if let Some(col) = self.collections.get(self.modal_idx).cloned() {
                    self.active_collection = Some(col);
                    self.modal = Modal::None;
                    self.trigger_search();
                }
            }
            _ => {}
        }
    }

    fn handle_save_col_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Esc => self.modal = Modal::None,
            KeyCode::Enter => {
                if let Some(item) = self.current_item().cloned() {
                    match collections::add_item(
                        &self.paths.collections_dir,
                        &self.collection_input,
                        item,
                    ) {
                        Ok(true) => {
                            self.status =
                                format!("Saved to collection '{}'", self.collection_input);
                            self.refresh_collections();
                        }
                        Ok(false) => {
                            self.status =
                                format!("Already in collection '{}'", self.collection_input);
                        }
                        Err(e) => self.status = format!("Collection error: {e}"),
                    }
                }
                self.modal = Modal::None;
            }
            KeyCode::Backspace => {
                self.collection_input.pop();
            }
            KeyCode::Char(ch) => self.collection_input.push(ch),
            _ => {}
        }
    }
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut TuiApp,
) -> Result<(), String> {
    let mut dirty = true;
    while !app.should_quit {
        if app.drain_messages() || app.sync_palette_if_changed() {
            dirty = true;
        }
        if dirty {
            terminal
                .draw(|f| render::draw(f, app))
                .map_err(|e| format!("draw error: {e}"))?;
            dirty = false;
        }
        let poll_ms = if app.busy {
            50
        } else if app.watching_palette() {
            120
        } else {
            250
        };
        if event::poll(Duration::from_millis(poll_ms)).map_err(|e| format!("event poll: {e}"))? {
            match event::read().map_err(|e| format!("event read: {e}"))? {
                Event::Key(key) => {
                    app.handle_key(key);
                    dirty = true;
                }
                Event::Resize(_, _) => {
                    dirty = true;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn load_dynamic_image(path: &PathBuf) -> Result<DynamicImage, String> {
    image::ImageReader::open(path)
        .map_err(|e| format!("open image: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("guess format: {e}"))?
        .decode()
        .map_err(|e| format!("decode: {e}"))
}
