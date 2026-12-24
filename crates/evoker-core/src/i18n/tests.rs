use super::*;

#[test]
fn parses_locales_including_portuguese_and_colon_lists() {
    assert_eq!(parse_locale_str("pt_BR.UTF-8"), Some(ResolvedLang::Pt));
    assert_eq!(parse_locale_str("pt_PT"), Some(ResolvedLang::Pt));
    assert_eq!(parse_locale_str("pt-BR"), Some(ResolvedLang::Pt));
    assert_eq!(parse_locale_str("es_MX.UTF-8"), Some(ResolvedLang::Es));
    assert_eq!(parse_locale_str("en_US.UTF-8"), Some(ResolvedLang::En));
    assert_eq!(parse_locale_str("fr_CA.utf8"), Some(ResolvedLang::Fr));
    assert_eq!(parse_locale_str("de_DE.UTF-8"), Some(ResolvedLang::De));
    assert_eq!(parse_locale_str("it_IT.UTF-8"), Some(ResolvedLang::It));
    assert_eq!(parse_locale_str("ru_RU.UTF-8"), Some(ResolvedLang::Ru));
    assert_eq!(parse_locale_str("pl_PL.UTF-8"), Some(ResolvedLang::Pl));
    assert_eq!(parse_locale_str("nl_NL.UTF-8"), Some(ResolvedLang::Nl));
    assert_eq!(parse_locale_str("tr_TR.UTF-8"), Some(ResolvedLang::Tr));
    assert_eq!(parse_locale_str("ja_JP.UTF-8"), Some(ResolvedLang::Ja));
    assert_eq!(parse_locale_str("zh_CN.UTF-8"), Some(ResolvedLang::Zh));
    assert_eq!(parse_locale_str("C:pt_BR:en"), Some(ResolvedLang::Pt));
    assert_eq!(parse_locale_str("POSIX"), None);
    assert_eq!(parse_locale_str("C.UTF-8"), None);
    assert_eq!(parse_locale_str(""), None);
}

#[test]
fn language_cycle_wraps_cleanly() {
    let mut cur = Language::Auto;
    for _ in 0..Language::ALL.len() {
        cur = cur.cycle(1);
    }
    assert_eq!(cur, Language::Auto);
    assert_eq!(Language::Auto.cycle(-1), Language::Zh);
}

#[test]
fn dates_and_catalog_are_populated_across_all_languages() {
    for lang in ResolvedLang::ALL {
        assert!(!tr_for(lang, TextKey::SettingsTitle).is_empty());
        assert!(!tr_for(lang, TextKey::QuickThemedApps).is_empty());
        assert!(!tr_for(lang, TextKey::AppsTitle).is_empty());
        assert!(!tr_for(lang, TextKey::PowerTitle).is_empty());
        assert!(!tr_for(lang, TextKey::LockIdle).is_empty());
        for wd in 0..7 {
            assert!(!weekday_full(lang, wd).is_empty());
            assert!(!weekday_short(lang, wd).is_empty());
        }
        for mon in 1..=12 {
            assert!(!month_short(lang, mon).is_empty());
            assert!(!month_full(lang, mon).is_empty());
        }
    }
    assert_eq!(weekday_full(ResolvedLang::Pt, 1), "SEGUNDA");
    assert_eq!(month_short(ResolvedLang::Pt, 12), "DEZ");
    assert_eq!(weekday_short(ResolvedLang::En, 6), "SAT");
    assert_eq!(month_short(ResolvedLang::Fr, 12), "DÉC");
}
