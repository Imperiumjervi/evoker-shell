//! TOML parsing, validation, and atomic persistence for [`Config`].

use super::*;
use std::io::{Read as _, Write as _};
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum accepted `config.toml` file size (`1 MiB`) to prevent OOM on malformed/special files.
pub const MAX_CONFIG_FILE_BYTES: u64 = 1024 * 1024;

impl Config {
    /// Parses and validates a configuration from a TOML string.
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(input)?;
        config.validate()?;
        Ok(config)
    }

    /// Reads, parses, and validates a configuration file from disk with a strict size cap.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let file = fs::File::open(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut buf = Vec::new();
        file.take(MAX_CONFIG_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|source| ConfigError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        if (buf.len() as u64) > MAX_CONFIG_FILE_BYTES {
            return Err(ConfigError::Io {
                path: path.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("config file exceeds maximum size ({MAX_CONFIG_FILE_BYTES} bytes)"),
                ),
            });
        }
        let content = String::from_utf8(buf).map_err(|err| ConfigError::Io {
            path: path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, err),
        })?;
        Self::from_toml_str(&content)
    }

    /// Validates, serializes to pretty TOML, and atomically writes `self` to `path`.
    ///
    /// The written file has owner-only permissions (0600) because the
    /// configuration can contain secrets such as the AI `api_key`.
    /// Invalid configurations are rejected before touching the filesystem.
    pub fn save_atomic(&self, path: &Path) -> Result<(), ConfigError> {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        self.validate()?;
        let serialized = toml::to_string_pretty(self)?;

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|source| ConfigError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let base_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("config.toml");
        let tmp_name = format!(".{base_name}.{}.{seq}.tmp", std::process::id());
        let tmp_path = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => PathBuf::from(tmp_name),
        };

        let write_result = (|| -> std::io::Result<()> {
            let mut file = create_private_file(&tmp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.sync_all()
        })();

        if let Err(source) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io {
                path: tmp_path,
                source,
            });
        }

        if let Err(source) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(ConfigError::Io {
                path: path.to_path_buf(),
                source,
            });
        }

        Ok(())
    }

    /// Validates all Etapa 1 ranges and path/string invariants.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&self.general.font_size) {
            return Err(ConfigError::OutOfRange {
                field: "general.font_size",
                value: u64::from(self.general.font_size),
                min: u64::from(FONT_SIZE_MIN),
                max: u64::from(FONT_SIZE_MAX),
            });
        }

        if !(BAR_HEIGHT_MIN..=BAR_HEIGHT_MAX).contains(&self.bars.height) {
            return Err(ConfigError::OutOfRange {
                field: "bars.height",
                value: u64::from(self.bars.height),
                min: u64::from(BAR_HEIGHT_MIN),
                max: u64::from(BAR_HEIGHT_MAX),
            });
        }
        if self.bars.margin_x > BAR_MARGIN_X_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.margin_x",
                value: u64::from(self.bars.margin_x),
                min: 0,
                max: u64::from(BAR_MARGIN_X_MAX),
            });
        }
        if self.bars.margin_y > BAR_MARGIN_Y_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.margin_y",
                value: u64::from(self.bars.margin_y),
                min: 0,
                max: u64::from(BAR_MARGIN_Y_MAX),
            });
        }
        if self.bars.module_gap > BAR_MODULE_GAP_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.module_gap",
                value: u64::from(self.bars.module_gap),
                min: 0,
                max: u64::from(BAR_MODULE_GAP_MAX),
            });
        }
        if !(BAR_PADDING_X_MIN..=BAR_PADDING_X_MAX).contains(&self.bars.padding_x) {
            return Err(ConfigError::OutOfRange {
                field: "bars.padding_x",
                value: u64::from(self.bars.padding_x),
                min: u64::from(BAR_PADDING_X_MIN),
                max: u64::from(BAR_PADDING_X_MAX),
            });
        }
        if !(BAR_RAIL_WIDTH_MIN..=BAR_RAIL_WIDTH_MAX).contains(&self.bars.rail_width) {
            return Err(ConfigError::OutOfRange {
                field: "bars.rail_width",
                value: u64::from(self.bars.rail_width),
                min: u64::from(BAR_RAIL_WIDTH_MIN),
                max: u64::from(BAR_RAIL_WIDTH_MAX),
            });
        }
        if !(BAR_COMPACT_WIDTH_PCT_MIN..=BAR_COMPACT_WIDTH_PCT_MAX)
            .contains(&self.bars.compact_width_pct)
        {
            return Err(ConfigError::OutOfRange {
                field: "bars.compact_width_pct",
                value: u64::from(self.bars.compact_width_pct),
                min: u64::from(BAR_COMPACT_WIDTH_PCT_MIN),
                max: u64::from(BAR_COMPACT_WIDTH_PCT_MAX),
            });
        }
        if !(BAR_BORDER_WIDTH_MIN..=BAR_BORDER_WIDTH_MAX).contains(&self.bars.border_width) {
            return Err(ConfigError::OutOfRange {
                field: "bars.border_width",
                value: u64::from(self.bars.border_width),
                min: u64::from(BAR_BORDER_WIDTH_MIN),
                max: u64::from(BAR_BORDER_WIDTH_MAX),
            });
        }
        if self.bars.top.len() > BAR_MODULES_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.top",
                value: u64::try_from(self.bars.top.len()).unwrap_or(u64::MAX),
                min: 0,
                max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
            });
        }
        if self.bars.bottom.len() > BAR_MODULES_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.bottom",
                value: u64::try_from(self.bars.bottom.len()).unwrap_or(u64::MAX),
                min: 0,
                max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
            });
        }
        for (field, total) in [
            ("bars.top_zones", self.bars.top_zones.total_len()),
            ("bars.bottom_zones", self.bars.bottom_zones.total_len()),
            ("bars.rail_zones", self.bars.rail_zones.total_len()),
        ] {
            if total > BAR_MODULES_MAX {
                return Err(ConfigError::OutOfRange {
                    field,
                    value: u64::try_from(total).unwrap_or(u64::MAX),
                    min: 0,
                    max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
                });
            }
        }
        if self.bars.pinned_apps.len() > BAR_PINNED_APPS_MAX {
            return Err(ConfigError::OutOfRange {
                field: "bars.pinned_apps",
                value: u64::try_from(self.bars.pinned_apps.len()).unwrap_or(u64::MAX),
                min: 0,
                max: u64::try_from(BAR_PINNED_APPS_MAX).unwrap_or(u64::MAX),
            });
        }
        for app in &self.bars.pinned_apps {
            validate_non_empty_field("bars.pinned_apps", app)?;
        }
        validate_custom_bar_modules(&self.bars.custom_modules)?;
        for preset in self.bars.layout_presets.values() {
            validate_bar_preset_ranges(preset)?;
        }
        validate_bar_tui_fields(
            self.bars.meter_length_ch,
            &self.bars.launcher_label,
            self.bars.vertical_padding_px,
            self.bars.edge_gap_px,
            false,
        )?;

        if !(METRICS_INTERVAL_MIN_MS..=METRICS_INTERVAL_MAX_MS)
            .contains(&self.modules.metrics_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "modules.metrics_interval_ms",
                value: self.modules.metrics_interval_ms,
                min: METRICS_INTERVAL_MIN_MS,
                max: METRICS_INTERVAL_MAX_MS,
            });
        }

        if !(CLIPBOARD_MAX_ENTRIES_MIN..=CLIPBOARD_MAX_ENTRIES_MAX)
            .contains(&self.clipboard.max_entries)
        {
            return Err(ConfigError::OutOfRange {
                field: "clipboard.max_entries",
                value: u64::try_from(self.clipboard.max_entries).unwrap_or(u64::MAX),
                min: u64::try_from(CLIPBOARD_MAX_ENTRIES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(CLIPBOARD_MAX_ENTRIES_MAX).unwrap_or(u64::MAX),
            });
        }

        if !(CLIPBOARD_MAX_ENTRY_BYTES_MIN..=CLIPBOARD_MAX_ENTRY_BYTES_MAX)
            .contains(&self.clipboard.max_entry_bytes)
        {
            return Err(ConfigError::OutOfRange {
                field: "clipboard.max_entry_bytes",
                value: u64::try_from(self.clipboard.max_entry_bytes).unwrap_or(u64::MAX),
                min: u64::try_from(CLIPBOARD_MAX_ENTRY_BYTES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(CLIPBOARD_MAX_ENTRY_BYTES_MAX).unwrap_or(u64::MAX),
            });
        }

        validate_non_empty_field("general.font_primary", &self.general.font_primary)?;
        validate_non_empty_field("general.terminal", &self.general.terminal)?;
        if self.general.terminal.chars().any(char::is_control)
            || self.general.terminal.contains('"')
            || self.general.terminal.contains('\\')
            || self.general.terminal.contains('{')
            || self.general.terminal.contains('}')
            || self.general.terminal.contains(';')
            || self.general.terminal.contains("//")
            || self.general.terminal.contains("/*")
        {
            return Err(ConfigError::InvalidField {
                field: "general.terminal",
                reason: "contains forbidden KDL or control characters",
            });
        }
        validate_non_empty_field("wallpaper.dir", &self.wallpaper.dir)?;
        validate_tilde_syntax("general.font_primary", &self.general.font_primary)?;
        validate_tilde_syntax("wallpaper.dir", &self.wallpaper.dir)?;

        if !(LIVE_FPS_MIN..=LIVE_FPS_MAX).contains(&self.wallpaper.live_fps) {
            return Err(ConfigError::OutOfRange {
                field: "wallpaper.live_fps",
                value: u64::from(self.wallpaper.live_fps),
                min: u64::from(LIVE_FPS_MIN),
                max: u64::from(LIVE_FPS_MAX),
            });
        }
        if !(LIVE_SCALE_PCT_MIN..=LIVE_SCALE_PCT_MAX).contains(&self.wallpaper.live_scale_pct) {
            return Err(ConfigError::OutOfRange {
                field: "wallpaper.live_scale_pct",
                value: u64::from(self.wallpaper.live_scale_pct),
                min: u64::from(LIVE_SCALE_PCT_MIN),
                max: u64::from(LIVE_SCALE_PCT_MAX),
            });
        }

        if !self.wallpaper.current.is_empty() {
            if self.wallpaper.current.contains('\0') {
                return Err(ConfigError::InvalidField {
                    field: "wallpaper.current",
                    reason: "must not contain NUL bytes",
                });
            }
            validate_tilde_syntax("wallpaper.current", &self.wallpaper.current)?;
        }

        // Etapa 3 sections validation
        if !self.weather.latitude.is_finite() || !(-90.0..=90.0).contains(&self.weather.latitude) {
            return Err(ConfigError::InvalidField {
                field: "weather.latitude",
                reason: "must be finite and within -90.0..=90.0",
            });
        }
        if !self.weather.longitude.is_finite()
            || !(-180.0..=180.0).contains(&self.weather.longitude)
        {
            return Err(ConfigError::InvalidField {
                field: "weather.longitude",
                reason: "must be finite and within -180.0..=180.0",
            });
        }
        if !(WEATHER_CACHE_TTL_MIN..=WEATHER_CACHE_TTL_MAX).contains(&self.weather.cache_ttl_min) {
            return Err(ConfigError::OutOfRange {
                field: "weather.cache_ttl_min",
                value: u64::from(self.weather.cache_ttl_min),
                min: u64::from(WEATHER_CACHE_TTL_MIN),
                max: u64::from(WEATHER_CACHE_TTL_MAX),
            });
        }

        if !(MEDIA_COVER_MAX_PX_MIN..=MEDIA_COVER_MAX_PX_MAX).contains(&self.media.cover_max_px) {
            return Err(ConfigError::OutOfRange {
                field: "media.cover_max_px",
                value: u64::from(self.media.cover_max_px),
                min: u64::from(MEDIA_COVER_MAX_PX_MIN),
                max: u64::from(MEDIA_COVER_MAX_PX_MAX),
            });
        }
        if !(VISUALIZER_BARS_MIN..=VISUALIZER_BARS_MAX).contains(&self.media.visualizer_bars) {
            return Err(ConfigError::OutOfRange {
                field: "media.visualizer_bars",
                value: u64::from(self.media.visualizer_bars),
                min: u64::from(VISUALIZER_BARS_MIN),
                max: u64::from(VISUALIZER_BARS_MAX),
            });
        }
        if !(VISUALIZER_FPS_MIN..=VISUALIZER_FPS_MAX).contains(&self.media.visualizer_fps) {
            return Err(ConfigError::OutOfRange {
                field: "media.visualizer_fps",
                value: u64::from(self.media.visualizer_fps),
                min: u64::from(VISUALIZER_FPS_MIN),
                max: u64::from(VISUALIZER_FPS_MAX),
            });
        }
        for player in &self.media.player_priority {
            validate_non_empty_field("media.player_priority", player)?;
        }

        if !(LYRICS_CACHE_MAX_ENTRIES_MIN..=LYRICS_CACHE_MAX_ENTRIES_MAX)
            .contains(&self.lyrics.cache_max_entries)
        {
            return Err(ConfigError::OutOfRange {
                field: "lyrics.cache_max_entries",
                value: u64::try_from(self.lyrics.cache_max_entries).unwrap_or(u64::MAX),
                min: u64::try_from(LYRICS_CACHE_MAX_ENTRIES_MIN).unwrap_or(u64::MAX),
                max: u64::try_from(LYRICS_CACHE_MAX_ENTRIES_MAX).unwrap_or(u64::MAX),
            });
        }
        for dir in &self.lyrics.local_dirs {
            validate_non_empty_field("lyrics.local_dirs", dir)?;
            validate_tilde_syntax("lyrics.local_dirs", dir)?;
        }

        validate_non_empty_field("capture.rec_dir", &self.capture.rec_dir)?;
        validate_tilde_syntax("capture.rec_dir", &self.capture.rec_dir)?;
        for arg in &self.capture.rec_args {
            if arg.contains('\0') {
                return Err(ConfigError::InvalidField {
                    field: "capture.rec_args",
                    reason: "must not contain NUL bytes",
                });
            }
        }

        if !(POPUPS_METRICS_INTERVAL_MIN_MS..=POPUPS_METRICS_INTERVAL_MAX_MS)
            .contains(&self.popups.metrics_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "popups.metrics_interval_ms",
                value: self.popups.metrics_interval_ms,
                min: POPUPS_METRICS_INTERVAL_MIN_MS,
                max: POPUPS_METRICS_INTERVAL_MAX_MS,
            });
        }

        // Etapa 4A `[widgets]` validation
        if !(WIDGET_POMODORO_WORK_MIN..=WIDGET_POMODORO_WORK_MAX)
            .contains(&self.widgets.pomodoro_work_mins)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_work_mins",
                value: u64::from(self.widgets.pomodoro_work_mins),
                min: u64::from(WIDGET_POMODORO_WORK_MIN),
                max: u64::from(WIDGET_POMODORO_WORK_MAX),
            });
        }
        if !(WIDGET_POMODORO_BREAK_MIN..=WIDGET_POMODORO_BREAK_MAX)
            .contains(&self.widgets.pomodoro_break_mins)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.pomodoro_break_mins",
                value: u64::from(self.widgets.pomodoro_break_mins),
                min: u64::from(WIDGET_POMODORO_BREAK_MIN),
                max: u64::from(WIDGET_POMODORO_BREAK_MAX),
            });
        }
        validate_non_empty_field("widgets.ping_host", &self.widgets.ping_host)?;
        if self
            .widgets
            .ping_host
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                reason: "must not contain whitespace or control characters",
            });
        }
        if self.widgets.ping_host.starts_with('-') {
            return Err(ConfigError::InvalidField {
                field: "widgets.ping_host",
                reason: "must not start with `-`",
            });
        }
        if !(WIDGET_PING_INTERVAL_MIN_MS..=WIDGET_PING_INTERVAL_MAX_MS)
            .contains(&self.widgets.ping_interval_ms)
        {
            return Err(ConfigError::OutOfRange {
                field: "widgets.ping_interval_ms",
                value: self.widgets.ping_interval_ms,
                min: WIDGET_PING_INTERVAL_MIN_MS,
                max: WIDGET_PING_INTERVAL_MAX_MS,
            });
        }
        if self.widgets.margin_x < WIDGET_MARGIN_MIN_PX {
            return Err(ConfigError::InvalidField {
                field: "widgets.margin_x",
                reason: "must be >= 0",
            });
        }
        if self.widgets.margin_x > WIDGET_MARGIN_MAX_PX {
            return Err(ConfigError::OutOfRange {
                field: "widgets.margin_x",
                value: u64::try_from(self.widgets.margin_x).unwrap_or(u64::MAX),
                min: u64::try_from(WIDGET_MARGIN_MIN_PX).unwrap_or(0),
                max: u64::try_from(WIDGET_MARGIN_MAX_PX).unwrap_or(u64::MAX),
            });
        }
        if self.widgets.margin_y < WIDGET_MARGIN_MIN_PX {
            return Err(ConfigError::InvalidField {
                field: "widgets.margin_y",
                reason: "must be >= 0",
            });
        }
        if self.widgets.margin_y > WIDGET_MARGIN_MAX_PX {
            return Err(ConfigError::OutOfRange {
                field: "widgets.margin_y",
                value: u64::try_from(self.widgets.margin_y).unwrap_or(u64::MAX),
                min: u64::try_from(WIDGET_MARGIN_MIN_PX).unwrap_or(0),
                max: u64::try_from(WIDGET_MARGIN_MAX_PX).unwrap_or(u64::MAX),
            });
        }

        // `[idle]` timeouts (`0` disables each rule; upper bound `IDLE_TIMEOUT_MAX_SECS`).
        for (field, value) in [
            ("idle.lock_timeout_secs", self.idle.lock_timeout_secs),
            ("idle.dpms_timeout_secs", self.idle.dpms_timeout_secs),
            ("idle.suspend_timeout_secs", self.idle.suspend_timeout_secs),
        ] {
            if value > IDLE_TIMEOUT_MAX_SECS {
                return Err(ConfigError::OutOfRange {
                    field,
                    value: u64::from(value),
                    min: 0,
                    max: u64::from(IDLE_TIMEOUT_MAX_SECS),
                });
            }
        }

        if !(NIGHT_LIGHT_TEMP_MIN_K..=NIGHT_LIGHT_TEMP_MAX_K)
            .contains(&self.night_light.temperature)
        {
            return Err(ConfigError::OutOfRange {
                field: "night_light.temperature",
                value: u64::from(self.night_light.temperature),
                min: u64::from(NIGHT_LIGHT_TEMP_MIN_K),
                max: u64::from(NIGHT_LIGHT_TEMP_MAX_K),
            });
        }

        for (field, value) in [
            ("effects.bars_opacity", self.effects.bars_opacity),
            ("effects.popups_opacity", self.effects.popups_opacity),
            ("effects.widgets_opacity", self.effects.widgets_opacity),
        ] {
            if !(EFFECTS_OPACITY_MIN_PCT..=EFFECTS_OPACITY_MAX_PCT).contains(&value) {
                return Err(ConfigError::OutOfRange {
                    field,
                    value: u64::from(value),
                    min: u64::from(EFFECTS_OPACITY_MIN_PCT),
                    max: u64::from(EFFECTS_OPACITY_MAX_PCT),
                });
            }
        }
        if self.effects.blur_noise_pct > EFFECTS_BLUR_NOISE_MAX_PCT {
            return Err(ConfigError::OutOfRange {
                field: "effects.blur_noise_pct",
                value: u64::from(self.effects.blur_noise_pct),
                min: u64::from(EFFECTS_BLUR_NOISE_MIN_PCT),
                max: u64::from(EFFECTS_BLUR_NOISE_MAX_PCT),
            });
        }
        if !(EFFECTS_BLUR_SATURATION_MIN_PCT..=EFFECTS_BLUR_SATURATION_MAX_PCT)
            .contains(&self.effects.blur_saturation_pct)
        {
            return Err(ConfigError::OutOfRange {
                field: "effects.blur_saturation_pct",
                value: u64::from(self.effects.blur_saturation_pct),
                min: u64::from(EFFECTS_BLUR_SATURATION_MIN_PCT),
                max: u64::from(EFFECTS_BLUR_SATURATION_MAX_PCT),
            });
        }

        self.greeter.validate()?;
        self.tui.validate()?;
        self.system.validate()?;
        self.ai.validate()?;

        Ok(())
    }
}

fn validate_bar_preset_ranges(preset: &BarStylePreset) -> Result<(), ConfigError> {
    if !(BAR_HEIGHT_MIN..=BAR_HEIGHT_MAX).contains(&preset.height) {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.height",
            value: u64::from(preset.height),
            min: u64::from(BAR_HEIGHT_MIN),
            max: u64::from(BAR_HEIGHT_MAX),
        });
    }
    if preset.margin_x > BAR_MARGIN_X_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.margin_x",
            value: u64::from(preset.margin_x),
            min: 0,
            max: u64::from(BAR_MARGIN_X_MAX),
        });
    }
    if preset.margin_y > BAR_MARGIN_Y_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.margin_y",
            value: u64::from(preset.margin_y),
            min: 0,
            max: u64::from(BAR_MARGIN_Y_MAX),
        });
    }
    if preset.module_gap > BAR_MODULE_GAP_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.module_gap",
            value: u64::from(preset.module_gap),
            min: 0,
            max: u64::from(BAR_MODULE_GAP_MAX),
        });
    }
    if !(BAR_PADDING_X_MIN..=BAR_PADDING_X_MAX).contains(&preset.padding_x) {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.padding_x",
            value: u64::from(preset.padding_x),
            min: u64::from(BAR_PADDING_X_MIN),
            max: u64::from(BAR_PADDING_X_MAX),
        });
    }
    if !(BAR_RAIL_WIDTH_MIN..=BAR_RAIL_WIDTH_MAX).contains(&preset.rail_width) {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.rail_width",
            value: u64::from(preset.rail_width),
            min: u64::from(BAR_RAIL_WIDTH_MIN),
            max: u64::from(BAR_RAIL_WIDTH_MAX),
        });
    }
    if !(BAR_COMPACT_WIDTH_PCT_MIN..=BAR_COMPACT_WIDTH_PCT_MAX).contains(&preset.compact_width_pct)
    {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.compact_width_pct",
            value: u64::from(preset.compact_width_pct),
            min: u64::from(BAR_COMPACT_WIDTH_PCT_MIN),
            max: u64::from(BAR_COMPACT_WIDTH_PCT_MAX),
        });
    }
    if !(BAR_BORDER_WIDTH_MIN..=BAR_BORDER_WIDTH_MAX).contains(&preset.border_width) {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.border_width",
            value: u64::from(preset.border_width),
            min: u64::from(BAR_BORDER_WIDTH_MIN),
            max: u64::from(BAR_BORDER_WIDTH_MAX),
        });
    }
    if preset.top.len() > BAR_MODULES_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.top",
            value: u64::try_from(preset.top.len()).unwrap_or(u64::MAX),
            min: 0,
            max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
        });
    }
    if preset.bottom.len() > BAR_MODULES_MAX {
        return Err(ConfigError::OutOfRange {
            field: "bars.layout_presets.bottom",
            value: u64::try_from(preset.bottom.len()).unwrap_or(u64::MAX),
            min: 0,
            max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
        });
    }
    for (field, total) in [
        (
            "bars.layout_presets.top_zones",
            preset.top_zones.total_len(),
        ),
        (
            "bars.layout_presets.bottom_zones",
            preset.bottom_zones.total_len(),
        ),
        (
            "bars.layout_presets.rail_zones",
            preset.rail_zones.total_len(),
        ),
    ] {
        if total > BAR_MODULES_MAX {
            return Err(ConfigError::OutOfRange {
                field,
                value: u64::try_from(total).unwrap_or(u64::MAX),
                min: 0,
                max: u64::try_from(BAR_MODULES_MAX).unwrap_or(u64::MAX),
            });
        }
    }
    validate_bar_tui_fields(
        preset.meter_length_ch,
        &preset.launcher_label,
        preset.vertical_padding_px,
        preset.edge_gap_px,
        true,
    )?;
    Ok(())
}

fn validate_non_empty_field(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.trim().is_empty() {
        return Err(ConfigError::InvalidField {
            field,
            reason: "must not be empty",
        });
    }
    if value.contains('\0') {
        return Err(ConfigError::InvalidField {
            field,
            reason: "must not contain NUL bytes",
        });
    }
    Ok(())
}

/// Creates `path` for writing with owner-only permissions on Unix (0600).
///
/// `Config::save_atomic` stores secrets such as the AI `api_key`, so the file
/// must not be readable by other local users. `fs::write()` would create it
/// with mode 0666 masked only by the process umask (typically 0644).
pub(crate) fn create_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::fs::OpenOptions;

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600) // owner read/write only (still masked by umask)
            .open(path)
    }

    #[cfg(not(unix))]
    {
        OpenOptions::new().write(true).create_new(true).open(path)
    }
}

#[cfg(all(test, unix))]
mod permission_tests {
    use super::*;

    #[test]
    fn private_file_is_created_with_0600() {
        use std::os::unix::fs::MetadataExt;

        let dir = std::env::temp_dir().join(format!("evoker-perms-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        let mut file = create_private_file(&path).unwrap();
        file.write_all(b"api_key = \"sk-test\"").unwrap();
        drop(file);

        let mode = fs::metadata(&path).unwrap().mode() & 0o777;
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(mode, 0o600);
    }

    #[test]
    fn from_file_rejects_oversized_config() {
        let dir = std::env::temp_dir().join(format!("evoker-oversized-cfg-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("huge.toml");
        let huge = vec![b'#'; (MAX_CONFIG_FILE_BYTES as usize) + 64];
        fs::write(&path, huge).unwrap();
        let res = Config::from_file(&path);
        let _ = fs::remove_dir_all(&dir);
        assert!(res.is_err());
    }
}

fn validate_tilde_syntax(field: &'static str, value: &str) -> Result<(), ConfigError> {
    if value.starts_with('~') && value != "~" && !value.starts_with("~/") {
        return Err(ConfigError::InvalidField {
            field,
            reason: "only `~` and `~/...` tilde syntax is supported",
        });
    }
    if value.starts_with("~//") {
        return Err(ConfigError::InvalidField {
            field,
            reason: "tilde path must not start with `~//`",
        });
    }
    Ok(())
}
