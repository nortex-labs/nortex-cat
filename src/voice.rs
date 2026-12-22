//! Голосовой ввод для «Будильника»: зажал Ctrl+Alt+Пробел, сказал, отпустил.
//!
//! - Звук пишем с микрофона по умолчанию (waveIn: Windows сама отдаёт 16 кГц
//!   моно — ровно то, что нужно Whisper). Микрофон открыт, только пока
//!   клавиша зажата.
//! - Распознаёт Whisper (whisper.cpp, модель base) прямо на этом компьютере,
//!   в фоновом потоке. Модель загружается в память на время распознавания и
//!   сразу выгружается: в покое котик не тяжелеет.
//! - Модель (~142 МБ) скачивается один раз с huggingface.co при включении.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Media::Audio::*;

pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
/// Модель base весит около 142 МБ; меньше 100 МБ — файл битый.
const MODEL_MIN: u64 = 100 << 20;
const RATE: u32 = 16_000;
/// Дольше 15 секунд не слушаем.
pub const MAX_SECS: u64 = 15;

/// Где лежит модель: рядом с котиком в %LOCALAPPDATA% (не в Roaming — она большая).
pub fn model_path() -> PathBuf {
    if let Some(d) = std::env::var_os("CLAUDECAT_MODEL_DIR") {
        return PathBuf::from(d).join("ggml-base.bin");
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join(r"ClaudeCat\models\ggml-base.bin")
}

pub fn model_ready() -> bool {
    std::fs::metadata(model_path()).is_ok_and(|m| m.len() >= MODEL_MIN)
}

// ---------------------------------------------------------------- скачивание

#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    Missing,
    Downloading { done: u64, total: u64 },
    Ready,
    Failed(String),
}

/// Сколько скачано и сколько всего.
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

impl Progress {
    pub const fn new() -> Progress {
        Progress { done: AtomicU64::new(0), total: AtomicU64::new(0) }
    }
}

static DL_ON: AtomicBool = AtomicBool::new(false);
static DL: Progress = Progress::new();
static DL_ERR: Mutex<Option<String>> = Mutex::new(None);

pub fn model_state() -> Model {
    if DL_ON.load(Ordering::Relaxed) {
        return Model::Downloading { done: DL.done.load(Ordering::Relaxed), total: DL.total.load(Ordering::Relaxed) };
    }
    if model_ready() {
        return Model::Ready;
    }
    match DL_ERR.lock().ok().and_then(|g| g.clone()) {
        Some(e) => Model::Failed(e),
        None => Model::Missing,
    }
}

/// Скачать модель в фоне (если ещё не качается и не скачана).
pub fn download() {
    if model_ready() || DL_ON.swap(true, Ordering::Relaxed) {
        return;
    }
    DL.done.store(0, Ordering::Relaxed);
    DL.total.store(0, Ordering::Relaxed);
    if let Ok(mut g) = DL_ERR.lock() {
        *g = None;
    }
    std::thread::spawn(|| {
        // сеть бывает капризной: до 5 попыток с паузой
        let mut r = Err(String::new());
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(15));
            }
            r = fetch(MODEL_URL, &model_path(), MODEL_MIN, &DL);
            if r.is_ok() {
                break;
            }
            crate::mood::note(&format!("голос: попытка {} не удалась: {:?}", attempt + 1, r));
        }
        if let Err(e) = &r {
            crate::mood::note(&format!("голос: модель не скачалась: {e}"));
            if let Ok(mut g) = DL_ERR.lock() {
                *g = Some(e.clone());
            }
        } else {
            crate::mood::note("голос: модель скачана");
        }
        DL_ON.store(false, Ordering::Relaxed);
    });
}

/// Удалить скачанную модель (место на диске).
pub fn delete_model() {
    let _ = std::fs::remove_file(model_path());
}

/// Скачать файл; меньше `min` байт — не он.
pub fn fetch(url: &str, to: &std::path::Path, min: u64, pr: &Progress) -> Result<(), String> {
    use std::io::Write;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;
    // WinHTTP, а не WinInet: huggingface отправляет на ссылку длиннее 2083 символов,
    // а WinInet такие не открывает.
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let rest = url.strip_prefix("https://").ok_or("нужна https-ссылка")?;
    let (host, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("part");
    /// Закрывает дескрипторы WinHTTP при выходе.
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let session = H(WinHttpOpen(wide("NortexCat").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err("нет доступа в интернет".into());
        }
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        let conn = H(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
        if conn.0.is_null() {
            return Err(format!("сайт с моделью не отвечает (соединение, {})", windows_sys::Win32::Foundation::GetLastError()));
        }
        let req = H(WinHttpOpenRequest(conn.0, wide("GET").as_ptr(), wide(&path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        let err = || windows_sys::Win32::Foundation::GetLastError();
        if req.0.is_null() {
            return Err(format!("сайт с моделью не отвечает (запрос, {})", err()));
        }
        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0 {
            return Err(format!("сайт с моделью не отвечает (отправка, {})", err()));
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return Err(format!("сайт с моделью не отвечает (ответ, {})", err()));
        }
        let query = |what: u32| -> u64 {
            let mut v: u32 = 0;
            let mut len: u32 = 4;
            if WinHttpQueryHeaders(req.0, what | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut v as *mut u32 as _, &mut len, null_mut()) != 0 {
                v as u64
            } else {
                0
            }
        };
        let status = query(WINHTTP_QUERY_STATUS_CODE);
        if status != 200 {
            return Err(format!("сайт ответил {status}"));
        }
        pr.total.store(query(WINHTTP_QUERY_CONTENT_LENGTH), Ordering::Relaxed);
        let mut file = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&part).map_err(|e| e.to_string())?);
        let mut buf = vec![0u8; 1 << 16];
        let mut done = 0u64;
        let mut res = Ok(());
        loop {
            let mut n = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 {
                res = Err("связь оборвалась".to_string());
                break;
            }
            if n == 0 {
                break;
            }
            if let Err(e) = file.write_all(&buf[..n as usize]) {
                res = Err(e.to_string());
                break;
            }
            done += n as u64;
            pr.done.store(done, Ordering::Relaxed);
        }
        let flushed = file.flush().map_err(|e| e.to_string());
        drop(file);
        let total = pr.total.load(Ordering::Relaxed);
        let res = res.and(flushed).and_then(|_| {
            if done < min || (total > 0 && done != total) {
                Err("скачалось не целиком".into())
            } else {
                std::fs::rename(&part, to).map_err(|e| e.to_string())
            }
        });
        if res.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        res
    }
}

// ---------------------------------------------------------------- микрофон

/// Запись с микрофона по умолчанию, 16 кГц моно.
pub struct Recorder {
    h: HWAVEIN,
    hdrs: Vec<Box<WAVEHDR>>,
    bufs: Vec<Vec<i16>>,
    /// Порядок, в котором буферы отданы Windows.
    queue: std::collections::VecDeque<usize>,
    out: Vec<i16>,
    pub started: Instant,
}

const BUF: usize = (RATE / 10) as usize; // 0,1 с

impl Recorder {
    pub fn start() -> Result<Recorder, String> {
        let fmt = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h: HWAVEIN = std::ptr::null_mut();
        let r = unsafe { waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
        if r != 0 {
            return Err(if r == 2 /* BADDEVICEID */ { "Микрофона нет".into() } else { "Микрофон не открылся — может, Windows запретила к нему доступ".into() });
        }
        let mut rec = Recorder { h, hdrs: Vec::new(), bufs: Vec::new(), queue: Default::default(), out: Vec::new(), started: Instant::now() };
        for i in 0..8 {
            rec.bufs.push(vec![0i16; BUF]);
            let mut hdr: Box<WAVEHDR> = Box::new(unsafe { std::mem::zeroed() });
            hdr.lpData = rec.bufs[i].as_mut_ptr() as _;
            hdr.dwBufferLength = (BUF * 2) as u32;
            rec.hdrs.push(hdr);
            rec.queue_buf(i);
        }
        unsafe { waveInStart(h) };
        Ok(rec)
    }

    fn queue_buf(&mut self, i: usize) {
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        let hdr: *mut WAVEHDR = &mut *self.hdrs[i];
        unsafe {
            (*hdr).dwFlags = 0;
            (*hdr).dwBytesRecorded = 0;
            waveInPrepareHeader(self.h, hdr, size);
            waveInAddBuffer(self.h, hdr, size);
        }
        self.queue.push_back(i);
    }

    /// Забрать записанное (и вернуть буферы Windows). Звать часто, раз в 30–50 мс.
    pub fn poll(&mut self) {
        self.collect(true);
    }

    fn collect(&mut self, requeue: bool) {
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        while let Some(&i) = self.queue.front() {
            let hdr: *mut WAVEHDR = &mut *self.hdrs[i];
            if unsafe { (*hdr).dwFlags } & WHDR_DONE == 0 {
                break;
            }
            self.queue.pop_front();
            let n = unsafe { (*hdr).dwBytesRecorded } as usize / 2;
            self.out.extend_from_slice(&self.bufs[i][..n.min(BUF)]);
            unsafe { waveInUnprepareHeader(self.h, hdr, size) };
            if requeue {
                self.queue_buf(i);
            }
        }
    }

    pub fn secs(&self) -> f32 {
        self.out.len() as f32 / RATE as f32
    }

    /// Остановить и отдать звук (−1…1).
    pub fn finish(mut self) -> Vec<f32> {
        unsafe { waveInReset(self.h) };
        self.collect(false);
        self.out.iter().map(|&s| s as f32 / 32768.0).collect()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.h.is_null() {
            return;
        }
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        unsafe {
            waveInReset(self.h);
            for hdr in &mut self.hdrs {
                waveInUnprepareHeader(self.h, &mut **hdr, size);
            }
            waveInClose(self.h);
        }
        self.h = std::ptr::null_mut();
    }
}

// ---------------------------------------------------------------- распознавание

/// Whisper на тишине и шуме иногда «слышит» титры из своих учебных данных.
const PHANTOMS: &[&str] = &["субтитр", "продолжение следует", "спасибо за просмотр", "подписывайтесь", "редактор", "dimatorzok"];

/// Громкость (среднеквадратичная).
fn rms(s: &[f32]) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
}

/// Подготовить звук: тихий — подтянуть, короткий — дополнить тишиной до секунды
/// (Whisper не любит совсем короткие куски).
pub fn prepare(mut s: Vec<f32>) -> Result<Vec<f32>, String> {
    if s.len() < (RATE as usize) * 4 / 10 {
        return Err("Слишком коротко: зажми клавиши и говори, пока держишь".into());
    }
    if rms(&s) < 0.003 {
        return Err("Тихо — микрофон не слышит. Проверь, какой микрофон основной (страница «Уши»)".into());
    }
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 0.0 && peak < 0.5 {
        let k = (0.7 / peak).min(8.0);
        s.iter_mut().for_each(|v| *v *= k);
    }
    let pad = (RATE as usize) / 4;
    let mut out = vec![0.0; pad];
    out.extend(s);
    out.resize(out.len().max(RATE as usize + pad) + pad, 0.0);
    Ok(out)
}

/// Распознать речь. Модель загружается на время и выгружается при выходе.
pub fn transcribe(samples: &[f32]) -> Result<String, String> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    if !model_ready() {
        return Err("Модель для голоса ещё не скачана".into());
    }
    // логи whisper.cpp глушим: котику их некуда писать
    whisper_rs::install_logging_hooks();
    let path = model_path();
    let ctx = WhisperContext::new_with_params(&path, WhisperContextParameters::default()).map_err(|e| format!("Модель не загрузилась: {e}"))?;
    let mut st = ctx.create_state().map_err(|e| e.to_string())?;
    let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    p.set_n_threads((cores.saturating_sub(1)).clamp(1, 6) as i32);
    p.set_language(Some("ru"));
    p.set_print_progress(false);
    p.set_print_realtime(false);
    p.set_print_special(false);
    p.set_print_timestamps(false);
    p.set_no_context(true);
    p.set_single_segment(true);
    p.set_no_timestamps(true);
    p.set_suppress_blank(true);
    // подсказка: как обычно звучат фразы для будильника
    p.set_initial_prompt("Через 20 минут чай. В 18:00 созвон. Каждый час вода. Завтра в 9 позвонить.");
    st.full(p, samples).map_err(|e| format!("Не получилось распознать: {e}"))?;
    let text: String = st.as_iter().filter_map(|s| s.to_str_lossy().ok().map(|c| c.into_owned())).collect::<Vec<_>>().join(" ");
    let text = text.trim().trim_matches(|c: char| c == '.' || c == '!' || c == '…').trim().to_string();
    let lower = text.to_lowercase();
    if text.is_empty() || PHANTOMS.iter().any(|p| lower.contains(p)) {
        return Err("Не расслышал. Скажи ещё раз чуть громче".into());
    }
    Ok(text)
}

/// Сколько ждать до следующей проверки, отпущена ли клавиша.
pub const POLL: Duration = Duration::from_millis(40);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_rejects_short_and_silent() {
        assert!(prepare(vec![0.1; 1000]).is_err(), "короткое");
        assert!(prepare(vec![0.0; 16000]).is_err(), "тишина");
        let tone: Vec<f32> = (0..16000).map(|i| 0.05 * (i as f32 * 0.1).sin()).collect();
        let p = prepare(tone).unwrap();
        assert!(p.len() >= 16000 + 4000);
        assert!(p.iter().fold(0.0f32, |m, v| m.max(v.abs())) > 0.35, "тихое подтянуто (не больше ×8)");
    }

    /// Распознать WAV (16 кГц моно 16 бит): VOICE_WAV=путь cargo test live_voice -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_voice() {
        let path = std::env::var("VOICE_WAV").expect("VOICE_WAV");
        let b = std::fs::read(path).unwrap();
        let s: Vec<f32> = b[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let t = Instant::now();
        let r = transcribe(&prepare(s).unwrap());
        println!("{r:?} за {:?}", t.elapsed());
    }
}
