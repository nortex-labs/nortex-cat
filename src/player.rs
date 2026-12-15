//! Плеер: что сейчас играет и кнопки ← ⏯ →.
//!
//! Главный источник — Windows (`Windows.Media.Control`): любая программа,
//! которая показывает плитку в «Громкости» Windows (Spotify, Яндекс Музыка,
//! музыка в браузере, AIMP…). Свой поток ждёт событий Windows и ничего не
//! опрашивает. Запасной источник — расширение Nortex Cat в браузере: на
//! музыкальных сайтах оно берёт название, исполнителя и обложку со страницы
//! (если Windows знает о вкладке мало или ничего).
//!
//! Плашку рисует [`crate::plate`].

use crate::sprites::Img;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

/// Что играет.
#[derive(Clone, Default)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Чья музыка: код программы у Windows (AUMID) или `web:<браузер>`.
    pub app: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_toggle: bool,
    /// Обложка 128×128 (премультиплицированный ARGB).
    pub cover: Option<Arc<Img>>,
    /// Сколько программ сейчас что-то показывают Windows.
    pub sources: usize,
    /// Данные только от расширения: кнопки — клавишами музыки.
    pub web: bool,
    /// Время: (позиция, длина) в секундах на момент `at`; None — программа не говорит.
    pub time: Option<(f64, f64)>,
    pub at: Option<Instant>,
    /// Можно перемотать (программа разрешает или есть расширение на вкладке).
    pub can_seek: bool,
    /// Вкладка с этой песней, где живёт расширение: (браузер, номер вкладки).
    pub link: Option<(String, i64)>,
    /// Лайк на сайте: None — сайт не даёт кнопку (или нет расширения).
    pub like: Option<bool>,
    /// Громкость на самом сайте (0..1) — от расширения.
    pub site_vol: Option<f32>,
}

impl Track {
    /// Позиция сейчас (секунды), с поправкой на то, сколько прошло.
    pub fn pos_now(&self) -> Option<(f64, f64)> {
        let (pos, dur) = self.time?;
        let gone = if self.playing { self.at.map_or(0.0, |t| t.elapsed().as_secs_f64()) } else { 0.0 };
        Some(((pos + gone).min(dur), dur))
    }
}

impl Track {
    /// Отпечаток для перерисовки: поменялось ли что-то видимое.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.title, &self.artist, &self.app, self.playing, self.can_prev, self.can_next, self.can_toggle, self.sources).hash(&mut h);
        self.cover.as_ref().map(|c| Arc::as_ptr(c) as usize).hash(&mut h);
        h.finish()
    }
}

/// Команда потоку плеера.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Refresh,
    Resubscribe,
    Toggle,
    Next,
    Prev,
    /// Следующая программа, если их несколько.
    Switch,
    /// Перемотать на столько секунд от начала песни.
    Seek(f64),
    Stop,
}

const COVER: u32 = 128;

static TX: Mutex<Option<Sender<Cmd>>> = Mutex::new(None);
static NOW: Mutex<Option<Track>> = Mutex::new(None);
static WEB: Mutex<Option<Web>> = Mutex::new(None);
static WEB_ART: Mutex<(String, Option<Arc<Img>>)> = Mutex::new((String::new(), None));
/// Окно плашки: ему поток шлёт «перерисуй».
static WAKE: AtomicIsize = AtomicIsize::new(0);
pub const WM_PLAYER: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Куда слать «перерисуй».
pub fn set_wake(hwnd: isize) {
    WAKE.store(hwnd, Ordering::Relaxed);
}

fn wake() {
    let h = WAKE.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as _, WM_PLAYER, 0, 0) };
    }
}

/// Запустить поток плеера (если ещё не запущен).
pub fn start() {
    let mut tx = lock(&TX);
    if tx.is_some() {
        return;
    }
    // проверка рядом с настоящей музыкой: тестовый котик Windows не слушает и не трогает
    if std::env::var_os("CLAUDECAT_DATA_DIR").is_some() && std::env::var_os("CLAUDECAT_PLAYER_WEB_ONLY").is_some() {
        return;
    }
    let (t, rx) = channel();
    let t2 = t.clone();
    if std::thread::Builder::new().name("player".into()).spawn(move || run(rx, t2)).is_ok() {
        *tx = Some(t);
    }
}

/// Остановить поток и забыть, что играло.
pub fn stop() {
    if let Some(t) = lock(&TX).take() {
        let _ = t.send(Cmd::Stop);
    }
    *lock(&NOW) = None;
    *lock(&WEB) = None;
}

pub fn send(c: Cmd) {
    if let Some(t) = lock(&TX).as_ref() {
        let _ = t.send(c);
    }
}

// ---------------------------------------------------------------- поток Windows

fn run(rx: Receiver<Cmd>, tx: Sender<Cmd>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let mgr = match Manager::RequestAsync().and_then(|a| a.join()) {
        Ok(m) => m,
        Err(e) => {
            crate::mood::note(&format!("плеер: Windows не даёт список музыки ({})", crate::drop::why(&e)));
            return;
        }
    };
    let t = tx.clone();
    let tok_s = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = t.send(Cmd::Resubscribe);
        Ok(())
    }));
    let t = tx.clone();
    let tok_c = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = t.send(Cmd::Refresh);
        Ok(())
    }));
    let mut st = Worker { mgr, tx, subs: Vec::new(), picked: None, cover: (String::new(), None) };
    st.resubscribe();
    st.refresh();
    loop {
        let Ok(first) = rx.recv() else { break };
        // пачку событий (смена песни шлёт их несколько) разбираем разом
        let mut cmds = vec![first];
        while cmds.len() < 64 {
            match rx.recv_timeout(Duration::from_millis(60)) {
                Ok(c) => cmds.push(c),
                Err(_) => break,
            }
        }
        if cmds.contains(&Cmd::Stop) {
            break;
        }
        if cmds.contains(&Cmd::Resubscribe) {
            st.resubscribe();
        }
        for c in cmds {
            st.act(c);
        }
        st.refresh();
    }
    st.unsubscribe();
    if let Ok(t) = tok_s {
        let _ = st.mgr.RemoveSessionsChanged(t);
    }
    if let Ok(t) = tok_c {
        let _ = st.mgr.RemoveCurrentSessionChanged(t);
    }
    *lock(&NOW) = None;
    wake();
}

struct Worker {
    mgr: Manager,
    tx: Sender<Cmd>,
    /// Программы, на чьи события подписаны: (сеанс, токен свойств, токен состояния).
    subs: Vec<(Session, i64, i64)>,
    /// Программа, которую выбрали щелчком (AUMID).
    picked: Option<String>,
    /// Обложка последней песни: (ключ песни, картинка).
    cover: (String, Option<Arc<Img>>),
}

fn aumid(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}

fn playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing)
}

impl Worker {
    fn sessions(&self) -> Vec<Session> {
        self.mgr.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default()
    }

    fn unsubscribe(&mut self) {
        for (s, a, b) in self.subs.drain(..) {
            let _ = s.RemoveMediaPropertiesChanged(a);
            let _ = s.RemovePlaybackInfoChanged(b);
        }
    }

    fn resubscribe(&mut self) {
        self.unsubscribe();
        for s in self.sessions() {
            let t = self.tx.clone();
            let a = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t.send(Cmd::Refresh);
                Ok(())
            }));
            let t = self.tx.clone();
            let b = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = t.send(Cmd::Refresh);
                Ok(())
            }));
            if let (Ok(a), Ok(b)) = (a, b) {
                self.subs.push((s, a, b));
            }
        }
    }

    /// Чью музыку показывать.
    fn chosen(&mut self) -> (Option<Session>, usize) {
        let all = self.sessions();
        let ids: Vec<String> = all.iter().map(aumid).collect();
        let plays: Vec<bool> = all.iter().map(playing).collect();
        let current = self.mgr.GetCurrentSession().ok().map(|s| aumid(&s));
        let i = pick(&ids, &plays, current.as_deref(), &mut self.picked);
        (i.map(|i| all[i].clone()), all.len())
    }

    fn act(&mut self, c: Cmd) {
        let (s, _) = self.chosen();
        let r = match (c, &s) {
            (Cmd::Toggle, Some(s)) => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
            (Cmd::Next, Some(s)) => s.TrySkipNextAsync().and_then(|a| a.join()),
            (Cmd::Prev, Some(s)) => s.TrySkipPreviousAsync().and_then(|a| a.join()),
            (Cmd::Switch, _) => {
                let ids: Vec<String> = self.sessions().iter().map(aumid).collect();
                let cur = s.as_ref().map(aumid).unwrap_or_default();
                let at = ids.iter().position(|x| *x == cur).map_or(0, |i| (i + 1) % ids.len().max(1));
                self.picked = ids.get(at).cloned();
                Ok(true)
            }
            (Cmd::Seek(sec), Some(s)) => {
                let start = s.GetTimelineProperties().and_then(|t| t.StartTime()).map_or(0, |d| d.Duration);
                s.TryChangePlaybackPositionAsync(start + (sec.max(0.0) * 1e7) as i64).and_then(|a| a.join())
            }
            _ => Ok(true),
        };
        if let Err(e) = r {
            crate::mood::note(&format!("плеер: кнопка {c:?} не сработала ({})", crate::drop::why(&e)));
        }
    }

    fn refresh(&mut self) {
        let (s, n) = self.chosen();
        let t = s.and_then(|s| self.read(&s, n));
        *lock(&NOW) = t;
        wake();
    }

    fn read(&mut self, s: &Session, sources: usize) -> Option<Track> {
        let app = aumid(s);
        let props = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()).ok();
        let txt = |r: windows::core::Result<windows::core::HSTRING>| r.map(|h| h.to_string().trim().to_string()).unwrap_or_default();
        let (title, mut artist, album) = match &props {
            Some(p) => (txt(p.Title()), txt(p.Artist()), txt(p.AlbumTitle())),
            None => Default::default(),
        };
        if artist.is_empty() {
            artist = props.as_ref().map(|p| txt(p.AlbumArtist())).unwrap_or_default();
        }
        let info = s.GetPlaybackInfo().ok()?;
        let st = info.PlaybackStatus().unwrap_or(Status::Closed);
        let ctl = info.Controls().ok();
        let can = |f: &dyn Fn(&windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls) -> windows::core::Result<bool>| {
            ctl.as_ref().is_some_and(|c| f(c).unwrap_or(false))
        };
        let key = format!("{app}\u{1}{title}\u{1}{artist}\u{1}{album}");
        // обложку перечитываем, пока её нет: Spotify отдаёт её чуть позже названия
        if self.cover.0 != key || self.cover.1.is_none() {
            let img = props.as_ref().and_then(|p| p.Thumbnail().ok()).and_then(|t| thumb_bytes(&t)).and_then(|b| decode(&b, COVER)).map(Arc::new);
            self.cover = (key, img);
        }
        Some(Track {
            title,
            artist,
            album,
            app,
            playing: st == Status::Playing,
            can_prev: can(&|c| c.IsPreviousEnabled()),
            can_next: can(&|c| c.IsNextEnabled()),
            can_toggle: can(&|c| c.IsPlayPauseToggleEnabled()) || can(&|c| c.IsPlayEnabled()) || can(&|c| c.IsPauseEnabled()),
            cover: self.cover.1.clone(),
            sources,
            web: false,
            time: timeline(s, st == Status::Playing),
            at: Some(Instant::now()),
            can_seek: can(&|c| c.IsPlaybackPositionEnabled()),
            link: None,
            like: None,
            site_vol: None,
        })
    }
}

/// Кого показать: выбранную щелчком программу, пока она играет или никто
/// другой не играет; иначе ту, что играет (сначала — «текущую» по мнению
/// Windows); иначе «текущую»; иначе первую.
pub fn pick(ids: &[String], plays: &[bool], current: Option<&str>, picked: &mut Option<String>) -> Option<usize> {
    if ids.is_empty() {
        return None;
    }
    let any_plays = plays.iter().any(|p| *p);
    if let Some(p) = picked.as_deref() {
        match ids.iter().position(|x| x == p) {
            Some(i) if plays[i] || !any_plays => return Some(i),
            // выбранная стоит, а заиграла другая — показываем ту, что играет
            _ => *picked = None,
        }
    }
    let cur = current.and_then(|c| ids.iter().position(|x| x == c));
    if let Some(i) = cur.filter(|&i| plays[i]) {
        return Some(i);
    }
    plays.iter().position(|p| *p).or(cur).or(Some(0))
}

/// Позиция и длина песни. Windows отдаёт позицию на момент последнего
/// обновления — досчитываем, сколько прошло с тех пор.
fn timeline(s: &Session, playing: bool) -> Option<(f64, f64)> {
    let t = s.GetTimelineProperties().ok()?;
    let secs = |d: windows::Foundation::TimeSpan| d.Duration as f64 / 1e7;
    let start = t.StartTime().map(secs).unwrap_or(0.0);
    let dur = t.EndTime().map(secs).ok()? - start;
    if !(1.0..=24.0 * 3600.0).contains(&dur) {
        return None;
    }
    let mut pos = t.Position().map(secs).ok()? - start;
    if playing {
        if let Ok(upd) = t.LastUpdatedTime() {
            let mut now = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime(&mut now) };
            let now = (now.dwHighDateTime as i64) << 32 | now.dwLowDateTime as i64;
            let gone = (now - upd.UniversalTime) as f64 / 1e7;
            if (0.0..6.0 * 3600.0).contains(&gone) {
                pos += gone;
            }
        }
    }
    Some((pos.clamp(0.0, dur), dur))
}

fn thumb_bytes(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Vec<u8>> {
    use windows::Storage::Streams::DataReader;
    let st = r.OpenReadAsync().and_then(|a| a.join()).ok()?;
    let len = st.Size().ok()?;
    if len == 0 || len > 8 << 20 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&st.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(len as u32).and_then(|a| a.join()).ok()?;
    let mut b = vec![0u8; len as usize];
    rd.ReadBytes(&mut b).ok()?;
    Some(b)
}

/// Картинка из байтов (JPEG, PNG…) → квадрат `size`×`size` по центру.
pub fn decode(bytes: &[u8], size: u32) -> Option<Img> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = f.CreateStream().ok()?;
        st.InitializeFromMemory(bytes).ok()?;
        let dec = f.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        // короткая сторона → size, лишнее по длинной обрежем
        let k = size as f64 / w.min(h) as f64;
        let (nw, nh) = (((w as f64 * k).round() as u32).max(size), ((h as f64 * k).round() as u32).max(size));
        let sc = f.CreateBitmapScaler().ok()?;
        sc.Initialize(&frame, nw, nh, WICBitmapInterpolationModeFant).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (nw * nh * 4) as usize];
        conv.CopyPixels(std::ptr::null(), nw * 4, &mut px).ok()?;
        let (ox, oy) = ((nw - size) / 2, (nh - size) / 2);
        let mut out = Vec::with_capacity((size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                let i = (((oy + y) * nw + ox + x) * 4) as usize;
                out.push(u32::from_le_bytes([px[i], px[i + 1], px[i + 2], px[i + 3]]));
            }
        }
        Some(Img { w: size as i32, h: size as i32, px: out, ox: 0, oy: 0 })
    }
}

// ---------------------------------------------------------------- расширение браузера

/// Что сообщило расширение с музыкального сайта.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Web {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: String,
    pub playing: bool,
    pub browser: String,
    pub tab: i64,
    pub at: Option<Instant>,
    /// (позиция, длина) в секундах на момент `at`.
    pub time: Option<(f64, f64)>,
    pub vol: Option<f32>,
    pub like: Option<bool>,
}

/// Событие `__music` от посредника расширения.
pub fn web_music(v: &serde_json::Value) {
    let s = |k: &str| v[k].as_str().unwrap_or("").chars().take(200).collect::<String>().trim().to_string();
    let w = Web {
        title: s("t"),
        artist: s("a"),
        album: s("al"),
        art: s("art"),
        playing: v["pl"].as_bool().unwrap_or(false),
        browser: s("b"),
        tab: v["tab"].as_i64().unwrap_or(0),
        at: Some(Instant::now()),
        time: match (v["p"].as_f64(), v["d"].as_f64()) {
            (Some(p), Some(d)) if d >= 1.0 && d <= 24.0 * 3600.0 => Some((p.clamp(0.0, d), d)),
            _ => None,
        },
        vol: v["v"].as_f64().map(|x| x.clamp(0.0, 1.0) as f32),
        like: v["lk"].as_bool(),
    };
    if w.title.is_empty() {
        return;
    }
    let mut cur = lock(&WEB);
    // играющая вкладка важнее вставшей на паузу
    if cur.as_ref().is_some_and(|c| c.playing && !w.playing && (c.browser != w.browser || c.tab != w.tab) && fresh(c)) {
        return;
    }
    if w.art.starts_with("https://") && lock(&WEB_ART).0 != w.art {
        fetch_art(w.art.clone());
    }
    *cur = Some(w);
    drop(cur);
    wake();
}

/// Вкладку закрыли: `web:<браузер>:<номер>`.
pub fn web_closed(session: &str) {
    let mut cur = lock(&WEB);
    if cur.as_ref().is_some_and(|c| format!("web:{}:{}", c.browser, c.tab) == session) {
        *cur = None;
        drop(cur);
        wake();
    }
}

/// Играющая вкладка пишет каждые несколько секунд; молчит дольше — уже не играет.
fn fresh(w: &Web) -> bool {
    let age = w.at.map_or(Duration::MAX, |t| t.elapsed());
    if w.playing {
        age < Duration::from_secs(15)
    } else {
        age < Duration::from_secs(15 * 60)
    }
}

fn fetch_art(url: String) {
    *lock(&WEB_ART) = (url.clone(), None);
    std::thread::spawn(move || {
        let img = crate::net::request(&url, None, 8000).ok().filter(|(code, b)| *code == 200 && !b.is_empty()).and_then(|(_, b)| decode(&b, COVER)).map(Arc::new);
        let mut a = lock(&WEB_ART);
        if a.0 == url {
            a.1 = img;
            drop(a);
            wake();
        }
    });
}

/// Музыка играет в браузере (там может жить расширение котика).
pub fn in_browser(app: &str) -> bool {
    is_browser(app)
}

fn is_browser(app: &str) -> bool {
    let a = app.to_lowercase();
    ["chrome", "msedge", "edge", "firefox", "308046b0af4a39cb", "yandex", "opera", "brave", "vivaldi", "web:"].iter().any(|b| a.contains(b))
}

/// Что показать: Windows, дополненная расширением, или одно расширение.
pub fn merge(smtc: Option<Track>, web: Option<&Web>, web_art: Option<Arc<Img>>) -> Option<Track> {
    let web = web.filter(|w| fresh(w));
    match (smtc, web) {
        (Some(mut t), Some(w)) if is_browser(&t.app) && !t.title.is_empty() => {
            // та же песня, а Windows не знает исполнителя или обложки — берём со страницы
            let same = t.title == w.title || t.title.contains(&w.title) || w.title.contains(&t.title);
            if same {
                // на вкладке живёт котик: перемотка, лайк и громкость — через сайт
                t.link = Some((w.browser.clone(), w.tab));
                t.like = w.like;
                t.site_vol = w.vol;
                if t.time.is_none() && w.time.is_some() {
                    t.time = w.time;
                    t.at = w.at;
                }
                t.can_seek |= w.time.is_some();
                if t.artist.is_empty() {
                    t.artist = w.artist.clone();
                }
                if t.album.is_empty() {
                    t.album = w.album.clone();
                }
                if t.cover.is_none() {
                    t.cover = web_art;
                }
            }
            Some(t)
        }
        (Some(t), _) if !t.title.is_empty() => Some(t),
        (smtc, Some(w)) => Some(Track {
            title: w.title.clone(),
            artist: w.artist.clone(),
            album: w.album.clone(),
            app: format!("web:{}", w.browser),
            playing: w.playing,
            can_prev: true,
            can_next: true,
            can_toggle: true,
            cover: web_art,
            sources: smtc.map_or(1, |t| t.sources.max(1)),
            web: true,
            time: w.time,
            at: w.at,
            can_seek: w.time.is_some(),
            link: Some((w.browser.clone(), w.tab)),
            like: w.like,
            site_vol: w.vol,
        }),
        (smtc, None) => smtc,
    }
}

/// Перемотать на `sec` секунд от начала: на вкладке с котиком — самим сайтом,
/// иначе — через Windows (если программа разрешает).
pub fn seek(t: &Track, sec: f64) {
    match &t.link {
        Some((b, tab)) => {
            crate::browser::command(b, *tab, "seek", sec);
            // сразу показать новое место, не дожидаясь вкладки
            if let Some(w) = lock(&WEB).as_mut() {
                if let Some((_, d)) = w.time {
                    w.time = Some((sec.clamp(0.0, d), d));
                    w.at = Some(Instant::now());
                }
            }
            wake();
        }
        None => send(Cmd::Seek(sec)),
    }
}

/// Лайк на сайте (поставить или снять).
pub fn like(t: &Track) {
    let Some((b, tab)) = &t.link else { return };
    if t.like.is_none() {
        return;
    }
    crate::browser::command(b, *tab, "like", 0.0);
    if let Some(w) = lock(&WEB).as_mut() {
        w.like = w.like.map(|l| !l);
    }
    wake();
}

/// Громкость на самом сайте: +`step` (0..1). None — нет вкладки с котиком.
pub fn site_volume(t: &Track, step: f32) -> Option<f32> {
    let (b, tab) = t.link.as_ref()?;
    let v = (t.site_vol? + step).clamp(0.0, 1.0);
    crate::browser::command(b, *tab, "vol", v as f64);
    if let Some(w) = lock(&WEB).as_mut() {
        w.vol = Some(v);
    }
    wake();
    Some(v)
}

/// Что играет сейчас (None — нечего показать).
pub fn track() -> Option<Track> {
    let smtc = lock(&NOW).clone();
    let web = lock(&WEB).clone();
    let art = {
        let a = lock(&WEB_ART);
        web.as_ref().filter(|w| w.art == a.0).and_then(|_| a.1.clone())
    };
    merge(smtc, web.as_ref(), art)
}

/// Имена exe программы — чтобы найти её звук в микшере Windows.
pub fn exes(app: &str) -> Vec<String> {
    let a = app.to_lowercase();
    let known: &[(&str, &str)] = &[
        ("msedge", "msedge.exe"),
        ("edge", "msedge.exe"),
        ("chrome", "chrome.exe"),
        ("firefox", "firefox.exe"),
        ("308046b0af4a39cb", "firefox.exe"),
        ("yandex", "browser.exe"),
        ("opera", "opera.exe"),
        ("brave", "brave.exe"),
        ("vivaldi", "vivaldi.exe"),
        ("spotify", "spotify.exe"),
        ("aimp", "aimp.exe"),
        ("zunemusic", "microsoft.media.player.exe"),
    ];
    let mut out: Vec<String> = known.iter().filter(|(k, _)| a.contains(k)).map(|(_, e)| e.to_string()).collect();
    let stem = a.rsplit(['\\', '/']).next().unwrap_or("").split('!').next().unwrap_or("").trim_start_matches("web:");
    let stem = stem.strip_suffix(".exe").unwrap_or(stem);
    if !stem.is_empty() && !stem.contains('_') {
        out.push(format!("{stem}.exe"));
    }
    out.dedup();
    out
}

/// Для подсказки: как зовут программу.
pub fn app_name(app: &str) -> String {
    let a = app.to_lowercase();
    for (k, n) in [
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("308046b0af4a39cb", "Firefox"),
        ("yandex", "Яндекс"),
        ("opera", "Opera"),
        ("spotify", "Spotify"),
        ("aimp", "AIMP"),
        ("zunemusic", "Медиаплеер"),
    ] {
        if a.contains(k) {
            return n.into();
        }
    }
    let stem = app.rsplit(['\\', '/']).next().unwrap_or(app).split('!').next().unwrap_or(app).trim_start_matches("web:");
    stem.strip_suffix(".exe").or_else(|| stem.strip_suffix(".EXE")).unwrap_or(stem).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn picks_what_plays() {
        let i = ids(&["Spotify.exe", "Chrome"]);
        let mut p = None;
        assert_eq!(pick(&i, &[false, true], Some("Spotify.exe"), &mut p), Some(1), "играющая важнее текущей");
        assert_eq!(pick(&i, &[false, false], Some("Chrome"), &mut p), Some(1));
        assert_eq!(pick(&i, &[false, false], None, &mut p), Some(0));
        // выбрали Spotify щелчком — держим, пока никто другой не играет
        p = Some("Spotify.exe".into());
        assert_eq!(pick(&i, &[false, false], Some("Chrome"), &mut p), Some(0));
        assert_eq!(pick(&i, &[false, true], Some("Chrome"), &mut p), Some(1));
        assert_eq!(p, None, "заиграла другая — выбор сброшен");
        assert_eq!(pick(&[], &[], None, &mut p), None);
    }

    fn web(title: &str, playing: bool) -> Web {
        Web { title: title.into(), artist: "Земфира".into(), playing, browser: "firefox".into(), tab: 3, at: Some(Instant::now()), ..Default::default() }
    }

    #[test]
    fn browser_fills_the_gaps() {
        let smtc = Track { title: "Хочешь?".into(), app: "308046B0AF4A39CB".into(), playing: true, ..Default::default() };
        let t = merge(Some(smtc.clone()), Some(&web("Хочешь?", true)), None).unwrap();
        assert_eq!((t.artist.as_str(), t.web), ("Земфира", false), "Windows + исполнитель со страницы");
        // другая песня на странице — не смешиваем
        assert_eq!(merge(Some(smtc), Some(&web("Ариведерчи", true)), None).unwrap().artist, "");
        // Windows молчит — показываем страницу
        let t = merge(None, Some(&web("Ариведерчи", true)), None).unwrap();
        assert!(t.web && t.can_toggle && t.app == "web:firefox");
        // Spotify с названием важнее страницы
        let sp = Track { title: "Song".into(), app: "Spotify.exe".into(), ..Default::default() };
        assert_eq!(merge(Some(sp), Some(&web("Ариведерчи", true)), None).unwrap().app, "Spotify.exe");
        // давно молчащая «играющая» вкладка устарела
        let mut old = web("Ариведерчи", true);
        old.at = Instant::now().checked_sub(Duration::from_secs(60));
        assert!(merge(None, Some(&old), None).is_none());
    }

    #[test]
    fn site_controls_come_with_the_tab() {
        let mut w = web("Хочешь?", true);
        w.time = Some((30.0, 200.0));
        w.vol = Some(0.4);
        w.like = Some(false);
        // Windows без времени (браузер) + вкладка с котиком: время, громкость, лайк — со страницы
        let smtc = Track { title: "Хочешь?".into(), app: "Chrome".into(), playing: true, ..Default::default() };
        let t = merge(Some(smtc), Some(&w), None).unwrap();
        assert_eq!((t.link.clone(), t.like, t.site_vol, t.can_seek), (Some(("firefox".to_string(), 3)), Some(false), Some(0.4), true));
        assert!(t.pos_now().is_some_and(|(p, d)| (30.0..31.0).contains(&p) && d == 200.0));
        // только страница
        let t = merge(None, Some(&w), None).unwrap();
        assert!(t.can_seek && t.link.is_some() && t.like == Some(false));
        // другая песня на странице — управлять ей с плашки нельзя
        let smtc = Track { title: "Другая".into(), app: "Chrome".into(), ..Default::default() };
        let t = merge(Some(smtc), Some(&w), None).unwrap();
        assert!(t.link.is_none() && !t.can_seek && t.like.is_none());
        // событие от посредника
        web_music(&serde_json::json!({"t": "Песня", "a": "Кто-то", "pl": true, "b": "chrome", "tab": 9, "p": 12.5, "d": 180.0, "v": 0.7, "lk": true}));
        let got = lock(&WEB).clone().unwrap();
        assert_eq!((got.time, got.vol, got.like), (Some((12.5, 180.0)), Some(0.7), Some(true)));
        *lock(&WEB) = None;
    }

    #[test]
    fn exe_names() {
        assert_eq!(exes("Spotify.exe"), vec!["spotify.exe"]);
        assert_eq!(exes("Chrome"), vec!["chrome.exe"]);
        assert_eq!(exes("308046B0AF4A39CB"), vec!["firefox.exe", "308046b0af4a39cb.exe"]);
        assert_eq!(exes("web:edge"), vec!["msedge.exe", "edge.exe"]);
        assert_eq!(exes(r"C:\Program Files\AIMP\AIMP.exe"), vec!["aimp.exe"]);
        assert_eq!(app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Медиаплеер");
        assert_eq!(app_name("Foobar2000.exe"), "Foobar2000");
    }
}
