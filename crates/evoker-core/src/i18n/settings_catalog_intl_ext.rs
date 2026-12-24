//! International Settings tab translations (tabs 5..7) for `ru`, `pl`, `nl`, `tr`, `ja`, `zh`.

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

#[must_use]
#[allow(clippy::too_many_lines)]
pub(super) const fn tr_settings_intl_ext(lang: ResolvedLang, key: SettingsKey) -> &'static str {
    use SettingsKey as K;
    match key {
        K::WidgetAiProvider => s2!(
            lang,
            "ИИ: провайдер",
            "AI: dostawca",
            "AI: aanbieder",
            "AI: sağlayıcı",
            "AI: プロバイダ",
            "AI: 服务商"
        ),
        K::WidgetAiModel => s2!(
            lang,
            "ИИ: модель",
            "AI: model",
            "AI: model",
            "AI: model",
            "AI: モデル",
            "AI: 模型"
        ),
        K::WidgetAiApiKey => s2!(
            lang,
            "ИИ: API-ключ",
            "AI: klucz API",
            "AI: API-sleutel",
            "AI: API anahtarı",
            "AI: APIキー",
            "AI: API 密钥"
        ),
        K::IdleAutoLock => s2!(
            lang,
            "Автоблокировка",
            "Autoblokada",
            "Auto-vergrendeling",
            "Otomatik kilit",
            "自動ロック",
            "自动锁屏"
        ),
        K::IdleDpms => s2!(
            lang,
            "Откл. экрана (DPMS)",
            "Wyłącz ekran (DPMS)",
            "Scherm uit (DPMS)",
            "Ekranı kapat (DPMS)",
            "画面オフ (DPMS)",
            "关闭屏幕 (DPMS)"
        ),
        K::IdleSuspend => s2!(
            lang,
            "Автосон",
            "Auto-uśpienie",
            "Auto-slaapstand",
            "Otomatik uyku",
            "自動サスペンド",
            "自动休眠"
        ),
        K::IdleLockBeforeSleep => s2!(
            lang,
            "Блокировать перед сном",
            "Blokuj przed uśpieniem",
            "Vergrendel voor slaap",
            "Uykudan önce kilitle",
            "スリープ前にロック",
            "休眠前锁屏"
        ),
        K::IdleNightLight => s2!(
            lang,
            "Ночной свет (тёплый)",
            "Tryb nocny (ciepły)",
            "Nachtlicht (warm)",
            "Gece ışığı (sıcak)",
            "ナイトライト (暖色)",
            "护眼模式 (暖色滤镜)"
        ),
        K::IdleColorTemp => s2!(
            lang,
            "Цветовая температура",
            "Temperatura barw",
            "Kleurtemperatuur",
            "Renk sıcaklığı",
            "色温度",
            "色温"
        ),
        K::IdleNightLightNote => s2!(
            lang,
            "Нативный Wayland ночной свет (2500-6000 K; ниже = теплее).",
            "Natywny tryb nocny Wayland (2500-6000 K; mniej = cieplej).",
            "Native Wayland nachtlicht (2500-6000 K; lager = warmer).",
            "Yerel Wayland gece ışığı (2500-6000 K; düşük = daha sıcak).",
            "ネイティブ Wayland ナイトライト (2500-6000 K; 低いほど暖色)。",
            "原生 Wayland 护眼模式 (2500-6000 K；数值越低越暖)。"
        ),
        K::EffBarsOpacity => s2!(
            lang,
            "Прозрачность панелей",
            "Przezroczystość pasków",
            "Balk-dekking",
            "Bar opaklığı",
            "バー不透明度",
            "顶底栏不透明度"
        ),
        K::EffPopupsOpacity => s2!(
            lang,
            "Прозрачность меню",
            "Przezroczystość menu",
            "Menu-dekking",
            "Menü opaklığı",
            "メニュー不透明度",
            "菜单与弹窗不透明度"
        ),
        K::EffWidgetsOpacity => s2!(
            lang,
            "Прозрачность виджетов",
            "Przezroczystość widżetów",
            "Widget-dekking",
            "Widget opaklığı",
            "ウィジェット不透明度",
            "小组件不透明度"
        ),
        K::EffPreserveText => s2!(
            lang,
            "Чёткий текст",
            "Ostry tekst",
            "Tekst scherp houden",
            "Metni net tut",
            "文字を鮮明に保つ",
            "保持文字清晰"
        ),
        K::EffCompositorBlur => s2!(
            lang,
            "Размытие композитора (Niri)",
            "Rozmycie kompozytora (Niri)",
            "Compositor-blur (Niri)",
            "Kompozitör bulanıklık (Niri)",
            "コンポジタぼかし (Niri)",
            "合成器模糊 (Niri)"
        ),
        K::EffBlurXray => s2!(
            lang,
            "Прозрачный blur (xray)",
            "Rozmycie xray",
            "Transparante blur (xray)",
            "Saydam bulanıklık (xray)",
            "透過ぼかし (xray)",
            "穿透模糊 (xray)"
        ),
        K::EffBlurNoise => s2!(
            lang,
            "Шум размытия",
            "Szum rozmycia",
            "Blur-ruis",
            "Bulanıklık gürültüsü",
            "ぼかしノイズ",
            "模糊噪点"
        ),
        K::EffBlurSaturation => s2!(
            lang,
            "Насыщенность blur",
            "Nasycenie rozmycia",
            "Blur-verzadiging",
            "Bulanıklık doygunluğu",
            "ぼかし彩度",
            "模糊饱和度"
        ),
        K::EffLiveWallpaper => s2!(
            lang,
            "Живые обои",
            "Animowane tapety",
            "Live achtergrond",
            "Canlı duvar kağıdı",
            "ライブ壁紙",
            "动态壁纸"
        ),
        K::EffLiveFps => s2!(
            lang,
            "FPS живых обоев",
            "FPS żywych tapet",
            "Live achtergrond FPS",
            "Canlı duvar kağıdı FPS",
            "ライブ壁紙 FPS",
            "动态壁纸帧率"
        ),
        K::EffLiveQuality => s2!(
            lang,
            "Качество живых обоев",
            "Jakość żywych tapet",
            "Live kwaliteit",
            "Canlı kalite",
            "ライブ壁紙品質",
            "动态壁纸画质"
        ),
        K::EffLiveNote => s2!(
            lang,
            "50-75% на GPU (меньше CPU/RAM) · OFF пауза на кадре (0% CPU)",
            "50-75% na GPU (mniej CPU/RAM) · OFF pauza na klatce (0% CPU)",
            "50-75% op GPU (minder CPU/RAM) · UIT pauzeert (0% CPU)",
            "50-75% GPU ölçekleme (az CPU/RAM) · OFF posterde durur (0% CPU)",
            "50-75%はGPU拡大 (省CPU/RAM) · OFFで静止 (0% CPU)",
            "50-75% GPU 缩放 (更低 CPU/RAM) · 关闭则暂停于封面 (0% CPU)"
        ),
        K::QualEco => s2!(lang, "эко", "eko", "eco", "eko", "省電力", "节能"),
        K::QualBalanced => s2!(
            lang,
            "баланс",
            "zbalans.",
            "gebalanc.",
            "dengeli",
            "バランス",
            "均衡"
        ),
        K::QualNative => s2!(
            lang,
            "натив",
            "natywna",
            "natief",
            "yerel",
            "ネイティブ",
            "原生"
        ),
        K::SysMasterToggle => s2!(
            lang,
            "Менеджер системы Niri (niri-system.kdl)",
            "Menedżer systemu Niri (niri-system.kdl)",
            "Niri systeembeheer (niri-system.kdl)",
            "Niri sistem yöneticisi (niri-system.kdl)",
            "Niri システム管理 (niri-system.kdl)",
            "Niri 系统管理器 (niri-system.kdl)"
        ),
        K::SysSecWindows => s2!(
            lang,
            "ОТДЕЛЬНЫЕ ОКНА",
            "OSOBNE OKNA",
            "APARTE VENSTERS",
            "AYRI PENCERELER",
            "専用ウィンドウ",
            "独立窗口"
        ),
        K::SysMonitors => s2!(
            lang,
            "Мониторы",
            "Monitory",
            "Monitoren",
            "Monitörler",
            "モニター管理",
            "显示器管理"
        ),
        K::SysKeybinds => s2!(
            lang,
            "Клавиши и окна",
            "Skróty i okna",
            "Sneltoetsen & vensters",
            "Kısayollar ve pencereler",
            "ショートカットと窓",
            "快捷键与窗口"
        ),
        K::SysBtnOpen => s2!(
            lang,
            "[ОТКР.]",
            "[OTWÓRZ]",
            "[OPEN]",
            "[AÇ]",
            "[開く]",
            "[打开]"
        ),
        K::SysSecPointer => s2!(
            lang,
            "МЫШЬ И ТАЧПАД",
            "MYSZ I TOUCHPAD",
            "MUIS & TOUCHPAD",
            "FARE VE DOKUNMATİK",
            "マウスとタッチパッド",
            "鼠标与触控板"
        ),
        K::SysMouseSpeed => s2!(
            lang,
            "Скор. мыши",
            "Prędk. myszy",
            "Muissnelheid",
            "Fare hızı",
            "マウス速度",
            "鼠标速度"
        ),
        K::SysMouseProfile => s2!(
            lang,
            "Профиль мыши",
            "Profil myszy",
            "Muisprofiel",
            "Fare profili",
            "マウス加速",
            "鼠标加速"
        ),
        K::SysMouseProfileFlat => s2!(lang, "плоский", "płaski", "vlak", "düz", "フラット", "线性"),
        K::SysMouseProfileAdaptive => s2!(
            lang,
            "адаптивный",
            "adaptacyjny",
            "adaptief",
            "uyarlanabilir",
            "アダプティブ",
            "自适应"
        ),
        K::SysMouseScroll => s2!(
            lang,
            "Скролл мыши",
            "Przewij. myszy",
            "Muis-scroll",
            "Fare kaydırma",
            "マウススクロール",
            "鼠标滚轮"
        ),
        K::SysScrollNatural => s2!(
            lang,
            "естеств.",
            "naturalny",
            "natuurlijk",
            "doğal",
            "ナチュラル",
            "自然"
        ),
        K::SysScrollNormal => s2!(
            lang,
            "обычный",
            "normalny",
            "normaal",
            "normal",
            "標準",
            "标准"
        ),
        K::SysFocusFollowsMouse => s2!(
            lang,
            "Фокус под мышью",
            "Fokus za myszą",
            "Focus volgt muis",
            "Odak fareyi izler",
            "フォーカス追従",
            "焦点跟随鼠标"
        ),
        K::SysTouchpadSpeed => s2!(
            lang,
            "Скор. тачпада",
            "Prędk. touchpada",
            "Touchpad-snelh.",
            "Touchpad hızı",
            "タッチパッド速度",
            "触控板速度"
        ),
        K::SysTouchpadTap => s2!(
            lang,
            "Касание тачпада",
            "Tap touchpada",
            "Touchpad tikken",
            "Touchpad dokun",
            "タップでクリック",
            "轻触点击"
        ),
        K::SysTouchpadNaturalScroll => s2!(
            lang,
            "Естественный скролл тачпада",
            "Naturalne przewijanie touchpada",
            "Natuurlijk scrollen touchpad",
            "Dokunmatik doğal kaydırma",
            "タッチパッドのナチュラルスクロール",
            "触控板自然滚动"
        ),
        K::SysSecKeyboard => s2!(
            lang,
            "КЛАВИАТУРА",
            "KLAWIATURA",
            "TOETSENBORD",
            "KLAVYE",
            "キーボード",
            "键盘"
        ),
        K::SysKeyboardLayout => s2!(
            lang,
            "Раскладка клавиатуры (XKB)",
            "Układ klawiatury (XKB)",
            "Toetsenbordindeling (XKB)",
            "Klavye düzeni (XKB)",
            "キーボード配列 (XKB)",
            "键盘布局 (XKB)"
        ),
        K::SysRepeatDelay => s2!(
            lang,
            "Задержка повт.",
            "Opóźnienie",
            "Herhaalvertr.",
            "Tekrar gecikm.",
            "リピート遅延",
            "重复延迟"
        ),
        K::SysRepeatRate => s2!(
            lang,
            "Частота повт.",
            "Częstotliwość",
            "Herhaalsnelh.",
            "Tekrar hızı",
            "リピート速度",
            "重复速率"
        ),
        K::BannerLivePreview => s2!(
            lang,
            "Живой просмотр · Ctrl+S или Сохранить для записи",
            "Podgląd na żywo · Ctrl+S lub Zapisz, aby utrwalić",
            "Live voorbeeld · Ctrl+S of Opslaan om te bewaren",
            "Canlı önizleme · Kaydetmek için Ctrl+S",
            "ライブプレビュー · Ctrl+S または保存で確定",
            "实时预览 · 按 Ctrl+S 或点击保存以持久化"
        ),
        _ => "",
    }
}
