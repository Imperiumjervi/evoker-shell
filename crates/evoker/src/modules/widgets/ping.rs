//! ICMP latency probe desktop TUI widget state, background worker, and sparkline renderer.

use super::*;

/// Single ICMP latency probe result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingSample {
    Ok(u32),
    Offline,
}

/// Clickable button inside `evoker:widget-ping`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PingHitTarget {
    ProbeNow,
}

/// State of `evoker:widget-ping`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PingWidgetState {
    pub host: String,
    pub interval_ms: u64,
    pub samples: VecDeque<PingSample>,
    pub in_flight: bool,
    pub hovered: Option<PingHitTarget>,
}

impl PingWidgetState {
    #[must_use]
    pub fn from_config(cfg: &WidgetsConfig) -> Self {
        Self {
            host: cfg.ping_host.clone(),
            interval_ms: cfg.ping_interval_ms,
            samples: VecDeque::with_capacity(MAX_PING_SAMPLES),
            in_flight: false,
            hovered: None,
        }
    }

    pub fn reconfigure(&mut self, cfg: &WidgetsConfig) {
        if self.host != cfg.ping_host {
            self.host.clone_from(&cfg.ping_host);
            self.samples.clear();
        }
        self.interval_ms = cfg.ping_interval_ms;
    }

    pub fn push_sample(&mut self, sample: PingSample) {
        if self.samples.len() >= MAX_PING_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.in_flight = false;
    }

    #[must_use]
    pub fn last_sample(&self) -> Option<PingSample> {
        self.samples.back().copied()
    }

    #[must_use]
    pub fn last_ms(&self) -> Option<u32> {
        match self.last_sample() {
            Some(PingSample::Ok(ms)) => Some(ms),
            _ => None,
        }
    }

    #[must_use]
    pub fn average_ms(&self) -> Option<u32> {
        let mut sum: u64 = 0;
        let mut count: u64 = 0;
        for sample in &self.samples {
            if let PingSample::Ok(ms) = sample {
                sum = sum.saturating_add(u64::from(*ms));
                count += 1;
            }
        }
        sum.saturating_add(count / 2)
            .checked_div(count)
            .and_then(|avg| u32::try_from(avg).ok())
    }

    pub fn set_hovered(&mut self, target: Option<PingHitTarget>) -> bool {
        if self.hovered == target {
            return false;
        }
        self.hovered = target;
        true
    }
}

/// Parses `ping -n -c 1 -W 1` stdout into a [`PingSample`].
#[must_use]
pub fn parse_ping_output(stdout: &str, success: bool) -> PingSample {
    if !success {
        return PingSample::Offline;
    }
    for token in stdout.split_whitespace() {
        let value_part = token
            .strip_prefix("time=")
            .or_else(|| token.strip_prefix("tiempo="));
        let Some(raw) = value_part else {
            continue;
        };
        let cleaned = raw.trim_end_matches("ms");
        if let Ok(ms_f) = cleaned.parse::<f64>()
            && ms_f.is_finite()
            && ms_f >= 0.0
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let rounded = ms_f.round() as u32;
            return PingSample::Ok(rounded);
        }
    }
    PingSample::Offline
}

/// Runs one background ICMP probe (`ping -n -c 1 -W 1 -- <host>`, no shell) without blocking Wayland.
pub fn spawn_ping_probe(host: String, tx: Sender<WidgetBgEvent>) {
    let _ = thread::Builder::new()
        .name("evoker-wping".to_owned())
        .spawn(move || {
            let output = Command::new("ping")
                .env("LC_ALL", "C")
                .args(["-n", "-c", "1", "-W", "1", "--", &host])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output();
            let sample = match output {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    parse_ping_output(&stdout, out.status.success())
                }
                Err(_) => PingSample::Offline,
            };
            let _ = tx.send(WidgetBgEvent::PingDone { sample });
        });
}

/// Renders `evoker:widget-ping` onto an opaque pixmap.
pub fn draw_ping_widget(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    palette: &Palette,
    scale: ScaleFactor,
    tui: &TuiConfig,
    state: &PingWidgetState,
) -> WidgetLayout<PingHitTarget> {
    let mut layout = WidgetLayout::default();
    let host_badge = truncate_chars(&state.host, 18);
    let (inner_x, inner_w, mut y, border_px) = paint_widget_chrome(
        pixmap,
        text,
        palette,
        scale,
        tui,
        "[ PING ]",
        Some(&host_badge),
        state.in_flight,
    );

    let row_h = scale.snap_px(ROW_H).max(1);
    let row_hu = u32::try_from(row_h).unwrap_or(1);

    let (curr_label, curr_color) = match state.last_sample() {
        Some(PingSample::Ok(ms)) => (format!("{ms} ms"), palette.accent2),
        Some(PingSample::Offline) => ("OFFLINE".to_owned(), palette.muted),
        None => ("-- ms".to_owned(), palette.muted),
    };
    let avg_label = match state.average_ms() {
        Some(avg) => format!("AVG {avg} ms"),
        None => "AVG --".to_owned(),
    };
    let headline = format!("{curr_label}   {avg_label}");
    let _ = draw_text_in_band(pixmap, text, inner_x, y, row_hu, &headline, curr_color);
    y = y.saturating_add(row_h).saturating_add(scale.snap_px(4.0));

    // Mini TUI bar history (up to 16 samples).
    let chart_h = scale.snap_px(42.0).max(16);
    let chart_hu = u32::try_from(chart_h).unwrap_or(16);
    let inner_wu = u32::try_from(inner_w).unwrap_or(1);
    fill_rect(pixmap, inner_x, y, inner_wu, chart_hu, palette.chip_bg);
    stroke_rect_border(
        pixmap,
        inner_x,
        y,
        inner_wu,
        chart_hu,
        border_px,
        palette.border,
    );

    let pad_in = i32::try_from(border_px).unwrap_or(1).saturating_add(3);
    let usable_w = inner_w.saturating_sub(pad_in.saturating_mul(2)).max(1);
    let usable_h = chart_h.saturating_sub(pad_in.saturating_mul(2)).max(1);
    let slots = i32::try_from(MAX_PING_SAMPLES).unwrap_or(16);
    let bar_gap = scale.snap_px(2.0).max(1);
    let bar_w = ((usable_w.saturating_sub(bar_gap.saturating_mul(slots - 1))) / slots).max(2);
    let bar_wu = u32::try_from(bar_w).unwrap_or(2);

    let max_ms = state
        .samples
        .iter()
        .filter_map(|s| match s {
            PingSample::Ok(ms) => Some(*ms),
            PingSample::Offline => None,
        })
        .max()
        .unwrap_or(50)
        .max(20);

    let start_slot = MAX_PING_SAMPLES.saturating_sub(state.samples.len());
    for (i, sample) in state.samples.iter().enumerate() {
        let slot = i32::try_from(start_slot + i).unwrap_or(0);
        let bx = inner_x
            .saturating_add(pad_in)
            .saturating_add(slot.saturating_mul(bar_w.saturating_add(bar_gap)));
        match sample {
            PingSample::Ok(ms) => {
                let bh = ((u64::from(*ms) * u64::try_from(usable_h).unwrap_or(1))
                    / u64::from(max_ms))
                .max(3);
                let bh_i32 = i32::try_from(bh).unwrap_or(3).min(usable_h);
                let by = y
                    .saturating_add(pad_in)
                    .saturating_add(usable_h.saturating_sub(bh_i32));
                fill_rect(
                    pixmap,
                    bx,
                    by,
                    bar_wu,
                    u32::try_from(bh_i32).unwrap_or(3),
                    palette.accent1,
                );
            }
            PingSample::Offline => {
                let by = y
                    .saturating_add(pad_in)
                    .saturating_add(usable_h.saturating_sub(3));
                fill_rect(pixmap, bx, by, bar_wu, 3, palette.muted);
            }
        }
    }
    y = y.saturating_add(chart_h).saturating_add(scale.snap_px(6.0));

    // Footer: interval + [SONDEAR] button.
    let btn_h = scale.snap_px(BUTTON_H).max(1);
    let interval_label = format!("{}s", state.interval_ms / 1000);
    let _ = draw_text_in_band(
        pixmap,
        text,
        inner_x,
        y,
        u32::try_from(btn_h).unwrap_or(1),
        &format!("INT {interval_label}"),
        palette.muted,
    );
    let probe_w = scale.snap_px(96.0).max(72);
    let px = inner_x.saturating_add(inner_w).saturating_sub(probe_w);
    draw_button(
        pixmap,
        text,
        palette,
        border_px,
        px,
        y,
        probe_w,
        btn_h,
        if state.in_flight { "..." } else { "SONDEAR" },
        state.hovered == Some(PingHitTarget::ProbeNow),
        state.in_flight,
    );
    layout.regions.push(WidgetHitRegion {
        x: px,
        y,
        w: u32::try_from(probe_w).unwrap_or(1),
        h: u32::try_from(btn_h).unwrap_or(1),
        target: PingHitTarget::ProbeNow,
    });

    layout
}

// ============================================================================
// 5. Now Playing Widget (`evoker:widget-now-playing`, reuses MPRIS state)
// ============================================================================
