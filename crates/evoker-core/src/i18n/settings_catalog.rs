//! Exhaustive compile-time translations for all Settings tabs (`2:BARS` .. `7:SYSTEM`)
//! across `es`, `en`, `pt`, `fr`, `de`, `it` (delegates `ru`/`pl`/`nl`/`tr`/`ja`/`zh` to `settings_catalog_intl`).

use super::ResolvedLang;
use super::settings_catalog_intl::tr_settings_intl;

/// Typed translation keys for Settings tabs 2..7, enum labels, and live-preview banners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsKey {
    // 2:BARS rows & headers
    BarLayout,
    BarStyle,
    BarHeight,
    BarRailWidth,
    BarMarginX,
    BarMarginY,
    BarModuleGap,
    BarPaddingX,
    BarCompactWidth,
    BarBorderWidth,
    BarAlwaysVisible,
    BarShowBorder,
    BarAccentBorder,
    BarShowDate,
    BarRailCompact,
    BarTopModulesHeader,
    BarBottomModulesHeader,
    // Layout values
    LayoutEdge,
    LayoutFloating,
    LayoutCompact,
    LayoutTopOnly,
    LayoutBottomOnly,
    LayoutLeftRail,
    LayoutRightRail,
    LayoutCustom,
    // Style values
    StyleModern,
    StyleClassic,
    // Bar module chips
    ModWorkspaces,
    ModApps,
    ModClock,
    ModBattery,
    ModLauncher,
    ModMetrics,
    ModVolume,
    ModTray,
    ModPowerProfile,
    ModPower,
    // 3:WIDGETS
    WidgetPomodoro,
    WidgetNotes,
    WidgetPing,
    WidgetNowPlaying,
    WidgetClock,
    WidgetSystem,
    WidgetWeather,
    WidgetCalendar,
    WidgetClipboard,
    WidgetAi,
    WidgetPomoWork,
    WidgetPomoBreak,
    WidgetPingHost,
    WidgetPingInterval,
    WidgetAiProvider,
    WidgetAiModel,
    WidgetAiApiKey,
    // 4:CAPTURE
    CapRecDir,
    CapRecAudio,
    CapRecRemux,
    RecAudioNone,
    RecAudioSystem,
    RecAudioMic,
    // 5:IDLE / POWER
    IdleAutoLock,
    IdleDpms,
    IdleSuspend,
    IdleLockBeforeSleep,
    IdleNightLight,
    IdleColorTemp,
    IdleNightLightNote,
    // 6:EFFECTS
    EffBarsOpacity,
    EffPopupsOpacity,
    EffWidgetsOpacity,
    EffPreserveText,
    EffCompositorBlur,
    EffBlurXray,
    EffBlurNoise,
    EffBlurSaturation,
    EffLiveWallpaper,
    EffLiveFps,
    EffLiveQuality,
    EffLiveNote,
    QualEco,
    QualBalanced,
    QualNative,
    // 7:SYSTEM
    SysMasterToggle,
    SysSecWindows,
    SysMonitors,
    SysKeybinds,
    SysBtnOpen,
    SysSecPointer,
    SysMouseSpeed,
    SysMouseProfile,
    SysMouseProfileFlat,
    SysMouseProfileAdaptive,
    SysMouseScroll,
    SysScrollNatural,
    SysScrollNormal,
    SysFocusFollowsMouse,
    SysTouchpadSpeed,
    SysTouchpadTap,
    SysTouchpadNaturalScroll,
    SysSecKeyboard,
    SysKeyboardLayout,
    SysRepeatDelay,
    SysRepeatRate,
    // Live preview banner
    BannerLivePreview,
}

macro_rules! s1 {
    ($lang:expr, $es:expr, $en:expr, $pt:expr, $fr:expr, $de:expr, $it:expr) => {
        match $lang {
            ResolvedLang::Es => $es,
            ResolvedLang::En => $en,
            ResolvedLang::Pt => $pt,
            ResolvedLang::Fr => $fr,
            ResolvedLang::De => $de,
            ResolvedLang::It => $it,
            _ => "",
        }
    };
}

/// Looks up a Settings translation in the currently active language.
#[must_use]
pub fn tr_settings(key: SettingsKey) -> &'static str {
    tr_settings_for(super::active_lang(), key)
}

/// Returns the static Settings translation for `key` in `lang`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub const fn tr_settings_for(lang: ResolvedLang, key: SettingsKey) -> &'static str {
    if !matches!(
        lang,
        ResolvedLang::Es
            | ResolvedLang::En
            | ResolvedLang::Pt
            | ResolvedLang::Fr
            | ResolvedLang::De
            | ResolvedLang::It
    ) {
        return tr_settings_intl(lang, key);
    }
    use SettingsKey as K;
    match key {
        K::BarLayout => s1!(
            lang,
            "Diseño de barras",
            "Bar layout",
            "Layout das barras",
            "Disposition barres",
            "Leisten-Layout",
            "Layout barre"
        ),
        K::BarStyle => s1!(
            lang,
            "Estilo de barras",
            "Bar style",
            "Estilo das barras",
            "Style des barres",
            "Leisten-Stil",
            "Stile barre"
        ),
        K::BarHeight => s1!(
            lang,
            "Altura barras",
            "Bar height",
            "Altura barras",
            "Hauteur barres",
            "Leistenhöhe",
            "Altezza barre"
        ),
        K::BarRailWidth => s1!(
            lang,
            "Ancho lateral",
            "Rail width",
            "Largura lateral",
            "Largeur latérale",
            "Seitenbreite",
            "Larghezza rail"
        ),
        K::BarMarginX => s1!(
            lang,
            "Margen horiz.",
            "Horiz. margin",
            "Margem horiz.",
            "Marge horiz.",
            "Horiz. Rand",
            "Margine oriz."
        ),
        K::BarMarginY => s1!(
            lang,
            "Margen vert.",
            "Vert. margin",
            "Margem vert.",
            "Marge vert.",
            "Vert. Rand",
            "Margine vert."
        ),
        K::BarModuleGap => s1!(
            lang,
            "Espacio mód.",
            "Module gap",
            "Espaço mód.",
            "Écart modules",
            "Modulabstand",
            "Spazio moduli"
        ),
        K::BarPaddingX => s1!(
            lang,
            "Relleno int.",
            "Inner padding",
            "Preench. int.",
            "Marge interne",
            "Innenabstand",
            "Padding int."
        ),
        K::BarCompactWidth => s1!(
            lang,
            "Ancho compacto",
            "Compact width",
            "Larg. compacta",
            "Larg. compacte",
            "Kompaktbreite",
            "Largh. compatta"
        ),
        K::BarBorderWidth => s1!(
            lang,
            "Grosor borde",
            "Border width",
            "Espess. borda",
            "Épais. bordure",
            "Rahmenbreite",
            "Spessore bordo"
        ),
        K::BarAlwaysVisible => s1!(
            lang,
            "Siempre visibles",
            "Always visible",
            "Sempre visíveis",
            "Toujours visibles",
            "Immer sichtbar",
            "Sempre visibili"
        ),
        K::BarShowBorder => s1!(
            lang,
            "Borde exterior",
            "Outer border",
            "Borda externa",
            "Bordure externe",
            "Außenrahmen",
            "Bordo esterno"
        ),
        K::BarAccentBorder => s1!(
            lang,
            "Borde en acento",
            "Accent border",
            "Borda em acento",
            "Bordure accent",
            "Akzentrahmen",
            "Bordo accento"
        ),
        K::BarShowDate => s1!(
            lang,
            "Fecha en reloj",
            "Date in clock",
            "Data no relógio",
            "Date dans horloge",
            "Datum in Uhr",
            "Data in orologio"
        ),
        K::BarRailCompact => s1!(
            lang,
            "Modo compacto en barra lateral",
            "Compact side rail mode",
            "Modo compacto na barra lateral",
            "Mode compact barre latérale",
            "Kompaktmodus Seitenleiste",
            "Modalità compatta barra laterale"
        ),
        K::BarTopModulesHeader => s1!(
            lang,
            "Barra superior / lateral (módulos):",
            "Top / side bar (modules):",
            "Barra superior / lateral (módulos):",
            "Barre supérieure / latérale (modules) :",
            "Obere / Seitenleiste (Module):",
            "Barra superiore / laterale (moduli):"
        ),
        K::BarBottomModulesHeader => s1!(
            lang,
            "Barra inferior / lateral (módulos):",
            "Bottom / side bar (modules):",
            "Barra inferior / lateral (módulos):",
            "Barre inférieure / latérale (modules) :",
            "Untere / Seitenleiste (Module):",
            "Barra inferiore / laterale (moduli):"
        ),
        K::LayoutEdge => s1!(
            lang,
            "borde completo",
            "full edge",
            "borda completa",
            "bord complet",
            "vollflächig",
            "bordo completo"
        ),
        K::LayoutFloating => s1!(
            lang,
            "flotante",
            "floating",
            "flutuante",
            "flottante",
            "schwebend",
            "flottante"
        ),
        K::LayoutCompact => s1!(
            lang,
            "compacto centrado",
            "centered compact",
            "compacto central",
            "compact centré",
            "kompakt zentriert",
            "compatto centrato"
        ),
        K::LayoutTopOnly => s1!(
            lang,
            "solo superior",
            "top only",
            "apenas superior",
            "haut seul",
            "nur oben",
            "solo superiore"
        ),
        K::LayoutBottomOnly => s1!(
            lang,
            "solo inferior",
            "bottom only",
            "apenas inferior",
            "bas seul",
            "nur unten",
            "solo inferiore"
        ),
        K::LayoutLeftRail => s1!(
            lang,
            "lateral izquierdo",
            "left rail",
            "lateral esquerdo",
            "rail gauche",
            "linke Leiste",
            "barra sinistra"
        ),
        K::LayoutRightRail => s1!(
            lang,
            "lateral derecho",
            "right rail",
            "lateral direito",
            "rail droit",
            "rechte Leiste",
            "barra destra"
        ),
        K::LayoutCustom => s1!(
            lang,
            "personalizado",
            "custom",
            "personalizado",
            "personnalisé",
            "benutzerdef.",
            "personalizzato"
        ),
        K::StyleModern => s1!(
            lang,
            "moderno (sin cuadros)",
            "modern (borderless)",
            "moderno (sem caixas)",
            "moderne (sans cadres)",
            "modern (rahmenlos)",
            "moderno (senza riquadri)"
        ),
        K::StyleClassic => s1!(
            lang,
            "clásico (con cuadros)",
            "classic (boxed)",
            "clássico (com caixas)",
            "classique (encadré)",
            "klassisch (gerahmt)",
            "classico (riquadrato)"
        ),
        K::ModWorkspaces => s1!(
            lang,
            "espacios",
            "workspaces",
            "espaços",
            "espaces",
            "Flächen",
            "spazi"
        ),
        K::ModApps => s1!(lang, "apps", "apps", "apps", "apps", "Apps", "app"),
        K::ModClock => s1!(
            lang, "reloj", "clock", "relógio", "horloge", "Uhr", "orologio"
        ),
        K::ModBattery => s1!(
            lang, "batería", "battery", "bateria", "batterie", "Akku", "batteria"
        ),
        K::ModLauncher => s1!(
            lang,
            "lanzador",
            "launcher",
            "lançador",
            "lanceur",
            "Starter",
            "launcher"
        ),
        K::ModMetrics => s1!(
            lang,
            "métricas",
            "metrics",
            "métricas",
            "métriques",
            "Metriken",
            "metriche"
        ),
        K::ModVolume => s1!(
            lang, "volumen", "volume", "volume", "volume", "Lautst.", "volume"
        ),
        K::ModTray => s1!(lang, "bandeja", "tray", "bandeja", "tray", "Tray", "tray"),
        K::ModPowerProfile => s1!(
            lang, "energía", "power", "energia", "énergie", "Energie", "energia"
        ),
        K::ModPower => s1!(
            lang, "apagado", "session", "desligar", "session", "Aussch.", "spegni"
        ),
        K::WidgetPomodoro => s1!(
            lang, "Pomodoro", "Pomodoro", "Pomodoro", "Pomodoro", "Pomodoro", "Pomodoro"
        ),
        K::WidgetNotes => s1!(lang, "Notas", "Notes", "Notas", "Notes", "Notizen", "Note"),
        K::WidgetPing => s1!(
            lang,
            "Ping de red",
            "Network ping",
            "Ping de rede",
            "Ping réseau",
            "Netzwerk-Ping",
            "Ping di rete"
        ),
        K::WidgetNowPlaying => s1!(
            lang,
            "Música (MPRIS)",
            "Music (MPRIS)",
            "Música (MPRIS)",
            "Musique (MPRIS)",
            "Musik (MPRIS)",
            "Musica (MPRIS)"
        ),
        K::WidgetClock => s1!(
            lang,
            "Reloj minimalista",
            "Minimal clock",
            "Relógio minimalista",
            "Horloge minimale",
            "Minimal-Uhr",
            "Orologio minimale"
        ),
        K::WidgetSystem => s1!(
            lang,
            "Monitor de sistema",
            "System monitor",
            "Monitor de sistema",
            "Moniteur système",
            "Systemmonitor",
            "Monitor sistema"
        ),
        K::WidgetWeather => s1!(
            lang, "Clima", "Weather", "Clima", "Météo", "Wetter", "Meteo"
        ),
        K::WidgetCalendar => s1!(
            lang,
            "Calendario",
            "Calendar",
            "Calendário",
            "Calendrier",
            "Kalender",
            "Calendario"
        ),
        K::WidgetClipboard => s1!(
            lang,
            "Portapapeles",
            "Clipboard",
            "Área de transf.",
            "Presse-papiers",
            "Zwischenablage",
            "Appunti"
        ),
        K::WidgetAi => s1!(
            lang,
            "Asistente IA",
            "AI Assistant",
            "Assistente IA",
            "Assistant IA",
            "KI-Assistent",
            "Assistente IA"
        ),
        K::WidgetPomoWork => s1!(
            lang,
            "Pomodoro: tiempo de enfoque",
            "Pomodoro: focus duration",
            "Pomodoro: tempo de foco",
            "Pomodoro : durée focus",
            "Pomodoro: Fokuszeit",
            "Pomodoro: durata focus"
        ),
        K::WidgetPomoBreak => s1!(
            lang,
            "Pomodoro: tiempo de descanso",
            "Pomodoro: break duration",
            "Pomodoro: tempo de pausa",
            "Pomodoro : durée pause",
            "Pomodoro: Pausenzeit",
            "Pomodoro: durata pausa"
        ),
        K::WidgetPingHost => s1!(
            lang,
            "Ping: servidor / IP",
            "Ping: host / IP",
            "Ping: servidor / IP",
            "Ping : hôte / IP",
            "Ping: Server / IP",
            "Ping: host / IP"
        ),
        K::WidgetPingInterval => s1!(
            lang,
            "Ping: intervalo de sondeo",
            "Ping: probe interval",
            "Ping: intervalo de ping",
            "Ping : intervalle",
            "Ping: Abfrageintervall",
            "Ping: intervallo"
        ),
        K::CapRecDir => s1!(
            lang,
            "Carpeta de grabaciones",
            "Recordings folder",
            "Pasta de gravações",
            "Dossier d'enregistrements",
            "Aufnahmeordner",
            "Cartella registrazioni"
        ),
        K::CapRecAudio => s1!(
            lang,
            "Audio de grabación",
            "Recording audio",
            "Áudio da gravação",
            "Audio d'enregistrement",
            "Aufnahme-Audio",
            "Audio registrazione"
        ),
        K::CapRecRemux => s1!(
            lang,
            "Convertir a MP4 al terminar",
            "Remux to MP4 when done",
            "Converter para MP4 ao finalizar",
            "Convertir en MP4 à la fin",
            "Nach Aufnahme in MP4 umwandeln",
            "Converti in MP4 al termine"
        ),
        K::RecAudioNone => s1!(
            lang, "ninguno", "none", "nenhum", "aucun", "keins", "nessuno"
        ),
        K::RecAudioSystem => s1!(
            lang, "sistema", "system", "sistema", "système", "System", "sistema"
        ),
        K::RecAudioMic => s1!(
            lang,
            "micrófono",
            "microphone",
            "microfone",
            "microphone",
            "Mikrofon",
            "microfono"
        ),
        _ => super::settings_catalog_ext::tr_settings_ext(lang, key),
    }
}
