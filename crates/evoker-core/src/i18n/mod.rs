//! Zero-dependency internationalization (`i18n`) with automatic system locale detection.
//!
//! Supported languages (12): Spanish (`es`), English (`en`), Portuguese (`pt`), French (`fr`),
//! German (`de`), Italian (`it`), Russian (`ru`), Polish (`pl`), Dutch (`nl`), Turkish (`tr`),
//! Japanese (`ja`), and Simplified Chinese (`zh`), plus `auto` (default) reading
//! `LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`, and `/etc/locale.conf`.

use std::env;
use std::fs;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

mod catalog;
mod catalog_data_a;
mod catalog_data_b;
mod catalog_data_c;
mod catalog_data_d;
mod catalog_data_e;
mod catalog_data_f;
mod settings_catalog;
mod settings_data_a;
mod settings_data_b;
mod settings_data_c;
mod settings_data_d;
mod settings_data_e;
mod settings_data_f;
#[cfg(test)]
mod tests;

pub use catalog::{TextKey, tr_for};
pub use settings_catalog::{SettingsKey, tr_settings, tr_settings_for};

/// User-configured language preference stored in `[general].language`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Detect automatically from system locale (`LC_ALL`/`LC_MESSAGES`/`LANGUAGE`/`LANG`).
    #[default]
    Auto,
    Es,
    En,
    Pt,
    Fr,
    De,
    It,
    Ru,
    Pl,
    Nl,
    Tr,
    Ja,
    Zh,
}

impl Language {
    pub const ALL: [Self; 13] = [
        Self::Auto,
        Self::Es,
        Self::En,
        Self::Pt,
        Self::Fr,
        Self::De,
        Self::It,
        Self::Ru,
        Self::Pl,
        Self::Nl,
        Self::Tr,
        Self::Ja,
        Self::Zh,
    ];

    /// Cycles forward (`dir > 0`) or backward (`dir < 0`) through all language options.
    #[must_use]
    pub fn cycle(self, dir: i32) -> Self {
        let len = i32::try_from(Self::ALL.len()).unwrap_or(13);
        let idx = Self::ALL
            .iter()
            .position(|&l| l == self)
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0);
        let step = if dir >= 0 { 1 } else { -1 };
        let next = usize::try_from((idx + step).rem_euclid(len)).unwrap_or(0);
        Self::ALL[next]
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Es => "es",
            Self::En => "en",
            Self::Pt => "pt",
            Self::Fr => "fr",
            Self::De => "de",
            Self::It => "it",
            Self::Ru => "ru",
            Self::Pl => "pl",
            Self::Nl => "nl",
            Self::Tr => "tr",
            Self::Ja => "ja",
            Self::Zh => "zh",
        }
    }

    /// Human-readable label shown in Settings (e.g., `AUTO (PT)`, `PORTUGUÊS`, `ENGLISH`).
    #[must_use]
    pub fn settings_label(self) -> String {
        match self {
            Self::Auto => format!("AUTO ({})", detect_system_language().upper_code()),
            Self::Es => "ESPAÑOL".to_owned(),
            Self::En => "ENGLISH".to_owned(),
            Self::Pt => "PORTUGUÊS".to_owned(),
            Self::Fr => "FRANÇAIS".to_owned(),
            Self::De => "DEUTSCH".to_owned(),
            Self::It => "ITALIANO".to_owned(),
            Self::Ru => "РУССКИЙ".to_owned(),
            Self::Pl => "POLSKI".to_owned(),
            Self::Nl => "NEDERLANDS".to_owned(),
            Self::Tr => "TÜRKÇE".to_owned(),
            Self::Ja => "日本語".to_owned(),
            Self::Zh => "中文".to_owned(),
        }
    }
}

/// Concrete resolved UI language (never `Auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResolvedLang {
    #[default]
    Es = 0,
    En = 1,
    Pt = 2,
    Fr = 3,
    De = 4,
    It = 5,
    Ru = 6,
    Pl = 7,
    Nl = 8,
    Tr = 9,
    Ja = 10,
    Zh = 11,
}

impl ResolvedLang {
    pub const ALL: [Self; 12] = [
        Self::Es,
        Self::En,
        Self::Pt,
        Self::Fr,
        Self::De,
        Self::It,
        Self::Ru,
        Self::Pl,
        Self::Nl,
        Self::Tr,
        Self::Ja,
        Self::Zh,
    ];

    #[must_use]
    pub const fn upper_code(self) -> &'static str {
        match self {
            Self::Es => "ES",
            Self::En => "EN",
            Self::Pt => "PT",
            Self::Fr => "FR",
            Self::De => "DE",
            Self::It => "IT",
            Self::Ru => "RU",
            Self::Pl => "PL",
            Self::Nl => "NL",
            Self::Tr => "TR",
            Self::Ja => "JA",
            Self::Zh => "ZH",
        }
    }

    #[must_use]
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::En,
            2 => Self::Pt,
            3 => Self::Fr,
            4 => Self::De,
            5 => Self::It,
            6 => Self::Ru,
            7 => Self::Pl,
            8 => Self::Nl,
            9 => Self::Tr,
            10 => Self::Ja,
            11 => Self::Zh,
            _ => Self::Es,
        }
    }
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(ResolvedLang::Es as u8);

/// Returns the currently active resolved language (1 atomic load, 0 allocations).
#[must_use]
pub fn active_lang() -> ResolvedLang {
    ResolvedLang::from_u8(ACTIVE_LANG.load(Ordering::Relaxed))
}

/// Resolves `lang`, stores it as active, and returns the concrete [`ResolvedLang`].
pub fn set_language(lang: Language) -> ResolvedLang {
    let resolved = resolve_language(lang);
    ACTIVE_LANG.store(resolved as u8, Ordering::Relaxed);
    resolved
}

/// Sets a concrete resolved language directly (useful in deterministic tests).
pub fn set_resolved_lang(lang: ResolvedLang) {
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
}

/// Resolves a [`Language`] preference into a concrete [`ResolvedLang`].
#[must_use]
pub fn resolve_language(lang: Language) -> ResolvedLang {
    match lang {
        Language::Auto => detect_system_language(),
        Language::Es => ResolvedLang::Es,
        Language::En => ResolvedLang::En,
        Language::Pt => ResolvedLang::Pt,
        Language::Fr => ResolvedLang::Fr,
        Language::De => ResolvedLang::De,
        Language::It => ResolvedLang::It,
        Language::Ru => ResolvedLang::Ru,
        Language::Pl => ResolvedLang::Pl,
        Language::Nl => ResolvedLang::Nl,
        Language::Tr => ResolvedLang::Tr,
        Language::Ja => ResolvedLang::Ja,
        Language::Zh => ResolvedLang::Zh,
    }
}

/// Parses a POSIX locale string (including colon-separated `LANGUAGE` lists like `pt_BR:pt:en`).
#[must_use]
pub fn parse_locale_str(raw: &str) -> Option<ResolvedLang> {
    for part in raw.split(':') {
        let token = part.trim().trim_matches('"').trim_matches('\'');
        if token.is_empty()
            || token.eq_ignore_ascii_case("c")
            || token.eq_ignore_ascii_case("posix")
            || token.to_ascii_lowercase().starts_with("c.")
        {
            continue;
        }
        let code = token
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let matched = match code.as_str() {
            "es" => Some(ResolvedLang::Es),
            "en" => Some(ResolvedLang::En),
            "pt" => Some(ResolvedLang::Pt),
            "fr" => Some(ResolvedLang::Fr),
            "de" => Some(ResolvedLang::De),
            "it" => Some(ResolvedLang::It),
            "ru" => Some(ResolvedLang::Ru),
            "pl" => Some(ResolvedLang::Pl),
            "nl" => Some(ResolvedLang::Nl),
            "tr" => Some(ResolvedLang::Tr),
            "ja" => Some(ResolvedLang::Ja),
            "zh" => Some(ResolvedLang::Zh),
            _ => None,
        };
        if matched.is_some() {
            return matched;
        }
    }
    None
}

/// Parses `/etc/locale.conf` honoring POSIX precedence (`LC_ALL > LC_MESSAGES > LANGUAGE > LANG`).
#[must_use]
pub fn parse_locale_conf_content(content: &str) -> Option<ResolvedLang> {
    let mut lc_all = None;
    let mut lc_messages = None;
    let mut language = None;
    let mut lang = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("LC_ALL=") {
            lc_all = parse_locale_str(rest);
        } else if let Some(rest) = trimmed.strip_prefix("LC_MESSAGES=") {
            lc_messages = parse_locale_str(rest);
        } else if let Some(rest) = trimmed.strip_prefix("LANGUAGE=") {
            language = parse_locale_str(rest);
        } else if let Some(rest) = trimmed.strip_prefix("LANG=") {
            lang = parse_locale_str(rest);
        }
    }
    lc_all.or(lc_messages).or(language).or(lang)
}

/// Detects the system language from `LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, `LANG`,
/// or `/etc/locale.conf`, falling back to Spanish (`Es`). Cached via `OnceLock`.
#[must_use]
pub fn detect_system_language() -> ResolvedLang {
    static DETECTED: OnceLock<ResolvedLang> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        for key in ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"] {
            if let Ok(val) = env::var(key)
                && let Some(lang) = parse_locale_str(&val)
            {
                return lang;
            }
        }
        if let Ok(content) = fs::read_to_string("/etc/locale.conf")
            && let Some(lang) = parse_locale_conf_content(&content)
        {
            return lang;
        }
        ResolvedLang::Es
    })
}

/// Looks up a translated static string in the currently active language.
#[must_use]
pub fn tr(key: TextKey) -> &'static str {
    tr_for(active_lang(), key)
}

/// Selects a localized string for English (`en`) or Portuguese (`pt`), keeping Spanish (`es`) as default.
#[must_use]
pub fn tr_es_en_pt(es: &'static str, en: &'static str, pt: &'static str) -> &'static str {
    match active_lang() {
        ResolvedLang::En => en,
        ResolvedLang::Pt => pt,
        _ => es,
    }
}

/// Full uppercase weekday name (`0 = Sunday .. 6 = Saturday`, POSIX `tm_wday`).
#[must_use]
pub const fn weekday_full(lang: ResolvedLang, wday: u8) -> &'static str {
    let idx = (wday as usize) % 7;
    match lang {
        ResolvedLang::Es => [
            "DOMINGO",
            "LUNES",
            "MARTES",
            "MIÉRCOLES",
            "JUEVES",
            "VIERNES",
            "SÁBADO",
        ][idx],
        ResolvedLang::En => [
            "SUNDAY",
            "MONDAY",
            "TUESDAY",
            "WEDNESDAY",
            "THURSDAY",
            "FRIDAY",
            "SATURDAY",
        ][idx],
        ResolvedLang::Pt => [
            "DOMINGO", "SEGUNDA", "TERÇA", "QUARTA", "QUINTA", "SEXTA", "SÁBADO",
        ][idx],
        ResolvedLang::Fr => [
            "DIMANCHE", "LUNDI", "MARDI", "MERCREDI", "JEUDI", "VENDREDI", "SAMEDI",
        ][idx],
        ResolvedLang::De => [
            "SONNTAG",
            "MONTAG",
            "DIENSTAG",
            "MITTWOCH",
            "DONNERSTAG",
            "FREITAG",
            "SAMSTAG",
        ][idx],
        ResolvedLang::It => [
            "DOMENICA",
            "LUNEDÌ",
            "MARTEDÌ",
            "MERCOLEDÌ",
            "GIOVEDÌ",
            "VENERDÌ",
            "SABATO",
        ][idx],
        ResolvedLang::Ru => [
            "ВОСКРЕСЕНЬЕ",
            "ПОНЕДЕЛЬНИК",
            "ВТОРНИК",
            "СРЕДА",
            "ЧЕТВЕРГ",
            "ПЯТНИЦА",
            "СУББОТА",
        ][idx],
        ResolvedLang::Pl => [
            "NIEDZIELA",
            "PONIEDZIAŁEK",
            "WTOREK",
            "ŚRODA",
            "CZWARTEK",
            "PIĄTEK",
            "SOBOTA",
        ][idx],
        ResolvedLang::Nl => [
            "ZONDAG",
            "MAANDAG",
            "DINSDAG",
            "WOENSDAG",
            "DONDERDAG",
            "VRIJDAG",
            "ZATERDAG",
        ][idx],
        ResolvedLang::Tr => [
            "PAZAR",
            "PAZARTESİ",
            "SALI",
            "ÇARŞAMBA",
            "PERŞEMBE",
            "CUMA",
            "CUMARTESİ",
        ][idx],
        ResolvedLang::Ja => [
            "日曜日",
            "月曜日",
            "火曜日",
            "水曜日",
            "木曜日",
            "金曜日",
            "土曜日",
        ][idx],
        ResolvedLang::Zh => [
            "星期日",
            "星期一",
            "星期二",
            "星期三",
            "星期四",
            "星期五",
            "星期六",
        ][idx],
    }
}

/// 3-letter uppercase weekday abbreviation (`0 = Sunday .. 6 = Saturday`).
#[must_use]
pub const fn weekday_short(lang: ResolvedLang, wday: u8) -> &'static str {
    let idx = (wday as usize) % 7;
    match lang {
        ResolvedLang::Es => ["DOM", "LUN", "MAR", "MIE", "JUE", "VIE", "SAB"][idx],
        ResolvedLang::En => ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"][idx],
        ResolvedLang::Pt => ["DOM", "SEG", "TER", "QUA", "QUI", "SEX", "SAB"][idx],
        ResolvedLang::Fr => ["DIM", "LUN", "MAR", "MER", "JEU", "VEN", "SAM"][idx],
        ResolvedLang::De => ["SON", "MON", "DIE", "MIT", "DON", "FRE", "SAM"][idx],
        ResolvedLang::It => ["DOM", "LUN", "MAR", "MER", "GIO", "VEN", "SAB"][idx],
        ResolvedLang::Ru => ["ВС", "ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ"][idx],
        ResolvedLang::Pl => ["NDZ", "PON", "WTO", "ŚRO", "CZW", "PIĄ", "SOB"][idx],
        ResolvedLang::Nl => ["ZON", "MAA", "DIN", "WOE", "DON", "VRI", "ZAT"][idx],
        ResolvedLang::Tr => ["PAZ", "PZT", "SAL", "ÇAR", "PER", "CUM", "CMT"][idx],
        ResolvedLang::Ja => ["日", "月", "火", "水", "木", "金", "土"][idx],
        ResolvedLang::Zh => ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][idx],
    }
}

/// 2-letter calendar header labels ordered Monday..Sunday or Sunday..Saturday.
#[must_use]
pub const fn calendar_weekday_headers(lang: ResolvedLang, monday_first: bool) -> [&'static str; 7] {
    match (lang, monday_first) {
        (ResolvedLang::Es, true) => ["LU", "MA", "MI", "JU", "VI", "SA", "DO"],
        (ResolvedLang::Es, false) => ["DO", "LU", "MA", "MI", "JU", "VI", "SA"],
        (ResolvedLang::En, true) => ["MO", "TU", "WE", "TH", "FR", "SA", "SU"],
        (ResolvedLang::En, false) => ["SU", "MO", "TU", "WE", "TH", "FR", "SA"],
        (ResolvedLang::Pt, true) => ["SE", "TE", "QA", "QI", "SX", "SA", "DO"],
        (ResolvedLang::Pt, false) => ["DO", "SE", "TE", "QA", "QI", "SX", "SA"],
        (ResolvedLang::Fr, true) => ["LU", "MA", "ME", "JE", "VE", "SA", "DI"],
        (ResolvedLang::Fr, false) => ["DI", "LU", "MA", "ME", "JE", "VE", "SA"],
        (ResolvedLang::De, true) => ["MO", "DI", "MI", "DO", "FR", "SA", "SO"],
        (ResolvedLang::De, false) => ["SO", "MO", "DI", "MI", "DO", "FR", "SA"],
        (ResolvedLang::It, true) => ["LU", "MA", "ME", "GI", "VE", "SA", "DO"],
        (ResolvedLang::It, false) => ["DO", "LU", "MA", "ME", "GI", "VE", "SA"],
        (ResolvedLang::Ru, true) => ["ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ", "ВС"],
        (ResolvedLang::Ru, false) => ["ВС", "ПН", "ВТ", "СР", "ЧТ", "ПТ", "СБ"],
        (ResolvedLang::Pl, true) => ["PN", "WT", "ŚR", "CZ", "PT", "SO", "ND"],
        (ResolvedLang::Pl, false) => ["ND", "PN", "WT", "ŚR", "CZ", "PT", "SO"],
        (ResolvedLang::Nl, true) => ["MA", "DI", "WO", "DO", "VR", "ZA", "ZO"],
        (ResolvedLang::Nl, false) => ["ZO", "MA", "DI", "WO", "DO", "VR", "ZA"],
        (ResolvedLang::Tr, true) => ["PT", "SA", "ÇA", "PE", "CU", "CT", "PZ"],
        (ResolvedLang::Tr, false) => ["PZ", "PT", "SA", "ÇA", "PE", "CU", "CT"],
        (ResolvedLang::Ja, true) => ["月", "火", "水", "木", "金", "土", "日"],
        (ResolvedLang::Ja, false) => ["日", "月", "火", "水", "木", "金", "土"],
        (ResolvedLang::Zh, true) => ["一", "二", "三", "四", "五", "六", "日"],
        (ResolvedLang::Zh, false) => ["日", "一", "二", "三", "四", "五", "六"],
    }
}

/// 3-letter uppercase month abbreviation (`1..=12`).
#[must_use]
pub const fn month_short(lang: ResolvedLang, month: u32) -> &'static str {
    if month < 1 || month > 12 {
        return "---";
    }
    let idx = (month - 1) as usize;
    match lang {
        ResolvedLang::Es => [
            "ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC",
        ][idx],
        ResolvedLang::En => [
            "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
        ][idx],
        ResolvedLang::Pt => [
            "JAN", "FEV", "MAR", "ABR", "MAI", "JUN", "JUL", "AGO", "SET", "OUT", "NOV", "DEZ",
        ][idx],
        ResolvedLang::Fr => [
            "JAN", "FÉV", "MAR", "AVR", "MAI", "JUI", "JUL", "AOÛ", "SEP", "OCT", "NOV", "DÉC",
        ][idx],
        ResolvedLang::De => [
            "JAN", "FEB", "MÄR", "APR", "MAI", "JUN", "JUL", "AUG", "SEP", "OKT", "NOV", "DEZ",
        ][idx],
        ResolvedLang::It => [
            "GEN", "FEB", "MAR", "APR", "MAG", "GIU", "LUG", "AGO", "SET", "OTT", "NOV", "DIC",
        ][idx],
        ResolvedLang::Ru => [
            "ЯНВ", "ФЕВ", "МАР", "АПР", "МАЙ", "ИЮН", "ИЮЛ", "АВГ", "СЕН", "ОКТ", "НОЯ", "ДЕК",
        ][idx],
        ResolvedLang::Pl => [
            "STY", "LUT", "MAR", "KWI", "MAJ", "CZE", "LIP", "SIE", "WRZ", "PAŹ", "LIS", "GRU",
        ][idx],
        ResolvedLang::Nl => [
            "JAN", "FEB", "MRT", "APR", "MEI", "JUN", "JUL", "AUG", "SEP", "OKT", "NOV", "DEC",
        ][idx],
        ResolvedLang::Tr => [
            "OCA", "ŞUB", "MAR", "NİS", "MAY", "HAZ", "TEM", "AĞU", "EYL", "EKİ", "KAS", "ARA",
        ][idx],
        ResolvedLang::Ja => [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ][idx],
        ResolvedLang::Zh => [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ][idx],
    }
}

/// Full uppercase month name (`1..=12`).
#[must_use]
pub const fn month_full(lang: ResolvedLang, month: u32) -> &'static str {
    if month < 1 || month > 12 {
        return "---";
    }
    let idx = (month - 1) as usize;
    match lang {
        ResolvedLang::Es => [
            "ENERO",
            "FEBRERO",
            "MARZO",
            "ABRIL",
            "MAYO",
            "JUNIO",
            "JULIO",
            "AGOSTO",
            "SEPTIEMBRE",
            "OCTUBRE",
            "NOVIEMBRE",
            "DICIEMBRE",
        ][idx],
        ResolvedLang::En => [
            "JANUARY",
            "FEBRUARY",
            "MARCH",
            "APRIL",
            "MAY",
            "JUNE",
            "JULY",
            "AUGUST",
            "SEPTEMBER",
            "OCTOBER",
            "NOVEMBER",
            "DECEMBER",
        ][idx],
        ResolvedLang::Pt => [
            "JANEIRO",
            "FEVEREIRO",
            "MARÇO",
            "ABRIL",
            "MAIO",
            "JUNHO",
            "JULHO",
            "AGOSTO",
            "SETEMBRO",
            "OUTUBRO",
            "NOVEMBRO",
            "DEZEMBRO",
        ][idx],
        ResolvedLang::Fr => [
            "JANVIER",
            "FÉVRIER",
            "MARS",
            "AVRIL",
            "MAI",
            "JUIN",
            "JUILLET",
            "AOÛT",
            "SEPTEMBRE",
            "OCTOBRE",
            "NOVEMBRE",
            "DÉCEMBRE",
        ][idx],
        ResolvedLang::De => [
            "JANUAR",
            "FEBRUAR",
            "MÄRZ",
            "APRIL",
            "MAI",
            "JUNI",
            "JULI",
            "AUGUST",
            "SEPTEMBER",
            "OKTOBER",
            "NOVEMBER",
            "DEZEMBER",
        ][idx],
        ResolvedLang::It => [
            "GENNAIO",
            "FEBBRAIO",
            "MARZO",
            "APRILE",
            "MAGGIO",
            "GIUGNO",
            "LUGLIO",
            "AGOSTO",
            "SETTEMBRE",
            "OTTOBRE",
            "NOVEMBRE",
            "DICEMBRE",
        ][idx],
        ResolvedLang::Ru => [
            "ЯНВАРЬ",
            "ФЕВРАЛЬ",
            "МАРТ",
            "АПРЕЛЬ",
            "МАЙ",
            "ИЮНЬ",
            "ИЮЛЬ",
            "АВГУСТ",
            "СЕНТЯБРЬ",
            "ОКТЯБРЬ",
            "НОЯБРЬ",
            "ДЕКАБРЬ",
        ][idx],
        ResolvedLang::Pl => [
            "STYCZEŃ",
            "LUTY",
            "MARZEC",
            "KWIECIEŃ",
            "MAJ",
            "CZERWIEC",
            "LIPIEC",
            "SIERPIEŃ",
            "WRZESIEŃ",
            "PAŹDZIERNIK",
            "LISTOPAD",
            "GRUDZIEŃ",
        ][idx],
        ResolvedLang::Nl => [
            "JANUARI",
            "FEBRUARI",
            "MAART",
            "APRIL",
            "MEI",
            "JUNI",
            "JULI",
            "AUGUSTUS",
            "SEPTEMBER",
            "OKTOBER",
            "NOVEMBER",
            "DECEMBER",
        ][idx],
        ResolvedLang::Tr => [
            "OCAK", "ŞUBAT", "MART", "NİSAN", "MAYIS", "HAZİRAN", "TEMMUZ", "AĞUSTOS", "EYLÜL",
            "EKİM", "KASIM", "ARALIK",
        ][idx],
        ResolvedLang::Ja => [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ][idx],
        ResolvedLang::Zh => [
            "一月",
            "二月",
            "三月",
            "四月",
            "五月",
            "六月",
            "七月",
            "八月",
            "九月",
            "十月",
            "十一月",
            "十二月",
        ][idx],
    }
}
