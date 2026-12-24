//! International catalog entries for `ru`, `pl`, `nl`, `tr`, `ja`, and `zh`.

use super::{ResolvedLang, TextKey};

macro_rules! l2 {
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

/// Returns the static translation for `ru`, `pl`, `nl`, `tr`, `ja`, `zh`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(super) const fn tr_intl(lang: ResolvedLang, key: TextKey) -> &'static str {
    match key {
        TextKey::SettingsTitle => l2!(
            lang,
            "[ НАСТРОЙКИ EVOKER SHELL ]",
            "[ USTAWIENIA EVOKER SHELL ]",
            "[ EVOKER SHELL INSTELLINGEN ]",
            "[ EVOKER SHELL AYARLARI ]",
            "[ EVOKER SHELL 設定 ]",
            "[ EVOKER SHELL 设置 ]"
        ),
        TextKey::TabGeneral => l2!(
            lang,
            "1:ОБЩИЕ",
            "1:OGÓLNE",
            "1:ALGEM.",
            "1:GENEL",
            "1:一般",
            "1:常规"
        ),
        TextKey::TabBars => l2!(
            lang,
            "2:ПАНЕЛИ",
            "2:PASKI",
            "2:BALKEN",
            "2:BARLAR",
            "2:バー",
            "2:顶底栏"
        ),
        TextKey::TabWidgets => l2!(
            lang,
            "3:ВИДЖЕТЫ",
            "3:WIDŻETY",
            "3:WIDGETS",
            "3:WIDGET",
            "3:ウィジェット",
            "3:小组件"
        ),
        TextKey::TabCapture => l2!(
            lang,
            "4:ЗАХВАТ",
            "4:ZAPIS",
            "4:OPNAME",
            "4:KAYIT",
            "4:録画",
            "4:录屏"
        ),
        TextKey::TabIdle => l2!(
            lang,
            "5:ПИТАНИЕ",
            "5:ENERGIA",
            "5:ENERGIE",
            "5:GÜÇ",
            "5:電源",
            "5:电源"
        ),
        TextKey::TabEffects => l2!(
            lang,
            "6:ЭФФЕКТЫ",
            "6:EFEKTY",
            "6:EFFECTEN",
            "6:EFEKT",
            "6:効果",
            "6:特效"
        ),
        TextKey::TabSystem => l2!(
            lang,
            "7:СИСТЕМА",
            "7:SYSTEM",
            "7:SYSTEEM",
            "7:SİSTEM",
            "7:システム",
            "7:系统"
        ),
        TextKey::HintEditing => l2!(
            lang,
            "ВВОД: ENTER/ESC",
            "EDYCJA: ENTER/ESC",
            "BEWERKEN: ENTER/ESC",
            "DÜZENLE: ENTER/ESC",
            "編集: ENTER/ESC",
            "编辑: ENTER/ESC"
        ),
        TextKey::HintModified => l2!(
            lang,
            "* ИЗМЕНЕНО  CTRL+S",
            "* ZMIENIONO  CTRL+S",
            "* GEWIJZIGD  CTRL+S",
            "* DEĞİŞTİ  CTRL+S",
            "* 変更あり  CTRL+S",
            "* 已修改  CTRL+S"
        ),
        TextKey::HintDefault => l2!(
            lang,
            "1-7 ВКЛ.  CTRL+S СОХР.",
            "1-7 KARTY  CTRL+S ZAPISZ",
            "1-7 TABS  CTRL+S OPSLAAN",
            "1-7 SEKME  CTRL+S KAYDET",
            "1-7 タブ  CTRL+S 保存",
            "1-7 标签  CTRL+S 保存"
        ),
        TextKey::BtnSaveApply => l2!(
            lang,
            "[СОХРАНИТЬ]",
            "[ZAPISZ I ZAST.]",
            "[OPSLAAN & TOEP.]",
            "[KAYDET VE UYG.]",
            "[保存して適用]",
            "[保存并应用]"
        ),
        TextKey::BtnDiscard => l2!(
            lang,
            "[ОТМЕНА]",
            "[ODRZUĆ]",
            "[HERSTEL]",
            "[VAZGEÇ]",
            "[破棄]",
            "[放弃]"
        ),
        TextKey::BtnClose => l2!(
            lang,
            "[ЗАКРЫТЬ]",
            "[ZAMKNIJ]",
            "[SLUITEN]",
            "[KAPAT]",
            "[閉じる]",
            "[关闭]"
        ),
        TextKey::BannerSaved => l2!(
            lang,
            "Настройки сохранены и применены",
            "Ustawienia zapisane i zastosowane",
            "Instellingen opgeslagen en toegepast",
            "Ayarlar kaydedildi ve uygulandı",
            "設定を保存して適用しました",
            "设置已保存并应用"
        ),
        TextKey::BannerDiscarded => l2!(
            lang,
            "Изменения отменены",
            "Zmiany odrzucone",
            "Wijzigingen hersteld",
            "Değişiklikler iptal edildi",
            "変更を破棄しました",
            "已放弃更改"
        ),
        TextKey::BannerPaletteRefreshed => l2!(
            lang,
            "Палитра обновлена",
            "Paleta odświeżona",
            "Palet vernieuwd",
            "Palet yenilendi",
            "パレットを更新しました",
            "调色板已刷新"
        ),
        TextKey::RowWallpaperDir => l2!(
            lang,
            "Папка обоев",
            "Folder tapet",
            "Achtergrondmap",
            "Duvar kağıdı klasörü",
            "壁紙フォルダ",
            "壁纸目录"
        ),
        TextKey::RowPaletteMode => l2!(
            lang,
            "Режим палитры",
            "Tryb palety",
            "Paletmodus",
            "Palet modu",
            "パレットモード",
            "调色板模式"
        ),
        TextKey::RowPaletteScheme => l2!(
            lang,
            "Цветовая тема",
            "Motyw kolorów",
            "Kleurenthema",
            "Renk teması",
            "カラースキーム",
            "色彩主题"
        ),
        TextKey::RowPaletteProfile => l2!(
            lang,
            "Профиль цветов",
            "Profil kolorów",
            "Kleurprofiel",
            "Renk profili",
            "カラープロファイル",
            "色彩风格"
        ),
        TextKey::RowRefreshPalette => l2!(
            lang,
            "Обновить цвета",
            "Odśwież kolory",
            "Kleuren vernieuwen",
            "Renkleri yenile",
            "色を更新",
            "刷新配色"
        ),
        TextKey::BtnRefreshPalette => l2!(
            lang,
            "[ОБНОВИТЬ ПАЛИТРУ]",
            "[ODŚWIEŻ PALETĘ]",
            "[PALET VERNIEUWEN]",
            "[PALETİ YENİLE]",
            "[パレット更新]",
            "[刷新调色板]"
        ),
        TextKey::RowFontPrimary => l2!(
            lang,
            "Основной шрифт",
            "Główna czcionka",
            "Hoofdlettertype",
            "Ana yazı tipi",
            "メインフォント",
            "主字体"
        ),
        TextKey::RowFontSize => l2!(
            lang,
            "Размер шрифта",
            "Rozmiar czcionki",
            "Lettergrootte",
            "Yazı boyutu",
            "フォントサイズ",
            "字体大小"
        ),
        TextKey::RowAnimations => l2!(
            lang,
            "Анимации",
            "Animacje",
            "Animaties",
            "Animasyonlar",
            "アニメーション",
            "动画效果"
        ),
        TextKey::RowTerminal => l2!(
            lang,
            "Терминал",
            "Domyślny terminal",
            "Standaardterminal",
            "Varsayılan uçbirim",
            "既定の端末",
            "默认终端"
        ),
        TextKey::RowLockOnStartup => l2!(
            lang,
            "Блокировать при входе",
            "Blokuj przy starcie",
            "Vergrendel bij start",
            "Başlangıçta kilitle",
            "起動時にロック",
            "启动时锁屏"
        ),
        TextKey::RowLanguage => l2!(
            lang,
            "Язык интерфейса",
            "Język interfejsu",
            "Taal van interface",
            "Arayüz dili",
            "表示言語",
            "界面语言"
        ),
        TextKey::RowThemedApps => l2!(
            lang,
            "Темы приложений",
            "Motywy aplikacji",
            "App-thema's",
            "Temalı uygulamalar",
            "アプリテーマ",
            "应用主题"
        ),
        TextKey::BtnOpenWindow => l2!(
            lang,
            "[ОТКРЫТЬ ОКНО]",
            "[OTWÓRZ OKNO]",
            "[VENSTER OPENEN]",
            "[PENCEREYİ AÇ]",
            "[ウィンドウを開く]",
            "[打开窗口]"
        ),
        TextKey::ValAuto => l2!(
            lang,
            "авто",
            "automatyczny",
            "automatisch",
            "otomatik",
            "自動",
            "自动"
        ),
        TextKey::ValFixed => l2!(lang, "фикс.", "stały", "vast", "sabit", "固定", "固定"),
        TextKey::ValLight => l2!(lang, "светлая", "jasny", "licht", "açık", "ライト", "浅色"),
        TextKey::ValDark => l2!(lang, "тёмная", "ciemny", "donker", "koyu", "ダーク", "深色"),
        TextKey::ValVivid => l2!(
            lang,
            "яркий",
            "żywy",
            "levendig",
            "canlı",
            "ビビッド",
            "鲜艳"
        ),
        TextKey::ValWide => l2!(
            lang,
            "широкий",
            "szeroki",
            "breed",
            "geniş",
            "ワイド",
            "广色域"
        ),
        TextKey::ValMonochrome => l2!(
            lang,
            "монохром",
            "monochrom",
            "monochroom",
            "monokrom",
            "モノクロ",
            "单色"
        ),
        TextKey::ValShort => l2!(lang, "плавные", "krótkie", "kort", "kısa", "短い", "平滑"),
        TextKey::ValOff => l2!(lang, "откл.", "wyłączone", "uit", "kapalı", "オフ", "关闭"),
        TextKey::QuickPanelTitle => l2!(
            lang,
            "БЫСТРАЯ ПАНЕЛЬ",
            "SZYBKI PANEL",
            "SNELPANEEL",
            "HIZLI PANEL",
            "クイックパネル",
            "快捷面板"
        ),
        TextKey::QuickDnd => l2!(
            lang,
            "Не беспокоить (DND)",
            "Nie przeszkadzać",
            "Niet storen (DND)",
            "Rahatsız Etme (DND)",
            "おやすみモード",
            "勿扰模式 (DND)"
        ),
        TextKey::QuickCaffeine => l2!(
            lang,
            "Кофеин (без сна)",
            "Kofeina (bez snu)",
            "Cafeïne (geen slaap)",
            "Kafein (uykusuz)",
            "カフェイン",
            "防休眠 (Caffeine)"
        ),
        TextKey::QuickTheme => l2!(
            lang,
            "Тема (свет/тёмн)",
            "Motyw (jasny/ciemny)",
            "Thema (licht/donker)",
            "Tema (açık/koyu)",
            "テーマ (明/暗)",
            "主题 (浅色/深色)"
        ),
        TextKey::QuickNightLight => l2!(
            lang,
            "Ночной свет",
            "Tryb nocny",
            "Nachtlicht",
            "Gece ışığı",
            "ナイトライト",
            "护眼模式"
        ),
        TextKey::QuickThemedApps => l2!(
            lang,
            "Темы приложений",
            "Motywy aplikacji",
            "App-thema's",
            "Temalı uygulamalar",
            "アプリテーマ",
            "应用主题"
        ),
        TextKey::QuickPowerProfile => l2!(
            lang,
            "Профиль питания",
            "Profil zasilania",
            "Energieprofiel",
            "Güç profili",
            "電源プロファイル",
            "电源模式"
        ),
        TextKey::QuickOpen => l2!(lang, "ОТКР.", "OTWÓRZ", "OPEN", "AÇ", "開く", "打开"),
        TextKey::QuickPowerOff => l2!(lang, "ВЫКЛ", "WYŁ", "UIT", "KAPALI", "オフ", "关闭"),
        TextKey::ProfileSaver => l2!(
            lang,
            "Эконом",
            "Oszczędny",
            "Besparing",
            "Tasarruf",
            "省電力",
            "节能"
        ),
        TextKey::ProfileBalanced => l2!(
            lang,
            "Баланс",
            "Zrównow.",
            "Gebalanc.",
            "Dengeli",
            "バランス",
            "平衡"
        ),
        TextKey::ProfilePerformance => l2!(
            lang,
            "Максимум",
            "Wydajność",
            "Prestatie",
            "Performans",
            "高性能",
            "性能"
        ),
        TextKey::AppsTitle => l2!(
            lang,
            "[ ТЕМЫ ПРИЛОЖЕНИЙ ]",
            "[ MOTYWY APLIKACJI ]",
            "[ APP-THEMA'S ]",
            "[ TEMALI UYGULAMALAR ]",
            "[ アプリテーマ ]",
            "[ 应用主题 ]"
        ),
        TextKey::AppsSubtitle => l2!(
            lang,
            "Включайте нужное · Палитра из palette.json · Автобэкап",
            "Włącz wybrane · Paleta z palette.json · Z kopią zapasową",
            "Kies wat je wilt · Live palet uit palette.json · Met back-up",
            "İstediğini aç · palette.json canlı palet · Yedekli",
            "必要なアプリを有効化 · palette.json連動 · バックアップ付",
            "按需启用 · 联动 palette.json · 自动备份可恢复"
        ),
        TextKey::AppsEnableAll => l2!(
            lang,
            "ВКЛЮЧИТЬ ВСЕ",
            "WŁĄCZ WSZYSTKIE",
            "ALLES AAN",
            "TÜMÜNÜ AÇ",
            "すべて有効",
            "全部启用"
        ),
        TextKey::AppsDisableAll => l2!(
            lang,
            "ОТКЛЮЧИТЬ ВСЕ",
            "WYŁĄCZ WSZYSTKIE",
            "ALLES UIT",
            "TÜMÜNÜ KAPAT",
            "すべて無効",
            "全部禁用"
        ),
        TextKey::AppsClose => l2!(
            lang,
            "ЗАКРЫТЬ",
            "ZAMKNIJ",
            "SLUITEN",
            "KAPAT",
            "閉じる",
            "关闭"
        ),
        TextKey::AppsActiveCounter => l2!(
            lang,
            "АКТИВНО",
            "AKTYWNE",
            "ACTIEF",
            "AKTİF",
            "有効",
            "已启用"
        ),
        TextKey::AppsTileFastfetch => "Fastfetch (distro)",
        TextKey::AppsTileFastfetchLogo => "Fastfetch · Logo",
        TextKey::AppsTileNvim => "LazyVim / Neovim",
        TextKey::AppsTileRmpc => "rmpc (MPD TUI)",
        TextKey::AppsTileLazygit => "Lazygit (Git TUI)",
        TextKey::AppsTileYazi => l2!(
            lang,
            "Yazi (Файлы TUI)",
            "Yazi (Pliki TUI)",
            "Yazi (Bestanden)",
            "Yazi (Dosyalar)",
            "Yazi (ファイル)",
            "Yazi (文件管理)"
        ),
        TextKey::AppsTileBtop => l2!(
            lang,
            "btop (Монитор)",
            "btop (Monitor)",
            "btop (Monitor)",
            "btop (İzleyici)",
            "btop (モニター)",
            "btop (系统监控)"
        ),
        TextKey::AppsTileTerminals => l2!(
            lang,
            "Терминалы",
            "Terminale",
            "Terminals",
            "Uçbirimler",
            "端末",
            "终端配色"
        ),
        TextKey::AppsTileGtk => "GTK 3 & 4",
        TextKey::AppsTileDesktop => "Vesktop / Spicetify",
        TextKey::PowerTitle => l2!(
            lang,
            "[ ПИТАНИЕ И СЕССИЯ ]",
            "[ ZASILANIE I SESJA ]",
            "[ ENERGIE & SESSIE ]",
            "[ GÜÇ VE OTURUM ]",
            "[ 電源とセッション ]",
            "[ 电源与会话 ]"
        ),
        TextKey::PowerLock => l2!(
            lang,
            "Блокировать экран",
            "Zablokuj sesję",
            "Sessie vergrendelen",
            "Oturumu kilitle",
            "セッションをロック",
            "锁定会话"
        ),
        TextKey::PowerLogout => l2!(
            lang,
            "Выйти (niri)",
            "Wyloguj (niri)",
            "Uitloggen (niri)",
            "Oturumu kapat (niri)",
            "ログアウト (niri)",
            "注销会话 (niri)"
        ),
        TextKey::PowerSuspend => l2!(
            lang,
            "Спящий режим",
            "Uśpij komputer",
            "Slaapstand",
            "Askıya al",
            "サスペンド",
            "挂起系统"
        ),
        TextKey::PowerReboot => l2!(
            lang,
            "Перезагрузить",
            "Uruchom ponownie",
            "Herstarten",
            "Yeniden başlat",
            "再起動",
            "重启系统"
        ),
        TextKey::PowerOff => l2!(
            lang,
            "Выключить ПК",
            "Wyłącz komputer",
            "Uitschakelen",
            "Bilgisayarı kapat",
            "シャットダウン",
            "关闭电源"
        ),
        TextKey::ConfirmLogout => l2!(
            lang,
            "ВЫЙТИ ИЗ СЕССИИ?",
            "WYLOGOWAĆ SIĘ?",
            "NU UITLOGGEN?",
            "OTURUM KAPATILSIN MI?",
            "ログアウトしますか?",
            "确认注销会话?"
        ),
        TextKey::ConfirmReboot => l2!(
            lang,
            "ПЕРЕЗАГРУЗИТЬ?",
            "URUCHOMIĆ PONOWNIE?",
            "NU HERSTARTEN?",
            "YENİDEN BAŞLATILSIN MI?",
            "再起動しますか?",
            "确认重启系统?"
        ),
        TextKey::ConfirmPowerOff => l2!(
            lang,
            "ВЫКЛЮЧИТЬ ПК?",
            "WYŁĄCZYĆ KOMPUTER?",
            "UITSCHAKELEN?",
            "KAPATILSIN MI?",
            "シャットダウンしますか?",
            "确认关闭电源?"
        ),
        TextKey::LockIdle => l2!(
            lang,
            "ОЖИДАНИЕ",
            "GOTOWY",
            "GEREED",
            "HAZIR",
            "待機",
            "空闲"
        ),
        TextKey::LockTyping => l2!(
            lang,
            "ВВОД",
            "PISANIE",
            "TYPEN",
            "YAZIYOR",
            "入力中",
            "输入中"
        ),
        TextKey::LockCapsLock => l2!(
            lang,
            "CAPS LOCK",
            "CAPS LOCK",
            "CAPS LOCK",
            "CAPS LOCK",
            "CAPS LOCK",
            "大写锁定"
        ),
        TextKey::LockAuthenticating => l2!(
            lang,
            "ПРОВЕРКА",
            "SPRAWDZANIE",
            "VERIFIËREN",
            "DOĞRULAMA",
            "認証中",
            "验证中"
        ),
        TextKey::LockIncorrect => l2!(
            lang,
            "НЕВЕРНО",
            "BŁĘDNE",
            "ONJUIST",
            "YANLIŞ",
            "不一致",
            "密码错误"
        ),
        TextKey::LockFaillock => l2!(
            lang,
            "ПАУЗА",
            "CZEKAJ",
            "WACHT",
            "BEKLE",
            "待機中",
            "锁定等待"
        ),
        TextKey::EmptyMatches => l2!(
            lang,
            "0 совпадений",
            "0 wyników",
            "0 resultaten",
            "0 eşleşme",
            "一致なし",
            "无匹配项"
        ),
        TextKey::EmptyIpc => l2!(
            lang,
            "Неизвестная команда",
            "Nieznane polecenie",
            "Onbekend commando",
            "Bilinmeyen komut",
            "不明なIPCコマンド",
            "未知IPC命令"
        ),
        TextKey::EmptyClip => l2!(
            lang,
            "История пуста",
            "Brak historii",
            "Geen geschiedenis",
            "Geçmiş boş",
            "履歴なし",
            "无剪贴板记录"
        ),
    }
}
