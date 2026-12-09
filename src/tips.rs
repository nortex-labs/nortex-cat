//! «Советы кота»: по кнопке котик смотрит настройки Windows, автозагрузку,
//! установленные программы (и как давно ты их открывал) и железо — и
//! предлагает, что поменять, коротко объясняя зачем.
//!
//! Правила, без нейросети и интернета — работает на любом ПК. Меняем только
//! то, что можно без прав администратора (HKCU, параметры пользователя,
//! схема питания). Перед каждым изменением запоминаем старое значение в
//! `tips.json`: любое сделанное можно вернуть кнопкой, всё — одной кнопкой.
//! Удаление чужой программы запускает её собственный деинсталлятор и не
//! возвращается кнопкой — это честно написано рядом.
//!
//! Проверка: `CLAUDECAT_TIPS_ROOT=<ключ HKCU>` — все чтения и записи реестра
//! уходят в этот ключ, системные параметры (анимации, мышь, питание) тоже
//! пишутся туда, настоящие настройки не трогаются.

use serde_json::{json, Value};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::System::Registry::*;

// ---------------------------------------------------------------- что предлагаем

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Settings,
    Apps,
    Hardware,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Settings, Group::Apps, Group::Hardware];

    pub fn title(self) -> &'static str {
        match self {
            Group::Settings => "Настройки",
            Group::Apps => "Программы",
            Group::Hardware => "Железо",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Настройка: сделать / вернуть.
    Tweak,
    /// Убрать из автозагрузки (выключить, как в «Диспетчере задач»): сделать / вернуть.
    Startup(crate::autorun::Loc),
    /// Поставить замену через winget (и по желанию удалить старую).
    Replace { winget: String, alt: String, uninstall: Option<String> },
    /// Удалить программу её собственным деинсталлятором.
    Remove { uninstall: String },
    /// Просто совет (железо); можно открыть страницу.
    Info { uri: Option<&'static str> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    pub id: String,
    pub group: Group,
    pub title: String,
    pub why: String,
    pub kind: Kind,
    /// Сделано котиком (есть в журнале — можно вернуть).
    pub applied: bool,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub scanning: bool,
    pub scanned: Option<Instant>,
    pub tips: Vec<Tip>,
    /// Что сейчас делается или чем кончилось (id → текст, хорошо ли).
    pub notes: Vec<(String, String, bool)>,
    pub busy: Vec<String>,
    /// Что котик проверил: (что, подробно) — чтобы было понятно, что он делает.
    pub checked: Vec<(String, String)>,
}

static STATE: Mutex<View> = Mutex::new(View { scanning: false, scanned: None, tips: Vec::new(), notes: Vec::new(), busy: Vec::new(), checked: Vec::new() });

fn lock() -> std::sync::MutexGuard<'static, View> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn view() -> View {
    lock().clone()
}

pub fn note(id: &str, text: &str, ok: bool) {
    let mut s = lock();
    s.notes.retain(|n| n.0 != id);
    s.notes.push((id.to_string(), text.to_string(), ok));
}

fn set_busy(id: &str, on: bool) {
    let mut s = lock();
    s.busy.retain(|b| b != id);
    if on {
        s.busy.push(id.to_string());
    }
}

/// Сколько сделанного можно вернуть.
pub fn applied_count() -> usize {
    load_journal().len()
}

/// Проверить компьютер (в фоне).
pub fn scan() {
    {
        let mut s = lock();
        if s.scanning {
            return;
        }
        s.scanning = true;
    }
    std::thread::spawn(|| {
        let (tips, checked) = collect();
        let mut s = lock();
        s.tips = tips;
        s.checked = checked;
        s.scanning = false;
        s.scanned = Some(Instant::now());
    });
}

// ---------------------------------------------------------------- настройки

/// Значение DWORD в HKCU: какое нужно и чем считать отсутствие значения.
struct RegOp {
    key: &'static str,
    name: &'static str,
    val: u32,
    missing: u32,
}

const fn r(key: &'static str, name: &'static str, val: u32, missing: u32) -> RegOp {
    RegOp { key, name, val, missing }
}

const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const SEARCH: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";
const SS: &str =r"Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy";

/// Системные параметры, которые меняются не реестром.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sys {
    /// Анимации окон (SPI_SETCLIENTAREAANIMATION) → выкл.
    Anim,
    /// Залипание клавиш по 5×Shift → не спрашивать.
    StickyHotkey,
    /// «Повышенная точность указателя» → выкл.
    MouseAccel,
    /// Схема «Экономия энергии» на зарядке → «Сбалансированная».
    Power,
}

struct TweakDef {
    id: &'static str,
    /// Как назвать в списке «что проверил».
    short: &'static str,
    title: &'static str,
    why: &'static str,
    regs: &'static [RegOp],
    sys: &'static [Sys],
    /// Предлагать ли на этом ПК (кроме «уже сделано»).
    when: fn(&Facts) -> bool,
}

fn always(_: &Facts) -> bool {
    true
}

const TWEAKS: &[TweakDef] = &[
    TweakDef {
        id: "ext",
        short: "расширения файлов",
        title: "Показывать расширения файлов",
        why: "Будет видно, что «фото.jpg.exe» — программа, а не картинка. Так блохи не прячутся.",
        regs: &[r(ADV, "HideFileExt", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "ads",
        short: "реклама Windows",
        title: "Убрать рекламу и «советы» Windows",
        why: "Пропадут предложения в Пуске и в Параметрах — меньше отвлекает, и Windows сама не ставит лишних программ.",
        regs: &[
            r(CDM, "SubscribedContent-338388Enabled", 0, 1),
            r(CDM, "SubscribedContent-338389Enabled", 0, 1),
            r(CDM, "SubscribedContent-353694Enabled", 0, 1),
            r(CDM, "SubscribedContent-353696Enabled", 0, 1),
            r(CDM, "SystemPaneSuggestionsEnabled", 0, 1),
            r(CDM, "SoftLandingEnabled", 0, 1),
            r(CDM, "SilentInstalledAppsEnabled", 0, 1),
        ],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "bing",
        short: "Bing в поиске",
        title: "Искать в Пуске только на компьютере",
        why: "Поиск в Пуске перестанет отправлять набранное в Bing и подмешивать сайты — найдёт программы и файлы быстрее.",
        regs: &[r(SEARCH, "BingSearchEnabled", 0, 1), r(SEARCH, "CortanaConsent", 0, 1), r(r"Software\Microsoft\Windows\CurrentVersion\SearchSettings", "IsDynamicSearchBoxEnabled", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "startrec",
        short: "рекомендации в Пуске",
        title: "Убрать рекомендации из Пуска",
        why: "В Пуске пропадут «советы», предложения приложений и напоминания про учётную запись Microsoft — останется то, что ты закрепил.",
        regs: &[r(ADV, "Start_IrisRecommendations", 0, 1), r(ADV, "Start_AccountNotifications", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "lockads",
        short: "экран блокировки",
        title: "Без советов на экране блокировки",
        why: "На экране блокировки останутся картинка и часы, без «интересных фактов», советов и рекламы поверх.",
        regs: &[r(CDM, "RotatingLockScreenOverlayEnabled", 0, 1), r(CDM, "SubscribedContent-338387Enabled", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "scoobe",
        short: "«Давайте завершим настройку»",
        title: "Не показывать «Давайте завершим настройку устройства»",
        why: "После обновлений Windows больше не будет открывать на весь экран окно с предложениями OneDrive, Microsoft 365 и учётной записи.",
        regs: &[r(r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0, 1), r(CDM, "SubscribedContent-310093Enabled", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "onedriveads",
        short: "реклама в Проводнике",
        title: "Убрать рекламу OneDrive и Microsoft 365 в Проводнике",
        why: "Проводник перестанет показывать сверху предложения купить место в OneDrive и подписку.",
        regs: &[r(ADV, "ShowSyncProviderNotifications", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "copilot",
        short: "кнопка Copilot",
        title: "Убрать кнопку Copilot с панели задач",
        why: "Кнопка занимает место на панели и случайно открывает Copilot. Понадобится — он есть в Пуске.",
        // нет значения — кнопки нет (в новых Windows Copilot — обычная программа)
        regs: &[r(ADV, "ShowCopilotButton", 0, 0)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "adid",
        short: "рекламный ID",
        title: "Выключить рекламный идентификатор",
        why: "Программы не смогут узнавать тебя между собой, чтобы подбирать рекламу.",
        regs: &[r(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "widgets",
        short: "виджеты",
        title: "Убрать виджеты с панели задач",
        why: "Лента новостей держит в памяти браузер на 200–400 МБ, даже если её не открывать.",
        regs: &[r(ADV, "TaskbarDa", 0, 1)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "cliphist",
        short: "журнал буфера",
        title: "Журнал буфера обмена (Win+V)",
        why: "Win+V покажет последние скопированные вещи — нужное не потеряется, если скопировал поверх. Хранится только на этом ПК.",
        regs: &[r(r"Software\Microsoft\Clipboard", "EnableClipboardHistory", 1, 0)],
        sys: &[],
        when: always,
    },
    TweakDef {
        id: "gamedvr",
        short: "фоновая запись игр",
        title: "Выключить фоновую запись игр",
        why: "Windows всё время пишет последние секунды игры в память — это отнимает FPS. Если не сохраняешь клипы через Win+G, она не нужна.",
        regs: &[r(r"System\GameConfigStore", "GameDVR_Enabled", 0, 1), r(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", 0, 1)],
        sys: &[],
        when: |f| f.games,
    },
    TweakDef {
        id: "sticky",
        short: "залипание клавиш",
        title: "Не спрашивать про залипание клавиш",
        why: "Пять нажатий Shift в игре больше не выкинут на рабочий стол окно «Залипание клавиш».",
        regs: &[],
        sys: &[Sys::StickyHotkey],
        when: |f| f.games,
    },
    TweakDef {
        id: "mouseacc",
        short: "ускорение мыши",
        title: "Выключить ускорение мыши",
        why: "Прицел и курсор двигаются ровно за рукой: одно и то же движение — одно и то же расстояние.",
        regs: &[],
        sys: &[Sys::MouseAccel],
        when: |f| f.games,
    },
    TweakDef {
        id: "anim",
        short: "анимации",
        title: "Без анимаций и прозрачности",
        why: "На слабом компьютере окна будут открываться сразу, а видеокарте станет легче.",
        regs: &[r(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency", 0, 1)],
        sys: &[Sys::Anim],
        when: |f| f.weak,
    },
    TweakDef {
        id: "storagesense",
        short: "«Контроль памяти»",
        title: "Включить «Контроль памяти»",
        why: "Когда места мало, Windows сама уберёт временные файлы. Корзину и «Загрузки» котик настроил не трогать.",
        regs: &[r(SS, "01", 1, 0), r(SS, "2048", 30, 0), r(SS, "256", 0, 30), r(SS, "512", 0, 0)],
        sys: &[],
        when: |f| f.disk_tight,
    },
    TweakDef {
        id: "power",
        short: "схема питания",
        title: "Схема питания «Сбалансированная»",
        why: "Компьютер на зарядке, а стоит «Экономия энергии» — процессор работает вполсилы без всякой пользы.",
        regs: &[],
        sys: &[Sys::Power],
        when: always,
    },
];

// ---------------------------------------------------------------- программы

/// Каталог: по куску названия — что посоветовать.
struct AppRule {
    /// Куски названия (маленькими буквами), любой подходит.
    names: &'static [&'static str],
    /// Если такое тоже стоит — совет не нужен (уже есть замена).
    skip_if: &'static [&'static str],
    title: &'static str,
    why: &'static str,
    /// Замена через winget: (id, как назвать).
    alt: Option<(&'static str, &'static str)>,
}

const APPS: &[AppRule] = &[
    AppRule {
        names: &["winrar"],
        skip_if: &["7-zip", "nanazip"],
        title: "WinRAR → 7-Zip",
        why: "7-Zip бесплатный, открывает те же архивы, жмёт .7z сильнее и не просит купить лицензию.",
        alt: Some(("7zip.7zip", "7-Zip")),
    },
    AppRule {
        names: &["utorrent", "bittorrent"],
        skip_if: &["qbittorrent"],
        title: "uTorrent → qBittorrent",
        why: "qBittorrent качает так же, но без рекламы и платных «Pro». В uTorrent когда-то находили встроенный майнер.",
        alt: Some(("qBittorrent.qBittorrent", "qBittorrent")),
    },
    AppRule {
        names: &["adobe acrobat reader", "adobe reader"],
        skip_if: &["sumatrapdf"],
        title: "Acrobat Reader → SumatraPDF",
        why: "Acrobat тяжёлый и держит в фоне обновлялку. SumatraPDF открывает PDF мгновенно. Для подписей и форм Acrobat можно оставить.",
        alt: Some(("SumatraPDF.SumatraPDF", "SumatraPDF")),
    },
    AppRule {
        names: &["kmplayer", "gom player"],
        skip_if: &["vlc media player"],
        title: "Видеоплеер с рекламой → VLC",
        why: "VLC играет всё то же, бесплатно и без рекламы.",
        alt: Some(("VideoLAN.VLC", "VLC")),
    },
    AppRule {
        names: &["ccleaner"],
        skip_if: &[],
        title: "Удалить CCleaner",
        why: "Лоток котика и «Контроль памяти» Windows убирают то же самое. CCleaner висит в фоне, показывает рекламу и «чистит» реестр — пользы нет, а сломать может.",
        alt: None,
    },
    AppRule {
        names: &["advanced systemcare", "iobit", "wise care", "wise registry", "auslogics", "glary utilities", "ashampoo winoptimizer", "reg organizer", "registry cleaner", "pc cleaner", "kerish doctor"],
        skip_if: &[],
        title: "Удалить «ускоритель» компьютера",
        why: "Такие программы не ускоряют: висят в фоне, пугают «ошибками» и продают подписку. Полезное из них котик делает сам и без вреда.",
        alt: None,
    },
    AppRule {
        names: &["driver booster", "driverpack", "driver easy", "drivermax", "driver genius", "driver support"],
        skip_if: &[],
        title: "Удалить программу для драйверов",
        why: "Драйверы надёжнее брать из Центра обновления Windows и с сайта производителя. Такие программы ставят неподходящие драйверы и рекламу.",
        alt: None,
    },
    AppRule {
        names: &["daemon tools", "ultraiso", "poweriso"],
        skip_if: &[],
        title: "Удалить программу для образов дисков",
        why: "Windows сама открывает .iso двойным кликом. А эти программы часто тянут за собой рекламу и свои драйверы.",
        alt: None,
    },
    AppRule {
        names: &["mcafee", "norton", "360 total security", "avast free", "avast antivirus", "avg antivirus", "avg internet", "bytefence", "segurazo", "web companion", "pc app store"],
        skip_if: &[],
        title: "Лишний антивирус",
        why: "Встроенный Защитник Windows защищает не хуже, а этот тормозит компьютер и продаёт подписку. Два антивируса к тому же мешают друг другу.",
        alt: None,
    },
    AppRule {
        names: &["амиго", "amigo", "guard@mail.ru", "guard mail.ru", "спутник@mail.ru", "mail.ru агент", "менеджер браузеров", "яндекс.элементы", "elements yandex", "кнопка \"яндекс\"", "кнопка «яндекс»"],
        skip_if: &[],
        title: "Удалить программу «в нагрузку»",
        why: "Её поставил чужой установщик вместе с чем-то другим. Она меняет браузер и поиск и висит в фоне.",
        alt: None,
    },
    AppRule {
        names: &["punto switcher"],
        skip_if: &[],
        title: "Punto Switcher и Мяу-свитчер вместе",
        why: "Мяу-свитчер котика делает то же самое. Два переключателя раскладки мешают друг другу: исправляют одно слово дважды.",
        alt: None,
    },
    AppRule {
        names: &["skype"],
        skip_if: &[],
        title: "Удалить Skype",
        why: "Microsoft закрыл Skype в мае 2025 года — он больше не работает и не получает исправлений.",
        alt: None,
    },
    AppRule {
        names: &["adobe flash player", "microsoft silverlight", "adobe shockwave"],
        skip_if: &[],
        title: "Удалить устаревший плагин",
        why: "Его давно никто не поддерживает: обновлений нет, а дыры остались.",
        alt: None,
    },
    AppRule {
        names: &["java 8 update", "java(tm) 6", "java(tm) 7", "java 7 update"],
        skip_if: &[],
        title: "Старая Java",
        why: "Нужна редким программам, а дыры в старых версиях находят постоянно. Если не знаешь, зачем она, — удали; понадобится — программа сама попросит.",
        alt: None,
    },
];

/// Признаки игрового ПК.
const GAME_APPS: &[&str] = &["steam", "epic games launcher", "battle.net", "riot client", "ubisoft connect", "ea app", "gog galaxy", "rockstar games launcher", "xbox"];

// ---------------------------------------------------------------- что узнали о ПК

#[derive(Clone, Debug, Default)]
pub struct App {
    pub name: String,
    pub uninstall: String,
    pub location: String,
    pub size_kb: u64,
}

#[derive(Default)]
pub struct Facts {
    pub apps: Vec<App>,
    /// Запуски из Пуска и Проводника: (путь маленькими буквами, когда — unix).
    pub runs: Vec<(String, u64)>,
    pub games: bool,
    pub weak: bool,
    pub disk_tight: bool,
    pub ram_gb: f32,
    pub ram_busy: f32,
    pub sys_hdd: bool,
    pub battery_health: Option<f32>,
    pub now: u64,
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn facts() -> Facts {
    let mut f = Facts { now: unix_now(), ..Default::default() };
    f.apps = installed_apps();
    f.runs = user_assist();
    f.games = f.apps.iter().any(|a| {
        let n = a.name.to_lowercase();
        GAME_APPS.iter().any(|g| n.starts_with(g))
    });
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            f.ram_gb = m.ullTotalPhys as f32 / (1u64 << 30) as f32;
            f.ram_busy = m.dwMemoryLoad as f32;
        }
        let mut si: SYSTEM_INFO = std::mem::zeroed();
        GetSystemInfo(&mut si);
        f.weak = f.ram_gb < 7.5 || si.dwNumberOfProcessors <= 4;
    }
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    if let Some((free, total)) = disk_space(&format!("{sys}\\")) {
        f.disk_tight = total > 0 && (free * 100 / total < 15 || free < 20 << 30);
    }
    f.sys_hdd = seek_penalty(&sys) == Some(true);
    f.battery_health = crate::sensors::Sensors::new().sample().battery.as_ref().and_then(|b| b.health);
    f
}

fn disk_space(root: &str) -> Option<(u64, u64)> {
    let w = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, null_mut()) };
    (ok != 0).then_some((free, total))
}

/// Диск с «головками» (HDD): у SSD задержки на поиск нет. Без прав администратора.
fn seek_penalty(drive: &str) -> Option<bool> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let path = wide(&format!(r"\\.\{}", drive.trim_end_matches('\\')));
    unsafe {
        let h = CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        // STORAGE_PROPERTY_QUERY { StorageDeviceSeekPenaltyProperty = 7, PropertyStandardQuery = 0 }
        let query: [u32; 3] = [7, 0, 0];
        let mut out = [0u8; 12];
        let mut got = 0u32;
        let ok = DeviceIoControl(h, 0x002D_1400, query.as_ptr() as _, 12, out.as_mut_ptr() as _, 12, &mut got, null_mut());
        CloseHandle(h);
        (ok != 0 && got >= 9).then_some(out[8] != 0)
    }
}

/// Установленные программы (как в «Установленных приложениях»).
fn installed_apps() -> Vec<App> {
    const UN: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const UN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut out: Vec<App> = Vec::new();
    for (root, key) in [(HKEY_LOCAL_MACHINE, UN), (HKEY_LOCAL_MACHINE, UN32), (HKEY_CURRENT_USER, UN)] {
        for sub in subkeys(root, key) {
            let k = format!("{key}\\{sub}");
            let Some(name) = reg_str(root, &k, "DisplayName").filter(|n| !n.trim().is_empty()) else { continue };
            if reg_dword(root, &k, "SystemComponent") == Some(1) || reg_str(root, &k, "ParentKeyName").is_some() {
                continue;
            }
            let uninstall = reg_str(root, &k, "UninstallString").unwrap_or_default();
            let mut location = reg_str(root, &k, "InstallLocation").unwrap_or_default();
            if location.trim().is_empty() {
                // нет папки — берём её из значка
                if let Some(icon) = reg_str(root, &k, "DisplayIcon") {
                    let exe = icon.split(',').next().unwrap_or("").trim().trim_matches('"').to_string();
                    if let Some(dir) = std::path::Path::new(&exe).parent() {
                        location = dir.to_string_lossy().into_owned();
                    }
                }
            }
            let size_kb = reg_dword(root, &k, "EstimatedSize").unwrap_or(0) as u64;
            if out.iter().any(|a| a.name == name) {
                continue;
            }
            out.push(App { name: name.trim().to_string(), uninstall, location: location.trim().trim_matches('"').trim_end_matches('\\').to_string(), size_kb });
        }
    }
    out
}

/// ROT13 — так Windows прячет пути в UserAssist.
fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a' + 13) % 26) + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A' + 13) % 26) + b'A') as char,
            c => c,
        })
        .collect()
}

/// «{GUID папки}\Program\app.exe» → настоящий путь.
fn known_folder(path: &str) -> String {
    let Some(rest) = path.strip_prefix('{') else { return path.to_string() };
    let Some((guid, tail)) = rest.split_once('}') else { return path.to_string() };
    let Some(g) = parse_guid(guid) else { return path.to_string() };
    unsafe {
        let mut p: windows_sys::core::PWSTR = null_mut();
        if windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(&g, 0, null_mut(), &mut p) != 0 || p.is_null() {
            return path.to_string();
        }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        let dir = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
        format!("{dir}{tail}")
    }
}

fn parse_guid(s: &str) -> Option<windows_sys::core::GUID> {
    let h: String = s.chars().filter(|c| *c != '-').collect();
    if h.len() != 32 {
        return None;
    }
    u128::from_str_radix(&h, 16).ok().map(windows_sys::core::GUID::from_u128)
}

/// Что и когда ты запускал из Пуска и Проводника (UserAssist).
fn user_assist() -> Vec<(String, u64)> {
    const UA: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    let mut out: Vec<(String, u64)> = Vec::new();
    for g in subkeys(HKEY_CURRENT_USER, UA) {
        for (name, data) in values(HKEY_CURRENT_USER, &format!("{UA}\\{g}\\Count")) {
            if data.len() < 68 {
                continue;
            }
            let ft = u64::from_le_bytes(data[60..68].try_into().unwrap_or([0; 8]));
            if ft == 0 {
                continue;
            }
            let unix = (ft / 10_000_000).saturating_sub(11_644_473_600);
            let path = known_folder(&rot13(&name)).to_lowercase();
            out.push((path, unix));
        }
    }
    out
}

/// Когда последний раз запускал что-то из этой папки (или этот exe).
fn last_run(f: &Facts, path: &str) -> Option<u64> {
    let p = path.to_lowercase();
    if p.len() < 4 {
        return None;
    }
    f.runs.iter().filter(|(r, _)| r.starts_with(&p)).map(|(_, t)| *t).max()
}

fn days(secs: u64) -> u64 {
    secs / 86400
}

fn months_ago(d: u64) -> String {
    match d {
        0..=45 => format!("{d} дн."),
        _ => {
            let m = d / 30;
            format!("{m} {}", plural(m, "месяц", "месяца", "месяцев"))
        }
    }
}

fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    }
}

// ---------------------------------------------------------------- сбор советов

fn collect() -> (Vec<Tip>, Vec<(String, String)>) {
    let f = facts();
    let journal = load_journal();
    let applied = |id: &str| journal.iter().any(|j| j.id == id);
    let skip = load_skip();
    let mut tips = Vec::new();
    let mut checked = Vec::new();

    // настройки
    let (mut seen, mut fine) = (Vec::new(), 0);
    for t in TWEAKS {
        let done = applied(t.id);
        // Windows не даёт программам это менять или уже сделано за всех — не советуем
        if !done && (skip.iter().any(|s| s == t.id) || tweak_locked(t.id)) {
            continue;
        }
        if !done && !(t.when)(&f) {
            continue;
        }
        seen.push(t.short);
        if done || tweak_needed(t) {
            tips.push(Tip { id: t.id.into(), group: Group::Settings, title: t.title.into(), why: t.why.into(), kind: Kind::Tweak, applied: done });
        } else {
            fine += 1;
        }
    }
    checked.push((
        format!("Настройки Windows — {}", seen.len()),
        if fine == seen.len() { format!("{}. Всё уже как надо.", capitalize(&seen.join(", "))) } else { format!("{}. Уже как надо: {fine} из {}.", capitalize(&seen.join(", ")), seen.len()) },
    ));

    // автозагрузка: стартует с Windows, а сам ты её давно не открывал
    let startup = crate::fleas::startup_items_pub();
    let startup_on = startup.iter().filter(|s| s.on && !s.loc.machine()).count();
    checked.push((
        format!("Автозагрузка — {startup_on} {}", plural(startup_on as u64, "программа", "программы", "программ")),
        "Что стартует вместе с Windows, хотя ты сам не открывал это больше месяца.".to_string(),
    ));
    for s in startup {
        let id = format!("startup:{}", s.name);
        let done = applied(&id);
        if s.loc.machine() || s.path.is_empty() || (!s.on && !done) {
            continue;
        }
        let Some(last) = last_run(&f, &s.path) else { continue };
        let d = days(f.now.saturating_sub(last));
        if d >= 30 || done {
            tips.push(Tip {
                id,
                group: Group::Settings,
                title: format!("«{}» не запускать с Windows", s.name),
                why: format!("Стартует вместе с компьютером, а сам ты открывал её {} назад. Без неё Windows загрузится быстрее; понадобится — откроешь из Пуска.", months_ago(d)),
                kind: Kind::Startup(s.loc.clone()),
                applied: done,
            });
        }
    }

    // программы из каталога
    checked.push((
        format!("Установленные программы — {}", f.apps.len()),
        "Платные и с рекламой, у которых есть бесплатная замена (WinRAR, uTorrent, Acrobat…), «ускорители» и «чистильщики», лишние антивирусы, старая Java; большие программы, которые ты не открывал 4 месяца и дольше.".to_string(),
    ));
    let names: Vec<String> = f.apps.iter().map(|a| a.name.to_lowercase()).collect();
    for rule in APPS {
        let Some(app) = f.apps.iter().find(|a| {
            let n = a.name.to_lowercase();
            rule.names.iter().any(|k| n.contains(k)) && !n.contains("qbittorrent")
        }) else {
            continue;
        };
        if rule.skip_if.iter().any(|s| names.iter().any(|n| n.contains(s))) {
            continue;
        }
        let id = format!("app:{}", rule.title);
        let uninstall = (!app.uninstall.is_empty()).then(|| app.uninstall.clone());
        let kind = match (rule.alt, uninstall) {
            (Some((winget, alt)), un) => Kind::Replace { winget: winget.into(), alt: alt.into(), uninstall: un },
            (None, Some(un)) => Kind::Remove { uninstall: un },
            (None, None) => continue,
        };
        let title = if rule.alt.is_none() && !rule.title.contains(&app.name) { format!("{} — {}", rule.title, app.name) } else { rule.title.to_string() };
        tips.push(Tip { id: id.clone(), group: Group::Apps, title, why: rule.why.into(), kind, applied: applied(&id) });
    }

    // забытые большие программы: запускал из Пуска, но давно
    let mut forgotten: Vec<(&App, u64)> = f
        .apps
        .iter()
        .filter(|a| a.size_kb >= 300 * 1024 && !a.location.is_empty() && !a.uninstall.is_empty())
        .filter_map(|a| last_run(&f, &a.location).map(|t| (a, days(f.now.saturating_sub(t)))))
        .filter(|(_, d)| *d >= 120)
        .collect();
    forgotten.sort_by_key(|(a, _)| std::cmp::Reverse(a.size_kb));
    for (a, d) in forgotten.into_iter().take(6) {
        if tips.iter().any(|t| t.title.contains(&a.name)) {
            continue;
        }
        tips.push(Tip {
            id: format!("old:{}", a.name),
            group: Group::Apps,
            title: format!("Удалить {}?", a.name),
            why: format!("Ты не открывал её {}, а она занимает {}.", months_ago(d), crate::sensors::fmt_bytes(a.size_kb * 1024)),
            kind: Kind::Remove { uninstall: a.uninstall.clone() },
            applied: false,
        });
    }

    // железо
    if f.sys_hdd {
        tips.push(Tip {
            id: "hw:ssd".into(),
            group: Group::Hardware,
            title: "Windows стоит на жёстком диске (HDD)".into(),
            why: "SSD под Windows — самое заметное улучшение для такого ПК: загрузка и запуск программ быстрее в 3–5 раз. Хватит недорогого SSD на 500 ГБ.".into(),
            kind: Kind::Info { uri: None },
            applied: false,
        });
    }
    if f.ram_gb > 0.0 && f.ram_gb < 15.0 && f.ram_busy >= 75.0 {
        tips.push(Tip {
            id: "hw:ram".into(),
            group: Group::Hardware,
            title: format!("Мало памяти: {:.0} ГБ, занято {:.0}%", f.ram_gb.round(), f.ram_busy),
            why: "Когда память кончается, Windows сбрасывает её на диск — и всё тормозит. Ещё одна планка на 8–16 ГБ это лечит; проверь, есть ли свободный слот.".into(),
            kind: Kind::Info { uri: None },
            applied: false,
        });
    }
    if let Some(h) = f.battery_health.filter(|h| *h < 70.0) {
        tips.push(Tip {
            id: "hw:battery".into(),
            group: Group::Hardware,
            title: format!("Батарея держит {h:.0}% от новой"),
            why: "Ноутбук садится заметно быстрее, чем раньше. Замена батареи вернёт прежнее время работы.".into(),
            kind: Kind::Info { uri: None },
            applied: false,
        });
    }
    let mut hw = vec![if f.sys_hdd { "Windows на жёстком диске (HDD)".to_string() } else { "Windows на SSD".to_string() }];
    if f.ram_gb > 0.0 {
        hw.push(format!("память {:.0} ГБ, занято {:.0}%", f.ram_gb.round(), f.ram_busy));
    }
    hw.push(match f.battery_health {
        Some(h) => format!("батарея держит {h:.0}% от новой"),
        None => "батареи нет или Windows не знает её износ".to_string(),
    });
    checked.push(("Железо".to_string(), format!("{}.", capitalize(&hw.join(", ")))));
    (tips, checked)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Настройку уже решили за весь компьютер или Windows её охраняет.
fn tweak_locked(id: &str) -> bool {
    match id {
        // Виджеты: выключены правилом для всего ПК, не установлены, или
        // Windows 11 (служба UCPD) не даёт сторонним программам их трогать.
        "widgets" => {
            if test_root().is_some() {
                return false;
            }
            let policy = reg_dword(HKEY_LOCAL_MACHINE, r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests") == Some(0);
            let installed = subkeys(HKEY_CURRENT_USER, r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")
                .iter()
                .any(|k| k.starts_with("MicrosoftWindows.Client.WebExperience"));
            let ucpd = reg_dword(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\UCPD", "Start").is_some_and(|s| s != 4);
            policy || !installed || ucpd
        }
        // поиск в интернете уже выключен правилом
        "bing" => {
            test_root().is_none()
                && (reg_dword(HKEY_CURRENT_USER, r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions") == Some(1)
                    || reg_dword(HKEY_LOCAL_MACHINE, r"SOFTWARE\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions") == Some(1))
        }
        _ => false,
    }
}

// Советы, которые Windows не дала сделать: больше не предлагаем.
fn skip_path() -> std::path::PathBuf {
    crate::config::data_dir().join("tips_skip.json")
}

fn load_skip() -> Vec<String> {
    std::fs::read_to_string(skip_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn add_skip(id: &str) {
    let mut s = load_skip();
    if !s.iter().any(|x| x == id) {
        s.push(id.to_string());
        let _ = std::fs::write(skip_path(), serde_json::to_string(&s).unwrap_or_default());
    }
}

/// Отказ Windows «нет доступа» — так и останется, советовать бесполезно.
const DENIED: &str = "Windows не даёт программам менять эту настройку — убрал совет.";

// ---------------------------------------------------------------- сделать и вернуть

/// Сделать настройку или убрать из автозагрузки (с записью в журнал).
pub fn apply(id: &str) -> Result<(), String> {
    let tip = lock().tips.iter().find(|t| t.id == id).cloned().ok_or("Совет устарел — проверь ещё раз")?;
    let mut undo = Vec::new();
    let r = match &tip.kind {
        Kind::Tweak => apply_tweak(id, &mut undo),
        Kind::Startup(loc) => crate::autorun::set_enabled(loc, false).map(|_| undo.push(Undo::Startup(loc_to_json(loc)))),
        _ => Err("Это делается другой кнопкой".into()),
    };
    if r.is_err() {
        // сделали половину — откатываем
        for u in undo.into_iter().rev() {
            let _ = run_undo(&u);
        }
        if r.as_ref().err().is_some_and(|e| e == DENIED) {
            add_skip(id);
            lock().tips.retain(|t| t.id != id);
            crate::mood::note(&format!("советы: Windows не дала «{}» — больше не предлагаю", tip.title));
        }
        return r;
    }
    let mut j = load_journal();
    j.retain(|e| e.id != id);
    j.push(Entry { id: id.into(), title: tip.title.clone(), undo });
    save_journal(&j);
    mark(id, true);
    crate::mood::note(&format!("советы: сделано «{}»", tip.title));
    Ok(())
}

/// Вернуть как было.
pub fn undo(id: &str) -> Result<(), String> {
    let mut j = load_journal();
    let Some(i) = j.iter().position(|e| e.id == id) else { return Ok(()) };
    let e = j.remove(i);
    let mut err = None;
    for u in e.undo.iter().rev() {
        if let Err(x) = run_undo(u) {
            err = Some(x);
        }
    }
    if let Some(x) = err {
        j.insert(i.min(j.len()), e);
        save_journal(&j);
        return Err(x);
    }
    save_journal(&j);
    mark(id, false);
    crate::mood::note(&format!("советы: вернул «{}»", e.title));
    Ok(())
}

/// Сделать все настройки, которые предложены.
pub fn apply_all() -> (usize, Vec<String>) {
    let ids: Vec<String> = lock().tips.iter().filter(|t| !t.applied && matches!(t.kind, Kind::Tweak | Kind::Startup(_))).map(|t| t.id.clone()).collect();
    let mut ok = 0;
    let mut errs = Vec::new();
    for id in ids {
        match apply(&id) {
            Ok(()) => ok += 1,
            Err(e) => errs.push(e),
        }
    }
    (ok, errs)
}

/// Вернуть всё, что котик сделал (в обратном порядке).
pub fn undo_all() -> (usize, Vec<String>) {
    let ids: Vec<String> = load_journal().into_iter().rev().map(|e| e.id).collect();
    let mut ok = 0;
    let mut errs = Vec::new();
    for id in ids {
        match undo(&id) {
            Ok(()) => ok += 1,
            Err(e) => errs.push(e),
        }
    }
    (ok, errs)
}

fn mark(id: &str, on: bool) {
    let mut s = lock();
    if let Some(t) = s.tips.iter_mut().find(|t| t.id == id) {
        t.applied = on;
    }
}

/// Поставить замену через winget (в фоне). Вернуть — удалить её тем же winget.
pub fn install(id: &str) {
    let Some(Kind::Replace { winget, alt, .. }) = lock().tips.iter().find(|t| t.id == id).map(|t| t.kind.clone()) else { return };
    let id = id.to_string();
    set_busy(&id, true);
    note(&id, &format!("Ставлю {alt}…"), true);
    std::thread::spawn(move || {
        let r = winget_run(&["install", "--id", &winget, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]);
        set_busy(&id, false);
        match r {
            Ok(()) => {
                let mut j = load_journal();
                j.retain(|e| e.id != id);
                j.push(Entry { id: id.clone(), title: format!("Поставлен {alt}"), undo: vec![Undo::Winget(winget.clone())] });
                save_journal(&j);
                mark(&id, true);
                note(&id, &format!("{alt} поставлен. Старую программу можно удалить кнопкой рядом."), true);
                crate::mood::note(&format!("советы: поставлен {alt}"));
            }
            Err(e) => note(&id, &format!("Не получилось поставить {alt}: {e}"), false),
        }
    });
}

/// Запустить собственный деинсталлятор программы (обратно не вернуть).
pub fn uninstall(id: &str) {
    let cmd = lock().tips.iter().find(|t| t.id == id).and_then(|t| match &t.kind {
        Kind::Remove { uninstall } => Some(uninstall.clone()),
        Kind::Replace { uninstall, .. } => uninstall.clone(),
        _ => None,
    });
    let Some(cmd) = cmd else { return };
    if test_root().is_some() {
        note(id, "Тест: деинсталлятор не запускаю", true);
        return;
    }
    let ok = crate::win::spawn(&cmd, None, 0);
    note(id, if ok { "Открыл удаление — дальше в окне программы." } else { "Не получилось открыть удаление. Удали в «Установленных приложениях»." }, ok);
    if !ok {
        crate::win::open_uri("ms-settings:appsfeatures");
    }
}

fn winget_run(args: &[&str]) -> Result<(), String> {
    if test_root().is_some() {
        return Ok(()); // проверка: ничего не ставим
    }
    match crate::updates::run_winget(args, Duration::from_secs(20 * 60))? {
        (0, _) => Ok(()),
        (c, out) => {
            let last = out.lines().map(|l| l.rsplit('\r').next().unwrap_or("").trim()).filter(|l| l.len() > 3 && !l.starts_with('-')).last().unwrap_or("").to_string();
            Err(if last.is_empty() { format!("код 0x{:08X}", c as u32) } else { last })
        }
    }
}

// ---------------------------------------------------------------- журнал

#[derive(Clone, Debug, PartialEq)]
enum Undo {
    /// Вернуть DWORD (None — значения не было).
    Reg { key: String, name: String, prev: Option<u32> },
    Sys { what: String, prev: Vec<i64> },
    Startup(Value),
    Winget(String),
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    id: String,
    title: String,
    undo: Vec<Undo>,
}

fn journal_path() -> std::path::PathBuf {
    crate::config::data_dir().join("tips.json")
}

fn load_journal() -> Vec<Entry> {
    let v: Value = std::fs::read(journal_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    v.as_array().map(|a| a.iter().filter_map(entry_from).collect()).unwrap_or_default()
}

fn save_journal(j: &[Entry]) {
    let v: Vec<Value> = j.iter().map(entry_to).collect();
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    let _ = std::fs::write(journal_path(), serde_json::to_vec_pretty(&v).unwrap_or_default());
}

fn entry_to(e: &Entry) -> Value {
    let undo: Vec<Value> = e
        .undo
        .iter()
        .map(|u| match u {
            Undo::Reg { key, name, prev } => json!({"t": "reg", "key": key, "name": name, "prev": prev}),
            Undo::Sys { what, prev } => json!({"t": "sys", "what": what, "prev": prev}),
            Undo::Startup(loc) => json!({"t": "startup", "loc": loc}),
            Undo::Winget(id) => json!({"t": "winget", "id": id}),
        })
        .collect();
    json!({"id": e.id, "title": e.title, "undo": undo})
}

fn entry_from(v: &Value) -> Option<Entry> {
    let undo = v["undo"]
        .as_array()?
        .iter()
        .filter_map(|u| {
            let s = |k: &str| u[k].as_str().map(str::to_string);
            Some(match u["t"].as_str()? {
                "reg" => Undo::Reg { key: s("key")?, name: s("name")?, prev: u["prev"].as_u64().map(|x| x as u32) },
                "sys" => Undo::Sys { what: s("what")?, prev: u["prev"].as_array()?.iter().filter_map(Value::as_i64).collect() },
                "startup" => Undo::Startup(u["loc"].clone()),
                "winget" => Undo::Winget(s("id")?),
                _ => return None,
            })
        })
        .collect();
    Some(Entry { id: v["id"].as_str()?.into(), title: v["title"].as_str().unwrap_or("").into(), undo })
}

fn loc_to_json(loc: &crate::autorun::Loc) -> Value {
    use crate::autorun::Loc;
    match loc {
        Loc::Reg { machine, key, approved, value } => json!({"k": "reg", "machine": machine, "key": key, "approved": approved, "value": value}),
        Loc::Folder { machine, file, approved } => json!({"k": "folder", "machine": machine, "file": file, "approved": approved}),
        Loc::None => Value::Null,
    }
}

fn loc_from_json(v: &Value) -> Option<crate::autorun::Loc> {
    use crate::autorun::Loc;
    let s = |k: &str| v[k].as_str().map(str::to_string);
    let machine = v["machine"].as_bool().unwrap_or(false);
    match v["k"].as_str()? {
        "reg" => Some(Loc::Reg { machine, key: s("key")?, approved: s("approved")?, value: s("value")? }),
        "folder" => Some(Loc::Folder { machine, file: s("file")?, approved: s("approved")? }),
        _ => None,
    }
}

fn run_undo(u: &Undo) -> Result<(), String> {
    match u {
        Undo::Reg { key, name, prev } => {
            let r = match prev {
                Some(v) => reg_set_dword(key, name, *v),
                None => reg_delete(key, name),
            };
            settings_changed();
            r
        }
        Undo::Sys { what, prev } => sys_set(what, prev),
        Undo::Startup(loc) => {
            let loc = loc_from_json(loc).ok_or("Котик не помнит, где была запись автозагрузки")?;
            crate::autorun::set_enabled(&loc, true)
        }
        Undo::Winget(id) => winget_run(&["uninstall", "--id", id, "-e", "--silent", "--accept-source-agreements", "--disable-interactivity"]),
    }
}

// ---------------------------------------------------------------- настройки: применение

fn tweak(id: &str) -> Option<&'static TweakDef> {
    TWEAKS.iter().find(|t| t.id == id)
}

/// Настройка ещё не такая, как советуем.
fn tweak_needed(t: &TweakDef) -> bool {
    let regs = t.regs.iter().any(|op| reg_dword(HKEY_CURRENT_USER, &rkey(op.key), op.name).unwrap_or(op.missing) != op.val);
    let sys = t.sys.iter().any(|s| sys_needed(*s));
    // «Контроль памяти»: главное — включён ли он
    if t.id == "storagesense" {
        return reg_dword(HKEY_CURRENT_USER, &rkey(SS), "01").unwrap_or(0) != 1;
    }
    if t.regs.is_empty() {
        sys
    } else {
        regs || sys
    }
}

fn apply_tweak(id: &str, undo: &mut Vec<Undo>) -> Result<(), String> {
    let t = tweak(id).ok_or("Нет такой настройки")?;
    for op in t.regs {
        let prev = reg_dword(HKEY_CURRENT_USER, &rkey(op.key), op.name);
        if prev == Some(op.val) {
            continue;
        }
        reg_set_dword(op.key, op.name, op.val)?;
        undo.push(Undo::Reg { key: op.key.into(), name: op.name.into(), prev });
    }
    for s in t.sys {
        if !sys_needed(*s) {
            continue;
        }
        let what = sys_name(*s);
        let prev = sys_get(what).ok_or("Windows не сказала, как было")?;
        let new = sys_target(*s, &prev);
        sys_set(what, &new)?;
        undo.push(Undo::Sys { what: what.into(), prev });
    }
    settings_changed();
    Ok(())
}

fn sys_name(s: Sys) -> &'static str {
    match s {
        Sys::Anim => "anim",
        Sys::StickyHotkey => "sticky",
        Sys::MouseAccel => "mouse",
        Sys::Power => "power",
    }
}

const SKF_HOTKEYACTIVE: i64 = 0x4;
const POWER_SAVER: u128 = 0xa1841308_3541_4fab_bc81_f71556f20b4a;
const BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;

fn sys_needed(s: Sys) -> bool {
    let Some(v) = sys_get(sys_name(s)) else { return false };
    match s {
        Sys::Anim => v.first() == Some(&1),
        Sys::StickyHotkey => v.get(1).is_some_and(|f| f & SKF_HOTKEYACTIVE != 0),
        Sys::MouseAccel => v.get(2).is_some_and(|a| *a != 0),
        // экономия энергии, а ПК на зарядке
        Sys::Power => vec_to_guid(&v) == Some(POWER_SAVER) && on_ac(),
    }
}

fn sys_target(s: Sys, prev: &[i64]) -> Vec<i64> {
    match s {
        Sys::Anim => vec![0],
        Sys::StickyHotkey => vec![prev.first().copied().unwrap_or(8), prev.get(1).copied().unwrap_or(0) & !SKF_HOTKEYACTIVE],
        Sys::MouseAccel => vec![0, 0, 0],
        Sys::Power => guid_to_vec(BALANCED),
    }
}

fn guid_to_vec(g: u128) -> Vec<i64> {
    vec![(g & 0xFFFF_FFFF_FFFF_FFFF) as u64 as i64, (g >> 64) as u64 as i64]
}

fn vec_to_guid(v: &[i64]) -> Option<u128> {
    Some(((*v.get(1)? as u64 as u128) << 64) | (*v.first()? as u64 as u128))
}

fn on_ac() -> bool {
    let mut s: windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::Power::GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 1 }
}

/// Текущее значение системного параметра (в тестовом режиме — из тестового ключа).
fn sys_get(what: &str) -> Option<Vec<i64>> {
    if test_root().is_some() {
        let k = r"Software\ClaudeCatTestSys";
        return reg_str(HKEY_CURRENT_USER, &rkey(k), what).map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::Win32::UI::Accessibility::STICKYKEYS;
    unsafe {
        match what {
            "anim" => {
                let mut on = 0i32;
                (SystemParametersInfoW(0x1042, 0, &mut on as *mut _ as _, 0) != 0).then(|| vec![on as i64])
            }
            "sticky" => {
                let mut sk: STICKYKEYS = std::mem::zeroed();
                sk.cbSize = std::mem::size_of::<STICKYKEYS>() as u32;
                (SystemParametersInfoW(SPI_GETSTICKYKEYS, sk.cbSize, &mut sk as *mut _ as _, 0) != 0).then(|| vec![sk.cbSize as i64, sk.dwFlags as i64])
            }
            "mouse" => {
                let mut m = [0i32; 3];
                (SystemParametersInfoW(SPI_GETMOUSE, 0, m.as_mut_ptr() as _, 0) != 0).then(|| m.iter().map(|x| *x as i64).collect())
            }
            "power" => {
                use windows_sys::Win32::System::Power::PowerGetActiveScheme;
                let mut g: *mut windows_sys::core::GUID = null_mut();
                if PowerGetActiveScheme(null_mut(), &mut g) != 0 || g.is_null() {
                    return None;
                }
                let gu = *g;
                windows_sys::Win32::Foundation::LocalFree(g as _);
                let v = ((gu.data1 as u128) << 96) | ((gu.data2 as u128) << 80) | ((gu.data3 as u128) << 64) | u64::from_be_bytes(gu.data4) as u128;
                Some(guid_to_vec(v))
            }
            _ => None,
        }
    }
}

fn sys_set(what: &str, v: &[i64]) -> Result<(), String> {
    if test_root().is_some() {
        let s: Vec<String> = v.iter().map(|x| x.to_string()).collect();
        return reg_set_str(r"Software\ClaudeCatTestSys", what, &s.join(","));
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    use windows_sys::Win32::UI::Accessibility::STICKYKEYS;
    const SAVE: u32 = 3; // SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
    let ok = unsafe {
        match what {
            "anim" => SystemParametersInfoW(0x1043, 0, v.first().copied().unwrap_or(1) as usize as _, SAVE) != 0,
            "sticky" => {
                let mut sk: STICKYKEYS = std::mem::zeroed();
                sk.cbSize = std::mem::size_of::<STICKYKEYS>() as u32;
                sk.dwFlags = v.get(1).copied().unwrap_or(0) as u32;
                SystemParametersInfoW(SPI_SETSTICKYKEYS, sk.cbSize, &mut sk as *mut _ as _, SAVE) != 0
            }
            "mouse" => {
                let mut m = [0i32; 3];
                for (i, x) in v.iter().take(3).enumerate() {
                    m[i] = *x as i32;
                }
                SystemParametersInfoW(SPI_SETMOUSE, 0, m.as_mut_ptr() as _, SAVE) != 0
            }
            "power" => {
                let Some(g) = vec_to_guid(v) else { return Err("Котик не помнит схему питания".into()) };
                let gu = windows_sys::core::GUID::from_u128(g);
                windows_sys::Win32::System::Power::PowerSetActiveScheme(null_mut(), &gu) == 0
            }
            _ => false,
        }
    };
    if ok {
        Ok(())
    } else {
        Err("Windows не дала поменять эту настройку".into())
    }
}

/// Сказать Проводнику и панели задач, что настройки поменялись.
fn settings_changed() {
    if test_root().is_some() {
        return;
    }
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    for area in ["ShellState", "TraySettings", "ImmersiveColorSet"] {
        let w = wide(area);
        let mut res = 0usize;
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, w.as_ptr() as isize, SMTO_ABORTIFHUNG, 500, &mut res) };
    }
    unsafe { windows_sys::Win32::UI::Shell::SHChangeNotify(0x0800_0000 /* SHCNE_ASSOCCHANGED */, 0, null(), null()) };
}

// ---------------------------------------------------------------- реестр

fn test_root() -> Option<String> {
    std::env::var("CLAUDECAT_TIPS_ROOT").ok().filter(|s| !s.trim().is_empty())
}

/// Ключ HKCU с учётом тестового режима.
fn rkey(key: &str) -> String {
    match test_root() {
        Some(t) => format!("{t}\\{key}"),
        None => key.to_string(),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn reg_dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (k, n) = (wide(key), wide(name));
    let mut v = 0u32;
    let mut sz = 4u32;
    let r = unsafe { RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut _ as _, &mut sz) };
    (r == 0).then_some(v)
}

pub(crate) fn reg_str(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (k, n) = (wide(key), wide(name));
    let mut sz = 0u32;
    unsafe {
        if RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, null_mut(), null_mut(), &mut sz) != 0 {
            return None;
        }
        let mut buf = vec![0u16; (sz as usize / 2) + 1];
        let mut sz2 = (buf.len() * 2) as u32;
        if RegGetValueW(root, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, null_mut(), buf.as_mut_ptr() as _, &mut sz2) != 0 {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn reg_set_dword(key: &str, name: &str, v: u32) -> Result<(), String> {
    let (k, n) = (wide(&rkey(key)), wide(name));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, &v as *const _ as _, 4) };
    reg_result(r)
}

fn reg_set_str(key: &str, name: &str, v: &str) -> Result<(), String> {
    let (k, n, w) = (wide(&rkey(key)), wide(name), wide(v));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) };
    reg_result(r)
}

fn reg_delete(key: &str, name: &str) -> Result<(), String> {
    let (k, n) = (wide(&rkey(key)), wide(name));
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) };
    if r == 2 {
        return Ok(()); // уже нет
    }
    reg_result(r)
}

fn reg_result(r: u32) -> Result<(), String> {
    match r {
        0 => Ok(()),
        5 => Err(DENIED.into()),
        c => Err(format!("Windows не дала поменять (ошибка {c})")),
    }
}

fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let k = wide(key);
    unsafe {
        let mut h: HKEY = null_mut();
        if RegOpenKeyExW(root, k.as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return out;
        }
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut n = buf.len() as u32;
            if RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..n as usize]));
        }
        RegCloseKey(h);
    }
    out
}

/// Значения ключа: имя и сырые байты.
fn values(root: HKEY, key: &str) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let k = wide(key);
    unsafe {
        let mut h: HKEY = null_mut();
        if RegOpenKeyExW(root, k.as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 1024];
            let mut nl = name.len() as u32;
            let mut data = [0u8; 512];
            let mut dl = data.len() as u32;
            let r = RegEnumValueW(h, i, name.as_mut_ptr(), &mut nl, null(), null_mut(), data.as_mut_ptr(), &mut dl);
            if r == 259 {
                break; // ERROR_NO_MORE_ITEMS
            }
            if r != 0 {
                continue; // слишком длинное — пропускаем
            }
            out.push((String::from_utf16_lossy(&name[..nl as usize]), data[..dl as usize].to_vec()));
        }
        RegCloseKey(h);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rot13_and_known_folders() {
        assert_eq!(rot13("P:\\Hfref\\nqzva"), "C:\\Users\\admin");
        assert_eq!(rot13(&rot13("Привет, Steam.exe")), "Привет, Steam.exe");
        let p = known_folder("{6D809377-6AF0-444B-8957-A3773F02200E}\\7-Zip\\7zFM.exe");
        assert!(p.to_lowercase().ends_with("program files\\7-zip\\7zfm.exe"), "{p}");
    }

    #[test]
    fn journal_round_trip() {
        let e = Entry {
            id: "ext".into(),
            title: "t".into(),
            undo: vec![
                Undo::Reg { key: "K".into(), name: "N".into(), prev: None },
                Undo::Reg { key: "K".into(), name: "M".into(), prev: Some(1) },
                Undo::Sys { what: "mouse".into(), prev: vec![6, 10, 1] },
                Undo::Winget("7zip.7zip".into()),
            ],
        };
        assert_eq!(entry_from(&entry_to(&e)), Some(e));
        let loc = crate::autorun::Loc::Reg { machine: false, key: "a".into(), approved: "b".into(), value: "c".into() };
        assert_eq!(loc_from_json(&loc_to_json(&loc)), Some(loc));
    }

    #[test]
    fn guid_round_trip() {
        assert_eq!(vec_to_guid(&guid_to_vec(BALANCED)), Some(BALANCED));
    }

    #[test]
    fn every_tweak_has_text() {
        for t in TWEAKS {
            assert!(!t.title.is_empty() && t.why.len() > 20, "{}", t.id);
            assert!(!t.regs.is_empty() || !t.sys.is_empty(), "{}", t.id);
        }
        for a in APPS {
            assert!(a.names.iter().all(|n| *n == n.to_lowercase()), "{}", a.title);
        }
    }

    /// Настоящий реестр не трогаем: всё в HKCU\Software\ClaudeCatTipsTest.
    #[test]
    #[ignore]
    fn live_apply_and_undo_in_test_key() {
        let dir = std::env::temp_dir().join("claudecat_tips_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("CLAUDECAT_DATA_DIR", &dir);
        std::env::set_var("CLAUDECAT_TIPS_ROOT", r"Software\ClaudeCatTipsTest");
        let _ = reg_set_dword(ADV, "HideFileExt", 1);
        let _ = reg_set_str(r"Software\ClaudeCatTestSys", "mouse", "6,10,1");
        lock().tips = vec![
            Tip { id: "ext".into(), group: Group::Settings, title: "ext".into(), why: String::new(), kind: Kind::Tweak, applied: false },
            Tip { id: "mouseacc".into(), group: Group::Settings, title: "m".into(), why: String::new(), kind: Kind::Tweak, applied: false },
            Tip { id: "adid".into(), group: Group::Settings, title: "a".into(), why: String::new(), kind: Kind::Tweak, applied: false },
        ];
        assert!(tweak_needed(tweak("ext").unwrap()));
        let (ok, errs) = apply_all();
        assert_eq!((ok, errs.len()), (3, 0), "{errs:?}");
        assert_eq!(reg_dword(HKEY_CURRENT_USER, &rkey(ADV), "HideFileExt"), Some(0));
        assert_eq!(sys_get("mouse"), Some(vec![0, 0, 0]));
        assert!(!tweak_needed(tweak("ext").unwrap()));
        assert_eq!(applied_count(), 3);
        let (ok, errs) = undo_all();
        assert_eq!((ok, errs.len()), (3, 0), "{errs:?}");
        assert_eq!(reg_dword(HKEY_CURRENT_USER, &rkey(ADV), "HideFileExt"), Some(1));
        assert_eq!(sys_get("mouse"), Some(vec![6, 10, 1]));
        // значения не было — после отката его снова нет
        assert_eq!(reg_dword(HKEY_CURRENT_USER, &rkey(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo"), "Enabled"), None);
        assert_eq!(applied_count(), 0);
        let k = wide(r"Software\ClaudeCatTipsTest");
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn live_collect() {
        for t in collect().0 {
            println!("[{:?}] {} — {} ({:?})", t.group, t.title, t.why, t.kind);
        }
    }
}
