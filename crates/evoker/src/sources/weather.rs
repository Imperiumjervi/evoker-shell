//! Open-Meteo weather client logic, WMO code mapping, unit conversion, and disk-cache state.
//!
//! Strictly on-demand: `0` HTTP requests while `evoker:calendar` is closed. Requests are triggered
//! only when opening `evoker:calendar` (if cache is missing/expired) or on explicit
//! `evoker ctl weather refresh` / popup refresh.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use evoker_core::config::{TemperatureUnits, WeatherConfig};
use serde::Deserialize;

use crate::sources::cache::HttpCache;
use crate::sources::http::{HttpError, HttpResponse};

const OPEN_METEO_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

/// Parsed Open-Meteo weather snapshot normalized in degrees Celsius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherReading {
    pub current_c: f64,
    pub min_c: Option<f64>,
    pub max_c: Option<f64>,
    pub wmo_code: u16,
}

/// Cached weather reading paired with its fetch timestamp (Unix seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedWeather {
    pub reading: WeatherReading,
    pub fetched_at_secs: u64,
}

/// High-level UI status of the weather widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeatherStatus {
    /// `[weather].enabled == false`.
    Disabled,
    /// Configured coordinates are `(0.0, 0.0)` (unset).
    NoLocation,
    /// Enabled with valid coordinates, no cached reading yet.
    Idle,
    /// Request currently in flight.
    Loading,
    /// Fresh cached reading available.
    Ready,
    /// Last HTTP attempt failed; cached reading (if any) is shown with its age.
    Offline,
    /// Last HTTP response was malformed JSON.
    ParseError,
}

/// Decision produced when `evoker:calendar` opens or `weather refresh` is invoked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeatherFetchPlan {
    /// No network request needed (disabled, unset location, or fresh cache hit).
    NoRequest,
    /// Submit an HTTPS GET request for `url` and store under `cache_key`.
    Fetch { url: String, cache_key: String },
}

#[derive(Debug, Deserialize)]
struct OpenMeteoResponse {
    current: Option<OpenMeteoCurrent>,
    daily: Option<OpenMeteoDaily>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoCurrent {
    temperature_2m: Option<f64>,
    weather_code: Option<u16>,
}

#[derive(Debug, Deserialize)]
struct OpenMeteoDaily {
    temperature_2m_min: Option<Vec<Option<f64>>>,
    temperature_2m_max: Option<Vec<Option<f64>>>,
}

/// Returns `true` when coordinates are unset (`0.0, 0.0`) or non-finite.
#[must_use]
pub fn is_unset_location(latitude: f64, longitude: f64) -> bool {
    !latitude.is_finite() || !longitude.is_finite() || (latitude == 0.0 && longitude == 0.0)
}

/// Builds the Open-Meteo HTTPS forecast URL for `(latitude, longitude)` (always in Celsius so
/// switching display units works on cached payloads without re-fetching).
#[must_use]
pub fn build_open_meteo_url(latitude: f64, longitude: f64) -> String {
    format!(
        "{OPEN_METEO_ENDPOINT}?latitude={latitude:.4}&longitude={longitude:.4}&current=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto"
    )
}

/// Converts degrees Celsius to degrees Fahrenheit.
#[must_use]
pub fn celsius_to_fahrenheit(temp_c: f64) -> f64 {
    temp_c * 9.0 / 5.0 + 32.0
}

/// Converts a Celsius temperature to the configured [`TemperatureUnits`].
#[must_use]
pub fn convert_temperature(temp_c: f64, units: TemperatureUnits) -> f64 {
    match units {
        TemperatureUnits::Celsius => temp_c,
        TemperatureUnits::Fahrenheit => celsius_to_fahrenheit(temp_c),
    }
}

/// Unit suffix (`"°C"` or `"°F"`).
#[must_use]
pub const fn unit_symbol(units: TemperatureUnits) -> &'static str {
    match units {
        TemperatureUnits::Celsius => "°C",
        TemperatureUnits::Fahrenheit => "°F",
    }
}

/// Formats a Celsius value into a rounded integer temperature string (e.g. `"21°C"` or `"70°F"`).
#[must_use]
pub fn format_temperature(temp_c: f64, units: TemperatureUnits) -> String {
    let val = convert_temperature(temp_c, units).round();
    #[allow(clippy::cast_possible_truncation)]
    let rounded = val as i64;
    format!("{rounded}{}", unit_symbol(units))
}

/// Maps an Open-Meteo WMO code to a very compact Spanish bar tag (e.g. `DESP`, `NUB`, `LLUV`).
#[must_use]
pub const fn wmo_short_es(code: u16) -> &'static str {
    match code {
        0 | 1 => "DESP",
        2 => "P.NUB",
        3 => "NUB",
        45 | 48 => "NIEB",
        51 | 53 | 55 | 56 | 57 => "LLOV",
        61 | 63 | 65 | 66 | 67 => "LLUV",
        71 | 73 | 75 | 77 | 85 | 86 => "NIEV",
        80..=82 => "CHUB",
        95 | 96 | 99 => "TORM",
        _ => "",
    }
}

/// Maps an Open-Meteo WMO weather interpretation code to a short uppercase Spanish label.
#[must_use]
pub const fn wmo_label_es(code: u16) -> &'static str {
    match code {
        0 => "DESPEJADO",
        1 => "MAYOR. DESP",
        2 => "PARC. NUB",
        3 => "NUBLADO",
        45 | 48 => "NIEBLA",
        51 | 53 | 55 => "LLOVIZNA",
        56 | 57 => "LLOV. HELADA",
        61 | 63 | 65 => "LLUVIA",
        66 | 67 => "LLUV. HELADA",
        71 | 73 | 75 | 77 => "NIEVE",
        80..=82 => "CHUBASCOS",
        85 | 86 => "NEVADA",
        95 => "TORMENTA",
        96 | 99 => "TORM. GRANIZO",
        _ => "DESCONOCIDO",
    }
}

/// Formats elapsed cache age in short Spanish (`hace <1 min`, `hace 12 min`, `hace 2 h`).
#[must_use]
pub fn format_cache_age(fetched_at_secs: u64, now_secs: u64) -> String {
    let elapsed = now_secs.saturating_sub(fetched_at_secs);
    if elapsed < 60 {
        "hace <1 min".to_owned()
    } else if elapsed < 3600 {
        format!("hace {} min", elapsed / 60)
    } else {
        format!("hace {} h", elapsed / 3600)
    }
}

/// Parses an Open-Meteo JSON response body without panicking on missing or malformed fields.
#[must_use]
pub fn parse_open_meteo_json(body: &[u8]) -> Option<WeatherReading> {
    let parsed: OpenMeteoResponse = serde_json::from_slice(body).ok()?;
    let current = parsed.current?;
    let current_c = current.temperature_2m.filter(|v| v.is_finite())?;
    let wmo_code = current.weather_code?;

    let min_c = parsed
        .daily
        .as_ref()
        .and_then(|d| d.temperature_2m_min.as_ref())
        .and_then(|vals| vals.first().copied().flatten())
        .filter(|v| v.is_finite());
    let max_c = parsed
        .daily
        .as_ref()
        .and_then(|d| d.temperature_2m_max.as_ref())
        .and_then(|vals| vals.first().copied().flatten())
        .filter(|v| v.is_finite());

    Some(WeatherReading {
        current_c,
        min_c,
        max_c,
        wmo_code,
    })
}

/// Persistent in-memory weather state for `bar-top` and `evoker:calendar`.
#[derive(Debug, Clone)]
pub struct WeatherState {
    status: WeatherStatus,
    cached: Option<CachedWeather>,
    cached_key: Option<String>,
    pending_request_id: Option<u64>,
    pending_cache_key: Option<String>,
}

impl Default for WeatherState {
    fn default() -> Self {
        Self {
            status: WeatherStatus::Idle,
            cached: None,
            cached_key: None,
            pending_request_id: None,
            pending_cache_key: None,
        }
    }
}

impl WeatherState {
    /// Current weather status.
    #[must_use]
    pub fn status(&self) -> &WeatherStatus {
        &self.status
    }

    /// Synchronizes disabled/no-location state after config load or reload and hydrates from disk
    /// cache if a fresh entry already exists (`0` HTTP requests).
    pub fn sync_config(&mut self, cfg: &WeatherConfig, cache: &HttpCache) {
        self.sync_config_at(cfg, cache, SystemTime::now());
    }

    /// Deterministic variant of [`Self::sync_config`] for tests.
    pub fn sync_config_at(&mut self, cfg: &WeatherConfig, cache: &HttpCache, now: SystemTime) {
        if !cfg.enabled {
            self.status = WeatherStatus::Disabled;
            self.pending_request_id = None;
            self.pending_cache_key = None;
            return;
        }
        if is_unset_location(cfg.latitude, cfg.longitude) {
            self.status = WeatherStatus::NoLocation;
            self.cached = None;
            self.cached_key = None;
            self.pending_request_id = None;
            self.pending_cache_key = None;
            return;
        }

        let key = build_open_meteo_url(cfg.latitude, cfg.longitude);
        if self.cached_key.as_deref() != Some(key.as_str()) {
            self.cached = None;
            self.cached_key = None;
        }

        if self.cached.is_none()
            && let Ok(Some(bytes)) = cache.get_at(&key, now)
            && let Some(reading) = parse_open_meteo_json(&bytes)
        {
            self.cached = Some(CachedWeather {
                reading,
                fetched_at_secs: system_time_to_secs(now),
            });
            self.cached_key = Some(key);
            self.status = WeatherStatus::Ready;
            return;
        }

        self.status = if self.cached.is_some() {
            WeatherStatus::Ready
        } else {
            WeatherStatus::Idle
        };
    }

    /// Plans whether opening `evoker:calendar` or running `weather refresh` should hit Open-Meteo.
    ///
    /// Returns [`WeatherFetchPlan::NoRequest`] when disabled, unset location, or a fresh cached
    /// entry exists (unless `force` is `true`).
    pub fn plan_fetch(
        &mut self,
        cfg: &WeatherConfig,
        cache: &HttpCache,
        force: bool,
    ) -> WeatherFetchPlan {
        self.plan_fetch_at(cfg, cache, force, SystemTime::now())
    }

    /// Deterministic variant of [`Self::plan_fetch`] for tests.
    pub fn plan_fetch_at(
        &mut self,
        cfg: &WeatherConfig,
        cache: &HttpCache,
        force: bool,
        now: SystemTime,
    ) -> WeatherFetchPlan {
        if !cfg.enabled {
            self.status = WeatherStatus::Disabled;
            return WeatherFetchPlan::NoRequest;
        }
        if is_unset_location(cfg.latitude, cfg.longitude) {
            self.status = WeatherStatus::NoLocation;
            self.cached = None;
            self.cached_key = None;
            return WeatherFetchPlan::NoRequest;
        }

        let url = build_open_meteo_url(cfg.latitude, cfg.longitude);
        let ttl_secs = u64::from(cfg.cache_ttl_min).saturating_mul(60);
        let now_secs = system_time_to_secs(now);

        if !force {
            if self.cached_key.as_deref() == Some(url.as_str())
                && let Some(cached) = self.cached
                && now_secs.saturating_sub(cached.fetched_at_secs) < ttl_secs
            {
                self.status = WeatherStatus::Ready;
                return WeatherFetchPlan::NoRequest;
            }

            if let Ok(Some(bytes)) = cache.get_at(&url, now)
                && let Some(reading) = parse_open_meteo_json(&bytes)
            {
                self.cached = Some(CachedWeather {
                    reading,
                    fetched_at_secs: now_secs,
                });
                self.cached_key = Some(url);
                self.status = WeatherStatus::Ready;
                return WeatherFetchPlan::NoRequest;
            }
        }

        self.status = WeatherStatus::Loading;
        WeatherFetchPlan::Fetch {
            cache_key: url.clone(),
            url,
        }
    }

    /// Records the in-flight HTTP request ID and cache key.
    pub fn set_pending(&mut self, request_id: u64, cache_key: String) {
        self.pending_request_id = Some(request_id);
        self.pending_cache_key = Some(cache_key);
        self.status = WeatherStatus::Loading;
    }

    /// Applies an HTTP completion for the pending weather request.
    ///
    /// Returns `true` when the request ID belonged to weather.
    pub fn apply_http_result(
        &mut self,
        request_id: u64,
        result: &Result<HttpResponse, HttpError>,
        cfg: &WeatherConfig,
        cache: &HttpCache,
    ) -> bool {
        self.apply_http_result_at(request_id, result, cfg, cache, SystemTime::now())
    }

    /// Deterministic variant of [`Self::apply_http_result`] for tests.
    pub fn apply_http_result_at(
        &mut self,
        request_id: u64,
        result: &Result<HttpResponse, HttpError>,
        cfg: &WeatherConfig,
        cache: &HttpCache,
        now: SystemTime,
    ) -> bool {
        if self.pending_request_id != Some(request_id) {
            return false;
        }
        self.pending_request_id = None;
        let cache_key = self.pending_cache_key.take();

        if !cfg.enabled {
            self.status = WeatherStatus::Disabled;
            return true;
        }

        match result {
            Ok(resp) => {
                if let Some(reading) = parse_open_meteo_json(&resp.body) {
                    let ttl = Duration::from_secs(u64::from(cfg.cache_ttl_min).saturating_mul(60));
                    if let Some(ref key) = cache_key {
                        let _ = cache.put_at(key, &resp.body, ttl, now);
                    }
                    self.cached = Some(CachedWeather {
                        reading,
                        fetched_at_secs: system_time_to_secs(now),
                    });
                    self.cached_key = cache_key;
                    self.status = WeatherStatus::Ready;
                } else {
                    self.status = WeatherStatus::ParseError;
                }
            }
            Err(_) => {
                self.status = WeatherStatus::Offline;
            }
        }
        true
    }

    /// Compact weather label for `bar-top` (e.g. `"18°C NUB"`; last cached value only).
    #[must_use]
    pub fn bar_label(&self, cfg: &WeatherConfig) -> Option<String> {
        if !cfg.enabled {
            return None;
        }
        let cached = self.cached?;
        let temp = format_temperature(cached.reading.current_c, cfg.units);
        let cond = wmo_short_es(cached.reading.wmo_code);
        if cond.is_empty() {
            Some(temp)
        } else {
            Some(format!("{temp} {cond}"))
        }
    }

    /// Primary and secondary lines for the weather block inside `evoker:calendar`.
    #[must_use]
    pub fn popup_lines(&self, cfg: &WeatherConfig) -> (String, String) {
        self.popup_lines_at(cfg, SystemTime::now())
    }

    /// Deterministic variant of [`Self::popup_lines`] for tests.
    #[must_use]
    pub fn popup_lines_at(&self, cfg: &WeatherConfig, now: SystemTime) -> (String, String) {
        let now_secs = system_time_to_secs(now);
        match self.status {
            WeatherStatus::Disabled => (
                "CLIMA DESACTIVADO".to_owned(),
                "[weather].enabled = false".to_owned(),
            ),
            WeatherStatus::NoLocation => (
                "SIN UBICACION".to_owned(),
                "Configura lat/lon en config.toml".to_owned(),
            ),
            WeatherStatus::Loading => match self.cached {
                Some(cached) => (
                    format!(
                        "{} {} (ACT...)",
                        format_temperature(cached.reading.current_c, cfg.units),
                        wmo_label_es(cached.reading.wmo_code)
                    ),
                    format_minmax_line(cached.reading, cfg.units),
                ),
                None => (
                    "ACTUALIZANDO CLIMA...".to_owned(),
                    "Consultando Open-Meteo".to_owned(),
                ),
            },
            WeatherStatus::Offline => match self.cached {
                Some(cached) => {
                    let age = format_cache_age(cached.fetched_at_secs, now_secs);
                    (
                        format!(
                            "SIN RED · {} {}",
                            format_temperature(cached.reading.current_c, cfg.units),
                            wmo_label_es(cached.reading.wmo_code)
                        ),
                        format!("{} ({age})", format_minmax_line(cached.reading, cfg.units)),
                    )
                }
                None => (
                    "SIN RED".to_owned(),
                    "Sin datos en cache · [R] reintentar".to_owned(),
                ),
            },
            WeatherStatus::ParseError => match self.cached {
                Some(cached) => {
                    let age = format_cache_age(cached.fetched_at_secs, now_secs);
                    (
                        format!(
                            "ERROR DATOS · {}",
                            format_temperature(cached.reading.current_c, cfg.units)
                        ),
                        format!("Cache {age} · [R] reintentar"),
                    )
                }
                None => (
                    "ERROR DATOS".to_owned(),
                    "Respuesta invalida · [R] reintentar".to_owned(),
                ),
            },
            WeatherStatus::Ready => match self.cached {
                Some(cached) => (
                    format!(
                        "{} · {}",
                        format_temperature(cached.reading.current_c, cfg.units),
                        wmo_label_es(cached.reading.wmo_code)
                    ),
                    format_minmax_line(cached.reading, cfg.units),
                ),
                None => ("SIN DATOS".to_owned(), "[R] actualizar clima".to_owned()),
            },
            WeatherStatus::Idle => ("SIN DATOS".to_owned(), "[R] actualizar clima".to_owned()),
        }
    }
}

fn format_minmax_line(reading: WeatherReading, units: TemperatureUnits) -> String {
    match (reading.min_c, reading.max_c) {
        (Some(min_c), Some(max_c)) => format!(
            "MIN {} · MAX {}",
            format_temperature(min_c, units),
            format_temperature(max_c, units)
        ),
        (Some(min_c), None) => format!("MIN {}", format_temperature(min_c, units)),
        (None, Some(max_c)) => format!("MAX {}", format_temperature(max_c, units)),
        (None, None) => "MIN -- · MAX --".to_owned(),
    }
}

fn system_time_to_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, UNIX_EPOCH};

    use evoker_core::config::{TemperatureUnits, WeatherConfig};

    use super::{
        WeatherFetchPlan, WeatherReading, WeatherState, WeatherStatus, celsius_to_fahrenheit,
        format_cache_age, format_temperature, is_unset_location, parse_open_meteo_json,
        wmo_label_es,
    };
    use crate::sources::cache::HttpCache;
    use crate::sources::http::{HttpError, HttpResponse};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = PathBuf::from(format!(
                "/tmp/evoker-weather-test-{tag}-{}-{seq}",
                process::id()
            ));
            let _ = fs::create_dir_all(&dir);
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const SAMPLE_OPEN_METEO: &[u8] = br#"{
        "latitude": 4.711,
        "longitude": -74.0721,
        "current": {
            "time": "2026-04-17T14:00",
            "temperature_2m": 18.6,
            "weather_code": 2
        },
        "daily": {
            "time": ["2026-04-17"],
            "temperature_2m_max": [21.2],
            "temperature_2m_min": [9.4]
        }
    }"#;

    #[test]
    fn parses_real_and_malformed_open_meteo_payloads() {
        let parsed = parse_open_meteo_json(SAMPLE_OPEN_METEO);
        assert_eq!(
            parsed,
            Some(WeatherReading {
                current_c: 18.6,
                min_c: Some(9.4),
                max_c: Some(21.2),
                wmo_code: 2,
            })
        );

        assert_eq!(parse_open_meteo_json(b""), None);
        assert_eq!(parse_open_meteo_json(b"{not json"), None);
        assert_eq!(parse_open_meteo_json(br#"{"current":{}}"#), None);
        assert_eq!(
            parse_open_meteo_json(br#"{"current":{"temperature_2m":20.0}}"#),
            None
        );
        // Missing daily is tolerated cleanly.
        assert_eq!(
            parse_open_meteo_json(br#"{"current":{"temperature_2m":20.0,"weather_code":0}}"#),
            Some(WeatherReading {
                current_c: 20.0,
                min_c: None,
                max_c: None,
                wmo_code: 0,
            })
        );
    }

    #[test]
    fn unset_location_returns_sin_ubicacion_with_zero_requests() {
        let tmp = TempDir::new("noloc");
        let cache = HttpCache::new(tmp.0.clone());
        let cfg = WeatherConfig {
            enabled: true,
            latitude: 0.0,
            longitude: 0.0,
            units: TemperatureUnits::Celsius,
            cache_ttl_min: 30,
        };
        assert!(is_unset_location(0.0, 0.0));
        assert!(!is_unset_location(4.71, -74.07));

        let mut state = WeatherState::default();
        assert_eq!(
            state.plan_fetch(&cfg, &cache, false),
            WeatherFetchPlan::NoRequest
        );
        assert_eq!(state.status(), &WeatherStatus::NoLocation);
        assert_eq!(state.popup_lines(&cfg).0, "SIN UBICACION");
        assert_eq!(state.bar_label(&cfg), None);
    }

    #[test]
    fn unit_conversion_and_wmo_mapping() {
        assert!((celsius_to_fahrenheit(0.0) - 32.0).abs() < 1e-6);
        assert!((celsius_to_fahrenheit(100.0) - 212.0).abs() < 1e-6);
        assert_eq!(format_temperature(20.4, TemperatureUnits::Celsius), "20°C");
        assert_eq!(
            format_temperature(20.0, TemperatureUnits::Fahrenheit),
            "68°F"
        );

        assert_eq!(wmo_label_es(0), "DESPEJADO");
        assert_eq!(wmo_label_es(2), "PARC. NUB");
        assert_eq!(wmo_label_es(45), "NIEBLA");
        assert_eq!(wmo_label_es(61), "LLUVIA");
        assert_eq!(wmo_label_es(73), "NIEVE");
        assert_eq!(wmo_label_es(95), "TORMENTA");
        assert_eq!(wmo_label_es(250), "DESCONOCIDO");
    }

    #[test]
    fn cache_first_and_offline_fallback_with_age() {
        let tmp = TempDir::new("cache-offline");
        let cache = HttpCache::new(tmp.0.clone());
        let cfg = WeatherConfig {
            enabled: true,
            latitude: 4.711,
            longitude: -74.0721,
            units: TemperatureUnits::Celsius,
            cache_ttl_min: 30,
        };
        let t0 = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut state = WeatherState::default();

        // First open triggers fetch.
        let plan = state.plan_fetch_at(&cfg, &cache, false, t0);
        let WeatherFetchPlan::Fetch { cache_key, .. } = plan else {
            panic!("expected fetch on cold cache");
        };
        state.set_pending(1, cache_key);

        let ok_resp = Ok(HttpResponse {
            id: 1,
            status: 200,
            body: SAMPLE_OPEN_METEO.to_vec(),
        });
        assert!(state.apply_http_result_at(1, &ok_resp, &cfg, &cache, t0));
        assert_eq!(state.status(), &WeatherStatus::Ready);
        assert_eq!(state.bar_label(&cfg).as_deref(), Some("19°C P.NUB"));

        // Second open within TTL hits cache without network request.
        let t1 = t0 + Duration::from_secs(10 * 60);
        assert_eq!(
            state.plan_fetch_at(&cfg, &cache, false, t1),
            WeatherFetchPlan::NoRequest
        );

        // Forced refresh after 45 min fails offline -> shows SIN RED + cached data + age.
        let t2 = t0 + Duration::from_secs(45 * 60);
        let plan2 = state.plan_fetch_at(&cfg, &cache, true, t2);
        let WeatherFetchPlan::Fetch {
            cache_key: key2, ..
        } = plan2
        else {
            panic!("expected forced fetch");
        };
        state.set_pending(2, key2);
        let err_resp: Result<HttpResponse, HttpError> =
            Err(HttpError::Transport("offline".to_owned()));
        assert!(state.apply_http_result_at(2, &err_resp, &cfg, &cache, t2));
        assert_eq!(state.status(), &WeatherStatus::Offline);

        let (line1, line2) = state.popup_lines_at(&cfg, t2);
        assert!(line1.contains("SIN RED"));
        assert!(line1.contains("19°C"));
        assert!(line2.contains("hace 45 min"));
        assert_eq!(format_cache_age(100, 120), "hace <1 min");
        assert_eq!(format_cache_age(100, 7300), "hace 2 h");
    }
}
