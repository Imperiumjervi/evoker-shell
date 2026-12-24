//! Exhaustive Settings tab translations (tabs 5..7) for `es`, `en`, `pt`, `fr`, `de`, `it`.

use super::ResolvedLang;
use super::settings_catalog::SettingsKey;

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

#[must_use]
#[allow(clippy::too_many_lines)]
pub(super) const fn tr_settings_ext(lang: ResolvedLang, key: SettingsKey) -> &'static str {
    use SettingsKey as K;
    match key {
        K::WidgetAiProvider => s1!(
            lang,
            "IA: proveedor",
            "AI: provider",
            "IA: provedor",
            "IA : fournisseur",
            "KI: Anbieter",
            "IA: provider"
        ),
        K::WidgetAiModel => s1!(
            lang,
            "IA: modelo",
            "AI: model",
            "IA: modelo",
            "IA : modèle",
            "KI: Modell",
            "IA: modello"
        ),
        K::WidgetAiApiKey => s1!(
            lang,
            "IA: API key",
            "AI: API key",
            "IA: chave API",
            "IA : clé API",
            "KI: API-Schlüssel",
            "IA: API key"
        ),
        K::IdleAutoLock => s1!(
            lang,
            "Bloqueo automático",
            "Auto lock",
            "Bloqueio automático",
            "Verrouillage auto",
            "Auto-Sperre",
            "Blocco automatico"
        ),
        K::IdleDpms => s1!(
            lang,
            "Apagar pantalla (DPMS)",
            "Screen off (DPMS)",
            "Desligar tela (DPMS)",
            "Éteindre écran (DPMS)",
            "Bildschirm aus (DPMS)",
            "Spegni schermo (DPMS)"
        ),
        K::IdleSuspend => s1!(
            lang,
            "Suspensión automática",
            "Auto suspend",
            "Suspensão automática",
            "Veille automatique",
            "Auto-Bereitschaft",
            "Sospensione auto"
        ),
        K::IdleLockBeforeSleep => s1!(
            lang,
            "Bloquear antes de suspender",
            "Lock before sleep",
            "Bloquear antes de suspender",
            "Verrouiller avant veille",
            "Vor Ruhezustand sperren",
            "Blocca prima di sospendere"
        ),
        K::IdleNightLight => s1!(
            lang,
            "Descanso visual (filtro cálido)",
            "Night light (warm filter)",
            "Luz noturna (filtro quente)",
            "Mode nuit (filtre chaud)",
            "Nachtlicht (Warmfilter)",
            "Luce notturna (filtro caldo)"
        ),
        K::IdleColorTemp => s1!(
            lang,
            "Temperatura de color",
            "Color temperature",
            "Temperatura de cor",
            "Température de couleur",
            "Farbtemperatur",
            "Temperatura colore"
        ),
        K::IdleNightLightNote => s1!(
            lang,
            "Descanso visual nativo Wayland (2500-6000 K; menor K = más cálido).",
            "Native Wayland night light (2500-6000 K; lower K = warmer).",
            "Luz noturna nativa Wayland (2500-6000 K; menor K = mais quente).",
            "Mode nuit natif Wayland (2500-6000 K ; K bas = plus chaud).",
            "Natives Wayland-Nachtlicht (2500-6000 K; niedriger = wärmer).",
            "Luce notturna nativa Wayland (2500-6000 K; K basso = più caldo)."
        ),
        K::EffBarsOpacity => s1!(
            lang,
            "Opacidad de barras",
            "Bars opacity",
            "Opacidade das barras",
            "Opacité des barres",
            "Leisten-Deckkraft",
            "Opacità barre"
        ),
        K::EffPopupsOpacity => s1!(
            lang,
            "Opacidad de menús y popups",
            "Menus & popups opacity",
            "Opacidade de menus e popups",
            "Opacité menus et popups",
            "Menü- & Popup-Deckkraft",
            "Opacità menu e popup"
        ),
        K::EffWidgetsOpacity => s1!(
            lang,
            "Opacidad de widgets",
            "Widgets opacity",
            "Opacidade dos widgets",
            "Opacité des widgets",
            "Widget-Deckkraft",
            "Opacità widget"
        ),
        K::EffPreserveText => s1!(
            lang,
            "Mantener texto nítido",
            "Keep text crisp",
            "Manter texto nítido",
            "Garder le texte net",
            "Text scharf halten",
            "Mantieni testo nitido"
        ),
        K::EffCompositorBlur => s1!(
            lang,
            "Blur del compositor (Niri)",
            "Compositor blur (Niri)",
            "Desfoque do compositor (Niri)",
            "Flou du compositeur (Niri)",
            "Compositor-Unschärfe (Niri)",
            "Sfocatura compositor (Niri)"
        ),
        K::EffBlurXray => s1!(
            lang,
            "Blur transparente (xray)",
            "Transparent blur (xray)",
            "Desfoque transparente (xray)",
            "Flou transparent (xray)",
            "Transparenter Blur (xray)",
            "Sfocatura trasparente (xray)"
        ),
        K::EffBlurNoise => s1!(
            lang,
            "Ruido del blur",
            "Blur noise",
            "Ruído do desfoque",
            "Bruit du flou",
            "Blur-Rauschen",
            "Rumore sfocatura"
        ),
        K::EffBlurSaturation => s1!(
            lang,
            "Saturación del blur",
            "Blur saturation",
            "Saturação do desfoque",
            "Saturation du flou",
            "Blur-Sättigung",
            "Saturazione sfocatura"
        ),
        K::EffLiveWallpaper => s1!(
            lang,
            "Fondo vivo animado",
            "Animated live wallpaper",
            "Papel de parede animado",
            "Fond d'écran animé",
            "Animiertes Live-Wallpaper",
            "Sfondo animato live"
        ),
        K::EffLiveFps => s1!(
            lang,
            "FPS de fondo vivo",
            "Live wallpaper FPS",
            "FPS do fundo animado",
            "FPS fond animé",
            "Live-Wallpaper FPS",
            "FPS sfondo animato"
        ),
        K::EffLiveQuality => s1!(
            lang,
            "Calidad fondo vivo",
            "Live wallpaper quality",
            "Qualidade fundo animado",
            "Qualité fond animé",
            "Live-Wallpaper Qualität",
            "Qualità sfondo animato"
        ),
        K::EffLiveNote => s1!(
            lang,
            "50-75% escala en GPU (menos CPU/RAM) · OFF pausa en póster (0% CPU)",
            "50-75% scales on GPU (lower CPU/RAM) · OFF pauses on poster (0% CPU)",
            "50-75% escala na GPU (menos CPU/RAM) · OFF pausa no pôster (0% CPU)",
            "50-75% sur GPU (moins CPU/RAM) · OFF met en pause sur poster (0% CPU)",
            "50-75% GPU-Skalierung (weniger CPU/RAM) · AUS pausiert (0% CPU)",
            "50-75% scala su GPU (meno CPU/RAM) · OFF pausa su poster (0% CPU)"
        ),
        K::QualEco => s1!(lang, "eco", "eco", "eco", "éco", "Öko", "eco"),
        K::QualBalanced => s1!(
            lang,
            "equilibrado",
            "balanced",
            "equilibrado",
            "équilibré",
            "ausgegl.",
            "bilanciato"
        ),
        K::QualNative => s1!(
            lang, "nativo", "native", "nativo", "natif", "nativ", "nativo"
        ),
        K::SysMasterToggle => s1!(
            lang,
            "Gestor de sistema Niri (niri-system.kdl)",
            "Niri system manager (niri-system.kdl)",
            "Gestor de sistema Niri (niri-system.kdl)",
            "Gestionnaire Niri (niri-system.kdl)",
            "Niri-Systemmanager (niri-system.kdl)",
            "Gestore sistema Niri (niri-system.kdl)"
        ),
        K::SysSecWindows => s1!(
            lang,
            "VENTANAS DEDICADAS",
            "DEDICATED WINDOWS",
            "JANELAS DEDICADAS",
            "FENÊTRES DÉDIÉES",
            "EIGENE FENSTER",
            "FINESTRE DEDICATE"
        ),
        K::SysMonitors => s1!(
            lang,
            "Gestor de monitores",
            "Monitor manager",
            "Gestor de monitores",
            "Moniteurs",
            "Monitor-Manager",
            "Gestore monitor"
        ),
        K::SysKeybinds => s1!(
            lang,
            "Atajos y ventanas",
            "Shortcuts & windows",
            "Atalhos e janelas",
            "Raccourcis & fenêtres",
            "Tastenkürzel & Fenster",
            "Scorciatoie e finestre"
        ),
        K::SysBtnOpen => s1!(
            lang,
            "[ABRIR]",
            "[OPEN]",
            "[ABRIR]",
            "[OUVRIR]",
            "[ÖFFNEN]",
            "[APRI]"
        ),
        K::SysSecPointer => s1!(
            lang,
            "RATÓN Y TOUCHPAD",
            "MOUSE & TOUCHPAD",
            "MOUSE E TOUCHPAD",
            "SOURIS ET PAVÉ TACTILE",
            "MAUS & TOUCHPAD",
            "MOUSE E TOUCHPAD"
        ),
        K::SysMouseSpeed => s1!(
            lang,
            "Vel. ratón",
            "Mouse speed",
            "Vel. mouse",
            "Vit. souris",
            "Mausgeschw.",
            "Vel. mouse"
        ),
        K::SysMouseProfile => s1!(
            lang,
            "Perfil ratón",
            "Mouse profile",
            "Perfil mouse",
            "Profil souris",
            "Mausprofil",
            "Profilo mouse"
        ),
        K::SysMouseProfileFlat => s1!(lang, "plano", "flat", "plano", "plat", "flach", "piatto"),
        K::SysMouseProfileAdaptive => s1!(
            lang,
            "adaptativo",
            "adaptive",
            "adaptativo",
            "adaptatif",
            "adaptiv",
            "adattivo"
        ),
        K::SysMouseScroll => s1!(
            lang,
            "Scroll ratón",
            "Mouse scroll",
            "Rolagem mouse",
            "Défil. souris",
            "Maus-Scroll",
            "Scroll mouse"
        ),
        K::SysScrollNatural => s1!(
            lang,
            "natural",
            "natural",
            "natural",
            "naturel",
            "natürlich",
            "naturale"
        ),
        K::SysScrollNormal => s1!(
            lang, "normal", "normal", "normal", "normal", "normal", "normale"
        ),
        K::SysFocusFollowsMouse => s1!(
            lang,
            "Foco al pasar",
            "Focus follows mouse",
            "Foco segue mouse",
            "Focus suit souris",
            "Fokus folgt Maus",
            "Focus segue mouse"
        ),
        K::SysTouchpadSpeed => s1!(
            lang,
            "Vel. touchpad",
            "Touchpad speed",
            "Vel. touchpad",
            "Vit. touchpad",
            "Touchpad-Geschw.",
            "Vel. touchpad"
        ),
        K::SysTouchpadTap => s1!(
            lang,
            "Touchpad tap",
            "Touchpad tap",
            "Toque touchpad",
            "Tap touchpad",
            "Touchpad-Tippen",
            "Tocco touchpad"
        ),
        K::SysTouchpadNaturalScroll => s1!(
            lang,
            "Scroll natural en touchpad",
            "Touchpad natural scroll",
            "Rolagem natural no touchpad",
            "Défilement naturel touchpad",
            "Natürliches Touchpad-Scrollen",
            "Scroll naturale touchpad"
        ),
        K::SysSecKeyboard => s1!(
            lang, "TECLADO", "KEYBOARD", "TECLADO", "CLAVIER", "TASTATUR", "TASTIERA"
        ),
        K::SysKeyboardLayout => s1!(
            lang,
            "Distribución de teclado (XKB)",
            "Keyboard layout (XKB)",
            "Layout de teclado (XKB)",
            "Disposition clavier (XKB)",
            "Tastaturlayout (XKB)",
            "Layout tastiera (XKB)"
        ),
        K::SysRepeatDelay => s1!(
            lang,
            "Retardo tecla",
            "Repeat delay",
            "Atraso tecla",
            "Délai répét.",
            "Tastenverzög.",
            "Ritardo tasto"
        ),
        K::SysRepeatRate => s1!(
            lang,
            "Vel. repetición",
            "Repeat rate",
            "Taxa repet.",
            "Vitesse répét.",
            "Wiederholrate",
            "Freq. ripetiz."
        ),
        K::BannerLivePreview => s1!(
            lang,
            "Vista previa en vivo · Ctrl+S o Guardar para persistir",
            "Live preview · Ctrl+S or Save to persist",
            "Prévia ao vivo · Ctrl+S ou Salvar para manter",
            "Aperçu en direct · Ctrl+S ou Enreg. pour garder",
            "Live-Vorschau · Strg+S oder Speichern zum Sichern",
            "Anteprima live · Ctrl+S o Salva per confermare"
        ),
        _ => "",
    }
}
