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
fn locale_conf_honors_posix_precedence() {
    let conf = "LANG=en_US.UTF-8\nLANGUAGE=fr_FR:de_DE\nLC_MESSAGES=pt_BR.UTF-8\n";
    assert_eq!(parse_locale_conf_content(conf), Some(ResolvedLang::Pt));
    let conf2 = "LANG=en_US.UTF-8\nLC_ALL=ja_JP.UTF-8\nLC_MESSAGES=pt_BR.UTF-8\n";
    assert_eq!(parse_locale_conf_content(conf2), Some(ResolvedLang::Ja));
    let conf3 = "# comment\nLANG=\"zh_CN.UTF-8\"\n";
    assert_eq!(parse_locale_conf_content(conf3), Some(ResolvedLang::Zh));
}

#[test]
fn all_text_and_settings_keys_are_populated_across_all_12_languages() {
    for lang in ResolvedLang::ALL {
        for key in TextKey::ALL {
            assert!(
                !tr_for(lang, key).is_empty(),
                "empty TextKey::{key:?} for {lang:?}"
            );
        }
        for key in SettingsKey::ALL {
            assert!(
                !tr_settings_for(lang, key).is_empty(),
                "empty SettingsKey::{key:?} for {lang:?}"
            );
        }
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

#[test]
fn settings_tabs_catalog_is_populated_and_localized_across_all_12_languages() {
    let sample_keys = [
        SettingsKey::BarLayout,
        SettingsKey::BarStyle,
        SettingsKey::BarTopModulesHeader,
        SettingsKey::ModWorkspaces,
        SettingsKey::ModPower,
        SettingsKey::WidgetPomoWork,
        SettingsKey::WidgetPingHost,
        SettingsKey::CapRecDir,
        SettingsKey::RecAudioMic,
        SettingsKey::IdleAutoLock,
        SettingsKey::IdleNightLight,
        SettingsKey::EffBarsOpacity,
        SettingsKey::EffLiveWallpaper,
        SettingsKey::SysMasterToggle,
        SettingsKey::SysMonitors,
        SettingsKey::SysKeybinds,
        SettingsKey::SysKeyboardLayout,
        SettingsKey::BannerLivePreview,
    ];
    for lang in ResolvedLang::ALL {
        assert!(!tr_for(lang, TextKey::TabSystem).is_empty());
        for key in sample_keys {
            assert!(
                !tr_settings_for(lang, key).is_empty(),
                "empty SettingsKey::{key:?} for {lang:?}"
            );
        }
    }
    // Verify English, Portuguese, and French translate tabs 2..7 distinctly from Spanish.
    assert_eq!(tr_for(ResolvedLang::En, TextKey::TabSystem), "7:SYSTEM");
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::BarLayout),
        "Bar layout"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::EffBarsOpacity),
        "Bars opacity"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::SysMonitors),
        "Monitor manager"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::CapRecDir),
        "Pasta de gravações"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Fr, SettingsKey::IdleAutoLock),
        "Verrouillage auto"
    );
}

#[test]
fn audio_privacy_and_gaming_keys_have_no_spanish_in_english_and_localize_es_pt() {
    let settings_keys = [
        SettingsKey::SysSecAudioPrivacy,
        SettingsKey::SysOutputVolume,
        SettingsKey::SysMicVolume,
        SettingsKey::SysAudioOutput,
        SettingsKey::SysMicInput,
        SettingsKey::SysPrivacyIndicators,
        SettingsKey::SysMicChipBar,
        SettingsKey::SysCamChipBar,
        SettingsKey::GamingSecTitle,
        SettingsKey::GamingActiveToggle,
        SettingsKey::GamingEnableDnd,
        SettingsKey::GamingHideWidgets,
        SettingsKey::GamingPauseLive,
        SettingsKey::GamingPerfProfile,
    ];
    let spanish_markers = [
        "PRIVACIDAD",
        "Volumen",
        "Salida",
        "Entrada",
        "Indicadores",
        "en barra",
        "MODO GAMING",
        "Activar",
        "Ocultar",
        "Pausar",
        "Perfil",
    ];
    for key in settings_keys {
        let en = tr_settings_for(ResolvedLang::En, key);
        for marker in spanish_markers {
            assert!(
                !en.contains(marker),
                "SettingsKey::{key:?} in En contains Spanish `{marker}`: `{en}`"
            );
        }
    }
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::SysSecAudioPrivacy),
        "AUDIO CONTROL & PRIVACY"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::SysSecAudioPrivacy),
        "CONTROL DE AUDIO Y PRIVACIDAD"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::SysSecAudioPrivacy),
        "CONTROLE DE ÁUDIO E PRIVACIDADE"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::GamingEnableDnd),
        "Enable Do Not Disturb"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::GamingEnableDnd),
        "Activar No Molestar"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::GamingEnableDnd),
        "Ativar Não Perturbe"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::QuickGamingMode),
        "Gaming mode"
    );
    assert_eq!(
        tr_for(ResolvedLang::Es, TextKey::QuickGamingMode),
        "Modo Gaming"
    );
    assert_eq!(
        tr_for(ResolvedLang::Pt, TextKey::AudioSectionOutput),
        "SAÍDA (OUTPUT)"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::NotifHistoryTitle),
        "NOTIFICATIONS"
    );
}

#[test]
fn visualizer_and_polkit_keys_localize_cleanly_in_en_es_pt() {
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::MediaVisualizer),
        "Widget [ MUSIC ] visualizer (cava)"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::MediaVisualizer),
        "Visualizador [ MUSIC ] (cava)"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::MediaVisualizer),
        "Visualizador [ MUSIC ] (cava)"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::MediaVisualizerBars),
        "Visualizer bars"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::MediaVisualizerBars),
        "Barras visualizador"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::MediaVisualizerBars),
        "Barras do visualizador"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::MediaVisualizerFps),
        "Visualizer FPS"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::SysPolkitAgent),
        "Polkit TUI agent"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::SysPolkitAgent),
        "Agente Polkit TUI"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::SysPolkitAgent),
        "Agente Polkit TUI"
    );

    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::PolkitTitle),
        "AUTHENTICATION"
    );
    assert_eq!(
        tr_for(ResolvedLang::Es, TextKey::PolkitTitle),
        "AUTENTICACIÓN"
    );
    assert_eq!(
        tr_for(ResolvedLang::Pt, TextKey::PolkitTitle),
        "AUTENTICAÇÃO"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::PolkitAuthenticate),
        "[AUTHENTICATE]"
    );
    assert_eq!(
        tr_for(ResolvedLang::Es, TextKey::PolkitAuthenticate),
        "[AUTENTICAR]"
    );
    assert_eq!(
        tr_for(ResolvedLang::Pt, TextKey::PolkitAuthenticate),
        "[AUTENTICAR]"
    );
    assert_eq!(tr_for(ResolvedLang::En, TextKey::PolkitCancel), "[CANCEL]");
    assert_eq!(
        tr_for(ResolvedLang::Es, TextKey::PolkitCancel),
        "[CANCELAR]"
    );
    assert_eq!(
        tr_for(ResolvedLang::Pt, TextKey::PolkitCancel),
        "[CANCELAR]"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::PolkitPassword),
        "Password"
    );
    assert_eq!(
        tr_for(ResolvedLang::Es, TextKey::PolkitPassword),
        "Contraseña"
    );
    assert_eq!(tr_for(ResolvedLang::Pt, TextKey::PolkitPassword), "Senha");
}

#[test]
fn extras_bar_visualizer_i18n_and_greeter_default_enabled() {
    assert_eq!(tr_for(ResolvedLang::En, TextKey::TabExtras), "9:EXTRAS");
    assert_eq!(tr_for(ResolvedLang::Es, TextKey::TabExtras), "9:EXTRAS");
    assert_eq!(tr_for(ResolvedLang::Pt, TextKey::TabExtras), "9:EXTRAS");

    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::MediaVisualizerInBar),
        "Bar visualizer"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::MediaVisualizerInBar),
        "Visualizador en barra"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::MediaVisualizerInBar),
        "Visualizador na barra"
    );

    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::ExtrasBtnInstall),
        "[INSTALL]"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::ExtrasBtnInstall),
        "[INSTALAR]"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::ExtrasBtnInstall),
        "[INSTALAR]"
    );

    assert_eq!(
        tr_settings_for(ResolvedLang::En, SettingsKey::ExtrasStatusInstalled),
        "[INSTALLED]"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Es, SettingsKey::ExtrasStatusInstalled),
        "[INSTALADO]"
    );
    assert_eq!(
        tr_settings_for(ResolvedLang::Pt, SettingsKey::ExtrasStatusInstalled),
        "[INSTALADO]"
    );

    // Greeter is enabled by default (not an optional extra).
    assert!(crate::config::Config::default().greeter.enabled);
}

#[test]
fn launcher_and_notifications_keys_have_no_spanish_in_english() {
    let keys = [
        TextKey::EmptyMatches,
        TextKey::EmptyIpc,
        TextKey::EmptyClip,
        TextKey::LauncherFooterApps,
        TextKey::LauncherFooterAscii,
        TextKey::LauncherFooterClip,
        TextKey::LauncherCalcPlaceholder,
        TextKey::LauncherCalcCopyHint,
        TextKey::LauncherShellPlaceholder,
        TextKey::LauncherShellRunPrefix,
        TextKey::LauncherWebPlaceholder,
        TextKey::LauncherWebSearchPrefix,
        TextKey::LauncherIpcRun,
        TextKey::CalcErrInvalidExpr,
        TextKey::CalcErrOutOfRange,
        TextKey::CalcErrTooDeep,
        TextKey::CalcErrDivZero,
        TextKey::CalcErrModZero,
        TextKey::CalcErrUndefPower,
        TextKey::CalcErrMissingParen,
        TextKey::CalcErrIncomplete,
        TextKey::CalcErrInvalidChar,
        TextKey::CalcErrInvalidNumber,
        TextKey::CalcErrInvalidIdent,
        TextKey::CalcErrNegativeSqrt,
        TextKey::CalcErrUnknownFn,
        TextKey::CalcErrUnknownConst,
        TextKey::NotifHeaderNormal,
        TextKey::NotifHeaderAction,
        TextKey::NotifHeaderUrgent,
        TextKey::NotifCopied,
        TextKey::NotifWlCopyUnavailable,
        TextKey::NotifHistoryTitle,
        TextKey::NotifHistoryInMemory,
        TextKey::NotifHistoryClearAll,
        TextKey::NotifHistoryEmpty,
        TextKey::NotifHistoryFooterHint,
        TextKey::IpcDescSettings,
        TextKey::IpcDescApps,
        TextKey::IpcDescMonitors,
        TextKey::IpcDescKeybinds,
        TextKey::IpcDescGallery,
        TextKey::IpcDescQuick,
        TextKey::IpcDescPaletteToggle,
        TextKey::IpcDescPaletteLight,
        TextKey::IpcDescPaletteDark,
        TextKey::IpcDescPaletteRefresh,
        TextKey::IpcDescDndToggle,
        TextKey::IpcDescCaffeineToggle,
        TextKey::IpcDescWifiToggle,
        TextKey::IpcDescBluetoothToggle,
        TextKey::IpcDescBarToggle,
        TextKey::IpcDescCapUi,
        TextKey::IpcDescRecToggle,
        TextKey::IpcDescCalendar,
        TextKey::IpcDescAudio,
        TextKey::IpcDescMetrics,
        TextKey::IpcDescMedia,
        TextKey::IpcDescLyrics,
        TextKey::IpcDescPowerProfileToggle,
        TextKey::IpcDescWeatherRefresh,
        TextKey::IpcDescWidgetShowAll,
        TextKey::IpcDescWidgetHideAll,
        TextKey::IpcDescLock,
        TextKey::IpcDescPower,
        TextKey::IpcDescReload,
        TextKey::IpcDescClipClear,
        TextKey::IpcDescNotificationsClear,
        TextKey::IpcDescQuit,
    ];
    let spanish_markers = [
        "ABRIR",
        "COPIAR",
        "CERRAR",
        "ACCIÓN",
        "Escribe",
        "expresión",
        "coincidencias",
        "Ejecutar",
        "Buscar",
        "comando",
        "Comando",
        "División",
        "Módulo",
        "Potencia",
        "Falta",
        "Expresión",
        "Carácter",
        "Número",
        "Identificador",
        "Raíz",
        "Función",
        "Constante",
        "Copiado",
        "portapapeles",
        "disponible",
        "Mostrar",
        "Ocultar",
        "Abrir",
        "Limpiar",
        "Salir",
        "Bloquear",
        "Recargar",
        "Sin historial",
    ];
    for key in keys {
        let en = tr_for(ResolvedLang::En, key);
        assert!(!en.is_empty(), "TextKey::{key:?} must not be empty in En");
        for marker in spanish_markers {
            assert!(
                !en.contains(marker),
                "TextKey::{key:?} in En contains Spanish `{marker}`: `{en}`"
            );
        }
    }
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::LauncherFooterApps),
        "TAB ASCII  ENTER OPEN  = CALC  : CMD  ESC"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::LauncherFooterClip),
        "TAB APPS  ENTER COPY  ESC CLOSE"
    );
    assert_eq!(
        tr_for(ResolvedLang::En, TextKey::NotifHeaderAction),
        "NOTIF · ACTION"
    );
}
