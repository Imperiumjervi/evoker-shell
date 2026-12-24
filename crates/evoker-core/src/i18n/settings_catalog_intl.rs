//! International Settings tab translations for `ru`, `pl`, `nl`, `tr`, `ja`, and `zh`.

use super::ResolvedLang;
use super::settings_catalog::SettingsKey;

macro_rules! s2 {
    ($lang:expr, $ru:expr, $pl:expr, $nl:expr, $tr:expr, $ja:expr, $zh:expr) => {
        match $lang {
            ResolvedLang::Ru => $ru,
            ResolvedLang::Pl => $pl,
            ResolvedLang::Nl => $nl,
            ResolvedLang::Tr => $tr,
            ResolvedLang::Ja => $ja,
            ResolvedLang::Zh => $zh,
            _ => "",
        }
    };
}

/// Returns the static Settings translation for `ru`, `pl`, `nl`, `tr`, `ja`, `zh`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(super) const fn tr_settings_intl(lang: ResolvedLang, key: SettingsKey) -> &'static str {
    use SettingsKey as K;
    match key {
        K::BarLayout => s2!(
            lang,
            "Макет панелей",
            "Układ pasków",
            "Balkindeling",
            "Bar düzeni",
            "バー配置",
            "栏位布局"
        ),
        K::BarStyle => s2!(
            lang,
            "Стиль панелей",
            "Styl pasków",
            "Balkstijl",
            "Bar stili",
            "バースタイル",
            "栏位风格"
        ),
        K::BarHeight => s2!(
            lang,
            "Высота панелей",
            "Wysokość pasków",
            "Balkhoogte",
            "Bar yüksekliği",
            "バー高さ",
            "栏位高度"
        ),
        K::BarRailWidth => s2!(
            lang,
            "Ширина боковой",
            "Szer. boczna",
            "Zijbalkbreedte",
            "Yan genişlik",
            "サイド幅",
            "侧栏宽度"
        ),
        K::BarMarginX => s2!(
            lang,
            "Гориз. отступ",
            "Margines poz.",
            "Horiz. marge",
            "Yatay boşluk",
            "水平余白",
            "水平边距"
        ),
        K::BarMarginY => s2!(
            lang,
            "Верт. отступ",
            "Margines pion.",
            "Vert. marge",
            "Dikey boşluk",
            "垂直余白",
            "垂直边距"
        ),
        K::BarModuleGap => s2!(
            lang,
            "Зазор модулей",
            "Odstęp mod.",
            "Module-afstand",
            "Modül aralığı",
            "モジュール間隔",
            "模块间距"
        ),
        K::BarPaddingX => s2!(
            lang,
            "Внутр. отступ",
            "Wewn. odstęp",
            "Binnenmarge",
            "İç dolgu",
            "内側余白",
            "内边距"
        ),
        K::BarCompactWidth => s2!(
            lang,
            "Компакт. ширина",
            "Szer. kompakt.",
            "Compact breedte",
            "Kompakt geniş.",
            "コンパクト幅",
            "紧凑宽度"
        ),
        K::BarBorderWidth => s2!(
            lang,
            "Толщина рамки",
            "Grubość ramki",
            "Randdikte",
            "Kenarlık kal.",
            "枠線幅",
            "边框宽度"
        ),
        K::BarAlwaysVisible => s2!(
            lang,
            "Всегда видны",
            "Zawsze widoczne",
            "Altijd zichtbaar",
            "Her zaman görünür",
            "常に表示",
            "始终显示"
        ),
        K::BarShowBorder => s2!(
            lang,
            "Внешняя рамка",
            "Zewn. ramka",
            "Buitenrand",
            "Dış kenarlık",
            "外枠を表示",
            "显示外边框"
        ),
        K::BarAccentBorder => s2!(
            lang,
            "Акцент рамки",
            "Ramka akcentu",
            "Accentrand",
            "Vurgu kenarlığı",
            "アクセント枠",
            "强调色边框"
        ),
        K::BarShowDate => s2!(
            lang,
            "Дата в часах",
            "Data w zegarze",
            "Datum in klok",
            "Saatte tarih",
            "時計に日付",
            "时钟显示日期"
        ),
        K::BarRailCompact => s2!(
            lang,
            "Компактный режим боковой панели",
            "Kompaktowy tryb paska bocznego",
            "Compacte zijbalkmodus",
            "Kompakt yan bar modu",
            "サイドバーのコンパクト表示",
            "侧边栏紧凑模式"
        ),
        K::BarTopModulesHeader => s2!(
            lang,
            "Верхняя / боковая панель (модули):",
            "Górny / boczny pasek (moduły):",
            "Boven- / zijbalk (modules):",
            "Üst / yan bar (modüller):",
            "上部 / サイドバー (モジュール):",
            "顶部 / 侧边栏 (模块):"
        ),
        K::BarBottomModulesHeader => s2!(
            lang,
            "Нижняя / боковая панель (модули):",
            "Dolny / boczny pasek (moduły):",
            "Onder- / zijbalk (modules):",
            "Alt / yan bar (modüller):",
            "下部 / サイドバー (モジュール):",
            "底部 / 侧边栏 (模块):"
        ),
        K::LayoutEdge => s2!(
            lang,
            "во всю ширину",
            "pełna krawędź",
            "volledige rand",
            "tam kenar",
            "全幅",
            "全宽贴边"
        ),
        K::LayoutFloating => s2!(
            lang,
            "плавающий",
            "pływający",
            "zwevend",
            "yüzen",
            "フローティング",
            "悬浮"
        ),
        K::LayoutCompact => s2!(
            lang,
            "компактный центр",
            "kompaktowy",
            "compact midden",
            "kompakt ortalı",
            "中央コンパクト",
            "居中紧凑"
        ),
        K::LayoutTopOnly => s2!(
            lang,
            "только верх",
            "tylko górny",
            "alleen boven",
            "yalnızca üst",
            "上部のみ",
            "仅顶部"
        ),
        K::LayoutBottomOnly => s2!(
            lang,
            "только низ",
            "tylko dolny",
            "alleen onder",
            "yalnızca alt",
            "下部のみ",
            "仅底部"
        ),
        K::LayoutLeftRail => s2!(
            lang,
            "левая панель",
            "lewy pasek",
            "linkerbalk",
            "sol yan bar",
            "左サイドバー",
            "左侧栏"
        ),
        K::LayoutRightRail => s2!(
            lang,
            "правая панель",
            "prawy pasek",
            "rechterbalk",
            "sağ yan bar",
            "右サイドバー",
            "右侧栏"
        ),
        K::LayoutCustom => s2!(
            lang,
            "свой",
            "własny",
            "aangepast",
            "özel",
            "カスタム",
            "自定义"
        ),
        K::StyleModern => s2!(
            lang,
            "современный (без рамок)",
            "nowoczesny (bez ramek)",
            "modern (zonder kader)",
            "modern (çerçevesiz)",
            "モダン (枠なし)",
            "现代 (无框)"
        ),
        K::StyleClassic => s2!(
            lang,
            "классический (с рамками)",
            "klasyczny (z ramkami)",
            "klassiek (met kader)",
            "klasik (çerçeveli)",
            "クラシック (枠あり)",
            "经典 (带框)"
        ),
        K::ModWorkspaces => s2!(
            lang,
            "столы",
            "obszary",
            "werkbl.",
            "alanlar",
            "ワーク",
            "工作区"
        ),
        K::ModApps => s2!(lang, "окна", "aplik.", "apps", "uygul.", "アプリ", "应用"),
        K::ModClock => s2!(lang, "часы", "zegar", "klok", "saat", "時計", "时钟"),
        K::ModBattery => s2!(lang, "батарея", "bateria", "accu", "pil", "電池", "电池"),
        K::ModLauncher => s2!(
            lang,
            "запуск",
            "launcher",
            "starter",
            "başlatıcı",
            "ランチャ",
            "启动器"
        ),
        K::ModMetrics => s2!(
            lang,
            "метрики",
            "metryki",
            "metriek",
            "metrik",
            "メトリク",
            "监控"
        ),
        K::ModVolume => s2!(lang, "звук", "głośność", "volume", "ses", "音量", "音量"),
        K::ModTray => s2!(lang, "трей", "tacka", "tray", "tepsi", "トレイ", "托盘"),
        K::ModPowerProfile => s2!(lang, "питание", "energia", "energie", "güç", "電源", "电源"),
        K::ModPower => s2!(lang, "выкл", "sesja", "uit", "oturum", "終了", "关机"),
        K::WidgetPomodoro => s2!(
            lang,
            "Помодоро",
            "Pomodoro",
            "Pomodoro",
            "Pomodoro",
            "ポモドーロ",
            "番茄钟"
        ),
        K::WidgetNotes => s2!(
            lang,
            "Заметки",
            "Notatki",
            "Notities",
            "Notlar",
            "メモ",
            "便签"
        ),
        K::WidgetPing => s2!(
            lang,
            "Пинг сети",
            "Ping sieci",
            "Netwerkping",
            "Ağ pingi",
            "ネットワークPing",
            "网络延迟"
        ),
        K::WidgetNowPlaying => s2!(
            lang,
            "Музыка (MPRIS)",
            "Muzyka (MPRIS)",
            "Muziek (MPRIS)",
            "Müzik (MPRIS)",
            "音楽 (MPRIS)",
            "音乐 (MPRIS)"
        ),
        K::WidgetClock => s2!(
            lang,
            "Минимальные часы",
            "Minimalny zegar",
            "Minimale klok",
            "Minimal saat",
            "ミニマル時計",
            "极简时钟"
        ),
        K::WidgetSystem => s2!(
            lang,
            "Монитор системы",
            "Monitor systemu",
            "Systeemmonitor",
            "Sistem izleyici",
            "システム監視",
            "系统监控"
        ),
        K::WidgetWeather => s2!(
            lang,
            "Погода",
            "Pogoda",
            "Weer",
            "Hava durumu",
            "天気",
            "天气"
        ),
        K::WidgetCalendar => s2!(
            lang,
            "Календарь",
            "Kalendarz",
            "Kalender",
            "Takvim",
            "カレンダー",
            "日历"
        ),
        K::WidgetClipboard => s2!(
            lang,
            "Буфер обмена",
            "Schowek",
            "Klembord",
            "Pano",
            "クリップボード",
            "剪贴板"
        ),
        K::WidgetAi => s2!(
            lang,
            "ИИ-ассистент",
            "Asystent AI",
            "AI-assistent",
            "AI Asistan",
            "AIアシスタント",
            "AI 助手"
        ),
        K::WidgetPomoWork => s2!(
            lang,
            "Помодоро: время фокуса",
            "Pomodoro: czas pracy",
            "Pomodoro: focustijd",
            "Pomodoro: odak süresi",
            "ポモドーロ: 集中時間",
            "番茄钟: 专注时长"
        ),
        K::WidgetPomoBreak => s2!(
            lang,
            "Помодоро: перерыв",
            "Pomodoro: przerwa",
            "Pomodoro: pauzetijd",
            "Pomodoro: mola süresi",
            "ポモドーロ: 休憩時間",
            "番茄钟: 休息时长"
        ),
        K::WidgetPingHost => s2!(
            lang,
            "Пинг: сервер / IP",
            "Ping: host / IP",
            "Ping: server / IP",
            "Ping: sunucu / IP",
            "Ping: ホスト / IP",
            "Ping: 服务器 / IP"
        ),
        K::WidgetPingInterval => s2!(
            lang,
            "Пинг: интервал опроса",
            "Ping: interwał",
            "Ping: interval",
            "Ping: aralık",
            "Ping: 測定間隔",
            "Ping: 探测间隔"
        ),
        K::CapRecDir => s2!(
            lang,
            "Папка записей",
            "Folder nagrań",
            "Opnamemap",
            "Kayıt klasörü",
            "録画フォルダ",
            "录像目录"
        ),
        K::CapRecAudio => s2!(
            lang,
            "Звук записи",
            "Dźwięk nagrania",
            "Opname-audio",
            "Kayıt sesi",
            "録音ソース",
            "录制音频"
        ),
        K::CapRecRemux => s2!(
            lang,
            "Конвертировать в MP4",
            "Konwertuj do MP4",
            "Omzetten naar MP4",
            "Bitince MP4'e çevir",
            "終了後にMP4へ変換",
            "完成后转为 MP4"
        ),
        K::RecAudioNone => s2!(lang, "нет", "brak", "geen", "yok", "なし", "无"),
        K::RecAudioSystem => s2!(
            lang,
            "система",
            "system",
            "systeem",
            "sistem",
            "システム",
            "系统音频"
        ),
        K::RecAudioMic => s2!(
            lang,
            "микрофон",
            "mikrofon",
            "microfoon",
            "mikrofon",
            "マイク",
            "麦克风"
        ),
        _ => super::settings_catalog_intl_ext::tr_settings_intl_ext(lang, key),
    }
}
