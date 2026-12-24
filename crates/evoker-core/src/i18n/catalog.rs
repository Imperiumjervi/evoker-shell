//! Exhaustive compile-time string catalog for all 6 supported languages
//! (`es`, `en`, `pt`, `fr`, `de`, `it`).

use super::ResolvedLang;
use super::catalog_intl::tr_intl;

/// Typed UI translation keys. Every key has an explicit entry for all 6 languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKey {
    // Settings header & tabs
    SettingsTitle,
    TabGeneral,
    TabBars,
    TabWidgets,
    TabCapture,
    TabIdle,
    TabEffects,
    TabSystem,
    HintEditing,
    HintModified,
    HintDefault,
    BtnSaveApply,
    BtnDiscard,
    BtnClose,
    BannerSaved,
    BannerDiscarded,
    BannerPaletteRefreshed,

    // Settings General rows
    RowWallpaperDir,
    RowPaletteMode,
    RowPaletteScheme,
    RowPaletteProfile,
    RowRefreshPalette,
    BtnRefreshPalette,
    RowFontPrimary,
    RowFontSize,
    RowAnimations,
    RowTerminal,
    RowLockOnStartup,
    RowLanguage,
    RowThemedApps,
    BtnOpenWindow,

    // Palette / animation enum labels
    ValAuto,
    ValFixed,
    ValLight,
    ValDark,
    ValVivid,
    ValWide,
    ValMonochrome,
    ValShort,
    ValOff,

    // Quick Panel
    QuickPanelTitle,
    QuickDnd,
    QuickCaffeine,
    QuickTheme,
    QuickNightLight,
    QuickThemedApps,
    QuickPowerProfile,
    QuickOpen,
    QuickPowerOff,
    ProfileSaver,
    ProfileBalanced,
    ProfilePerformance,

    // Themed Apps modal
    AppsTitle,
    AppsSubtitle,
    AppsEnableAll,
    AppsDisableAll,
    AppsClose,
    AppsActiveCounter,
    AppsTileFastfetch,
    AppsTileFastfetchLogo,
    AppsTileNvim,
    AppsTileRmpc,
    AppsTileLazygit,
    AppsTileYazi,
    AppsTileBtop,
    AppsTileTerminals,
    AppsTileGtk,
    AppsTileDesktop,

    // Power Menu
    PowerTitle,
    PowerLock,
    PowerLogout,
    PowerSuspend,
    PowerReboot,
    PowerOff,
    ConfirmLogout,
    ConfirmReboot,
    ConfirmPowerOff,

    // Lockscreen
    LockIdle,
    LockTyping,
    LockCapsLock,
    LockAuthenticating,
    LockIncorrect,
    LockFaillock,

    // Launcher & Gallery
    EmptyMatches,
    EmptyIpc,
    EmptyClip,
}

macro_rules! l {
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

/// Returns the static translation for `key` in `lang`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub const fn tr_for(lang: ResolvedLang, key: TextKey) -> &'static str {
    if !matches!(
        lang,
        ResolvedLang::Es
            | ResolvedLang::En
            | ResolvedLang::Pt
            | ResolvedLang::Fr
            | ResolvedLang::De
            | ResolvedLang::It
    ) {
        return tr_intl(lang, key);
    }
    match key {
        TextKey::SettingsTitle => l!(
            lang,
            "[ AJUSTES DE EVOKER SHELL ]",
            "[ EVOKER SHELL SETTINGS ]",
            "[ CONFIGURAÇÕES DO EVOKER SHELL ]",
            "[ PARAMÈTRES D'EVOKER SHELL ]",
            "[ EVOKER SHELL EINSTELLUNGEN ]",
            "[ IMPOSTAZIONI DI EVOKER SHELL ]"
        ),
        TextKey::TabGeneral => l!(
            lang,
            "1:GENERAL",
            "1:GENERAL",
            "1:GERAL",
            "1:GÉNÉRAL",
            "1:ALLGEM.",
            "1:GENERALE"
        ),
        TextKey::TabBars => l!(
            lang,
            "2:BARRAS",
            "2:BARS",
            "2:BARRAS",
            "2:BARRES",
            "2:LEISTEN",
            "2:BARRE"
        ),
        TextKey::TabWidgets => l!(
            lang,
            "3:WIDGETS",
            "3:WIDGETS",
            "3:WIDGETS",
            "3:WIDGETS",
            "3:WIDGETS",
            "3:WIDGET"
        ),
        TextKey::TabCapture => l!(
            lang,
            "4:CAPTURA",
            "4:CAPTURE",
            "4:CAPTURA",
            "4:CAPTURE",
            "4:AUFNAHME",
            "4:CATTURA"
        ),
        TextKey::TabIdle => l!(
            lang,
            "5:ENERGÍA",
            "5:POWER",
            "5:ENERGIA",
            "5:ÉNERGIE",
            "5:ENERGIE",
            "5:ENERGIA"
        ),
        TextKey::TabEffects => l!(
            lang,
            "6:EFECTOS",
            "6:EFFECTS",
            "6:EFEITOS",
            "6:EFFETS",
            "6:EFFEKTE",
            "6:EFFETTI"
        ),
        TextKey::TabSystem => l!(
            lang,
            "7:SISTEMA",
            "7:SYSTEM",
            "7:SISTEMA",
            "7:SYSTÈME",
            "7:SYSTEM",
            "7:SISTEMA"
        ),
        TextKey::HintEditing => l!(
            lang,
            "EDITANDO: ENTER/ESC",
            "EDITING: ENTER/ESC",
            "EDITANDO: ENTER/ESC",
            "ÉDITION: ENTRÉE/ÉCHAP",
            "BEARBEITEN: ENTER/ESC",
            "MODIFICA: INVIO/ESC"
        ),
        TextKey::HintModified => l!(
            lang,
            "* MODIFICADO  CTRL+S",
            "* MODIFIED  CTRL+S",
            "* MODIFICADO  CTRL+S",
            "* MODIFIÉ  CTRL+S",
            "* GEÄNDERT  STRG+S",
            "* MODIFICATO  CTRL+S"
        ),
        TextKey::HintDefault => l!(
            lang,
            "1-6 TABS  CTRL+S GUARDAR",
            "1-6 TABS  CTRL+S SAVE",
            "1-6 ABAS  CTRL+S SALVAR",
            "1-6 ONGL.  CTRL+S ENREG.",
            "1-6 TABS  STRG+S SPEICH.",
            "1-6 SCHEDE  CTRL+S SALVA"
        ),
        TextKey::BtnSaveApply => l!(
            lang,
            "[GUARDAR Y APLICAR]",
            "[SAVE & APPLY]",
            "[SALVAR E APLICAR]",
            "[ENREG. & APPLIQUER]",
            "[SPEICHERN & ANW.]",
            "[SALVA E APPLICA]"
        ),
        TextKey::BtnDiscard => l!(
            lang,
            "[DESCARTAR]",
            "[DISCARD]",
            "[DESCARTAR]",
            "[ANNULER]",
            "[VERWERFEN]",
            "[ANNULLA]"
        ),
        TextKey::BtnClose => l!(
            lang,
            "[CERRAR]",
            "[CLOSE]",
            "[FECHAR]",
            "[FERMER]",
            "[SCHLIESSEN]",
            "[CHIUDI]"
        ),
        TextKey::BannerSaved => l!(
            lang,
            "Configuración guardada y aplicada",
            "Settings saved and applied",
            "Configurações salvas e aplicadas",
            "Paramètres enregistrés et appliqués",
            "Einstellungen gespeichert und angewendet",
            "Impostazioni salvate e applicate"
        ),
        TextKey::BannerDiscarded => l!(
            lang,
            "Cambios descartados",
            "Changes discarded",
            "Alterações descartadas",
            "Modifications annulées",
            "Änderungen verworfen",
            "Modifiche annullate"
        ),
        TextKey::BannerPaletteRefreshed => l!(
            lang,
            "Paleta refrescada",
            "Palette refreshed",
            "Paleta atualizada",
            "Palette actualisée",
            "Palette aktualisiert",
            "Tavolozza aggiornata"
        ),
        TextKey::RowWallpaperDir => l!(
            lang,
            "Carpeta de fondos",
            "Wallpaper folder",
            "Pasta de papéis de parede",
            "Dossier de fonds d'écran",
            "Hintergrundordner",
            "Cartella sfondi"
        ),
        TextKey::RowPaletteMode => l!(
            lang,
            "Modo de paleta",
            "Palette mode",
            "Modo da paleta",
            "Mode de palette",
            "Palettenmodus",
            "Modalità tavolozza"
        ),
        TextKey::RowPaletteScheme => l!(
            lang,
            "Tema de color",
            "Color scheme",
            "Esquema de cores",
            "Thème de couleur",
            "Farbschema",
            "Tema colori"
        ),
        TextKey::RowPaletteProfile => l!(
            lang,
            "Perfil de colores",
            "Color profile",
            "Perfil de cores",
            "Profil de couleurs",
            "Farbprofil",
            "Profilo colori"
        ),
        TextKey::RowRefreshPalette => l!(
            lang,
            "Actualizar colores",
            "Refresh colors",
            "Atualizar cores",
            "Actualiser les couleurs",
            "Farben aktualisieren",
            "Aggiorna colori"
        ),
        TextKey::BtnRefreshPalette => l!(
            lang,
            "[REFRESCAR PALETA]",
            "[REFRESH PALETTE]",
            "[ATUALIZAR PALETA]",
            "[ACTUALISER PALETTE]",
            "[PALETTE AKTUAL.]",
            "[AGGIORNA PALETTE]"
        ),
        TextKey::RowFontPrimary => l!(
            lang,
            "Fuente principal",
            "Primary font",
            "Fonte principal",
            "Police principale",
            "Hauptschriftart",
            "Carattere principale"
        ),
        TextKey::RowFontSize => l!(
            lang,
            "Tamaño de fuente",
            "Font size",
            "Tamanho da fonte",
            "Taille de police",
            "Schriftgröße",
            "Dimensione carattere"
        ),
        TextKey::RowAnimations => l!(
            lang,
            "Animaciones",
            "Animations",
            "Animações",
            "Animations",
            "Animationen",
            "Animazioni"
        ),
        TextKey::RowTerminal => l!(
            lang,
            "Terminal predeterminada",
            "Default terminal",
            "Terminal padrão",
            "Terminal par défaut",
            "Standard-Terminal",
            "Terminale predefinito"
        ),
        TextKey::RowLockOnStartup => l!(
            lang,
            "Bloquear al iniciar sesión",
            "Lock on startup",
            "Bloquear ao iniciar",
            "Verrouiller au démarrage",
            "Beim Start sperren",
            "Blocca all'avvio"
        ),
        TextKey::RowLanguage => l!(
            lang,
            "Idioma de interfaz",
            "Interface language",
            "Idioma da interface",
            "Langue de l'interface",
            "Oberflächensprache",
            "Lingua interfaccia"
        ),
        TextKey::RowThemedApps => l!(
            lang,
            "Apps tematizadas",
            "Themed apps",
            "Apps tematizados",
            "Apps thématisées",
            "Thematisierte Apps",
            "App tematizzate"
        ),
        TextKey::BtnOpenWindow => l!(
            lang,
            "[ABRIR VENTANA]",
            "[OPEN WINDOW]",
            "[ABRIR JANELA]",
            "[OUVRIR FENÊTRE]",
            "[FENSTER ÖFFNEN]",
            "[APRI FINESTRA]"
        ),
        TextKey::ValAuto => l!(
            lang,
            "automático",
            "automatic",
            "automático",
            "automatique",
            "automatisch",
            "automatico"
        ),
        TextKey::ValFixed => l!(lang, "fijo", "fixed", "fixo", "fixe", "fest", "fisso"),
        TextKey::ValLight => l!(lang, "claro", "light", "claro", "clair", "hell", "chiaro"),
        TextKey::ValDark => l!(
            lang, "oscuro", "dark", "escuro", "sombre", "dunkel", "scuro"
        ),
        TextKey::ValVivid => l!(lang, "vivo", "vivid", "vívido", "vif", "lebhaft", "vivido"),
        TextKey::ValWide => l!(lang, "amplia", "wide", "amplo", "large", "weit", "ampio"),
        TextKey::ValMonochrome => l!(
            lang,
            "monocromo",
            "monochrome",
            "monocromo",
            "monochrome",
            "monochrom",
            "monocromo"
        ),
        TextKey::ValShort => l!(
            lang, "suaves", "short", "suaves", "courtes", "kurz", "brevi"
        ),
        TextKey::ValOff => l!(
            lang,
            "desactivadas",
            "disabled",
            "desativadas",
            "désactivées",
            "deaktiviert",
            "disattivate"
        ),
        TextKey::QuickPanelTitle => l!(
            lang,
            "QUICK PANEL",
            "QUICK PANEL",
            "PAINEL RÁPIDO",
            "PANNEAU RAPIDE",
            "SCHNELLMENÜ",
            "PANNELLO RAPIDO"
        ),
        TextKey::QuickDnd => l!(
            lang,
            "No Molestar (DND)",
            "Do Not Disturb (DND)",
            "Não Perturbe (DND)",
            "Ne Pas Déranger (DND)",
            "Nicht stören (DND)",
            "Non Disturbare (DND)"
        ),
        TextKey::QuickCaffeine => l!(
            lang,
            "Caffeine (sin bloqueo)",
            "Caffeine (no sleep)",
            "Caffeine (sem bloqueio)",
            "Caffeine (sans veille)",
            "Caffeine (kein Ruhez.)",
            "Caffeine (no blocco)"
        ),
        TextKey::QuickTheme => l!(
            lang,
            "Tema (claro / oscuro)",
            "Theme (light / dark)",
            "Tema (claro / escuro)",
            "Thème (clair / sombre)",
            "Design (hell / dunkel)",
            "Tema (chiaro / scuro)"
        ),
        TextKey::QuickNightLight => l!(
            lang,
            "Descanso visual",
            "Night light",
            "Luz noturna",
            "Mode nuit",
            "Nachtlicht",
            "Luce notturna"
        ),
        TextKey::QuickThemedApps => l!(
            lang,
            "Apps tematizadas",
            "Themed apps",
            "Apps tematizados",
            "Apps thématisées",
            "Thematisierte Apps",
            "App tematizzate"
        ),
        TextKey::QuickPowerProfile => l!(
            lang,
            "Perfil de energía",
            "Power profile",
            "Perfil de energia",
            "Profil d'énergie",
            "Energieprofil",
            "Profilo energetico"
        ),
        TextKey::QuickOpen => l!(lang, "ABRIR", "OPEN", "ABRIR", "OUVRIR", "ÖFFNEN", "APRI"),
        TextKey::QuickPowerOff => l!(lang, "APAGADO", "OFF", "DESLIG.", "ÉTEINT", "AUS", "SPENTO"),
        TextKey::ProfileSaver => l!(
            lang, "Ahorro", "Saver", "Economia", "Éco", "Sparen", "Risp."
        ),
        TextKey::ProfileBalanced => l!(
            lang,
            "Equilibrado",
            "Balanced",
            "Equilibrado",
            "Équilibré",
            "Ausgegl.",
            "Bilanciato"
        ),
        TextKey::ProfilePerformance => l!(
            lang,
            "Rendimiento",
            "Performance",
            "Desempenho",
            "Performance",
            "Leistung",
            "Prestazioni"
        ),
        TextKey::AppsTitle => l!(
            lang,
            "[ APPS TEMATIZADAS ]",
            "[ THEMED APPS ]",
            "[ APPS TEMATIZADOS ]",
            "[ APPS THÉMATISÉES ]",
            "[ THEMATISIERTE APPS ]",
            "[ APP TEMATIZZATE ]"
        ),
        TextKey::AppsSubtitle => l!(
            lang,
            "Activa lo que gustes · Paleta viva desde palette.json · Reversible con respaldo",
            "Toggle what you want · Live palette from palette.json · Reversible with backup",
            "Ative o que quiser · Paleta viva de palette.json · Reversível com backup",
            "Activez au choix · Palette live depuis palette.json · Réversible avec sauvegarde",
            "Nach Wahl aktivieren · Live-Palette aus palette.json · Mit Backup rückgängig",
            "Attiva ciò che vuoi · Tavolozza live da palette.json · Reversibile con backup"
        ),
        TextKey::AppsEnableAll => l!(
            lang,
            "ACTIVAR TODAS",
            "ENABLE ALL",
            "ATIVAR TODOS",
            "TOUT ACTIVER",
            "ALLE AKTIV.",
            "ATTIVA TUTTE"
        ),
        TextKey::AppsDisableAll => l!(
            lang,
            "DESACTIVAR TODAS",
            "DISABLE ALL",
            "DESATIVAR TODOS",
            "TOUT DÉSACT.",
            "ALLE DEAKT.",
            "DISATTIVA TUTTE"
        ),
        TextKey::AppsClose => l!(
            lang,
            "CERRAR",
            "CLOSE",
            "FECHAR",
            "FERMER",
            "SCHLIESSEN",
            "CHIUDI"
        ),
        TextKey::AppsActiveCounter => l!(
            lang, "ACTIVAS", "ACTIVE", "ATIVOS", "ACTIFS", "AKTIV", "ATTIVE"
        ),
        TextKey::AppsTileFastfetch => "Fastfetch (distro)",
        TextKey::AppsTileFastfetchLogo => "Fastfetch · Logo",
        TextKey::AppsTileNvim => "LazyVim / Neovim",
        TextKey::AppsTileRmpc => "rmpc (MPD TUI)",
        TextKey::AppsTileLazygit => "Lazygit (Git TUI)",
        TextKey::AppsTileYazi => l!(
            lang,
            "Yazi (Archivos TUI)",
            "Yazi (Files TUI)",
            "Yazi (Arquivos TUI)",
            "Yazi (Fichiers TUI)",
            "Yazi (Dateien TUI)",
            "Yazi (File TUI)"
        ),
        TextKey::AppsTileBtop => l!(
            lang,
            "btop (Monitor TUI)",
            "btop (Monitor TUI)",
            "btop (Monitor TUI)",
            "btop (Moniteur TUI)",
            "btop (Monitor TUI)",
            "btop (Monitor TUI)"
        ),
        TextKey::AppsTileTerminals => l!(
            lang,
            "Terminales",
            "Terminals",
            "Terminais",
            "Terminaux",
            "Terminals",
            "Terminali"
        ),
        TextKey::AppsTileGtk => "GTK 3 & 4",
        TextKey::AppsTileDesktop => "Vesktop / Spicetify",
        TextKey::PowerTitle => l!(
            lang,
            "[ ENERGÍA Y SESIÓN ]",
            "[ POWER & SESSION ]",
            "[ ENERGIA E SESSÃO ]",
            "[ ÉNERGIE ET SESSION ]",
            "[ ENERGIE & SITZUNG ]",
            "[ ENERGIA E SESSIONE ]"
        ),
        TextKey::PowerLock => l!(
            lang,
            "Bloquear sesión",
            "Lock session",
            "Bloquear sessão",
            "Verrouiller la session",
            "Sitzung sperren",
            "Blocca sessione"
        ),
        TextKey::PowerLogout => l!(
            lang,
            "Cerrar sesión (niri)",
            "Log out (niri)",
            "Encerrar sessão (niri)",
            "Déconnexion (niri)",
            "Abmelden (niri)",
            "Disconnetti (niri)"
        ),
        TextKey::PowerSuspend => l!(
            lang,
            "Suspender equipo",
            "Suspend system",
            "Suspender sistema",
            "Mettre en veille",
            "Bereitschaft",
            "Sospendi sistema"
        ),
        TextKey::PowerReboot => l!(
            lang,
            "Reiniciar equipo",
            "Reboot system",
            "Reiniciar sistema",
            "Redémarrer",
            "Neu starten",
            "Riavvia sistema"
        ),
        TextKey::PowerOff => l!(
            lang,
            "Apagar equipo",
            "Power off",
            "Desligar sistema",
            "Éteindre",
            "Herunterfahren",
            "Spegni sistema"
        ),
        TextKey::ConfirmLogout => l!(
            lang,
            "¿CERRAR SESIÓN?",
            "LOG OUT NOW?",
            "ENCERRAR SESSÃO?",
            "SE DÉCONNECTER ?",
            "JETZT ABMELDEN?",
            "DISCONNETTERSI?"
        ),
        TextKey::ConfirmReboot => l!(
            lang,
            "¿REINICIAR EQUIPO?",
            "REBOOT SYSTEM?",
            "REINICIAR SISTEMA?",
            "REDÉMARRER ?",
            "NEU STARTEN?",
            "RIAVVIARE?"
        ),
        TextKey::ConfirmPowerOff => l!(
            lang,
            "¿CONFIRMAR APAGADO?",
            "CONFIRM POWER OFF?",
            "CONFIRMAR DESLIGAMENTO?",
            "CONFIRMER EXTINCTION ?",
            "AUSSCHALTEN BESTÄTIGEN?",
            "CONFERMARE SPEGNIMENTO?"
        ),
        TextKey::LockIdle => l!(
            lang, "REPOSO", "IDLE", "REPOUSO", "VEILLE", "BEREIT", "ATTESA"
        ),
        TextKey::LockTyping => l!(
            lang,
            "ESCRIBIENDO",
            "TYPING",
            "DIGITANDO",
            "SAISIE",
            "EINGABE",
            "SCRITTURA"
        ),
        TextKey::LockCapsLock => l!(
            lang,
            "BLOQ MAYÚS",
            "CAPS LOCK",
            "CAPS LOCK",
            "VERR. MAJ",
            "FESTSTELL",
            "BLOC MAIUSC"
        ),
        TextKey::LockAuthenticating => l!(
            lang,
            "AUTENTICANDO",
            "AUTHENTICATING",
            "AUTENTICANDO",
            "VÉRIFICATION",
            "PRÜFUNG",
            "VERIFICA"
        ),
        TextKey::LockIncorrect => l!(
            lang,
            "INCORRECTA",
            "INCORRECT",
            "INCORRETA",
            "INCORRECT",
            "FALSCH",
            "ERRATA"
        ),
        TextKey::LockFaillock => l!(
            lang, "ESPERA", "WAIT", "AGUARDE", "ATTENTE", "WARTEN", "ATTENDI"
        ),
        TextKey::EmptyMatches => l!(
            lang,
            "0 coincidencias",
            "0 matches",
            "0 resultados",
            "0 résultat",
            "0 Treffer",
            "0 risultati"
        ),
        TextKey::EmptyIpc => l!(
            lang,
            "Comando IPC no reconocido",
            "Unknown IPC command",
            "Comando IPC desconhecido",
            "Commande IPC inconnue",
            "Unbekannter IPC-Befehl",
            "Comando IPC sconosciuto"
        ),
        TextKey::EmptyClip => l!(
            lang,
            "Sin historial",
            "No history",
            "Sem histórico",
            "Aucun historique",
            "Kein Verlauf",
            "Nessuna cronologia"
        ),
    }
}
