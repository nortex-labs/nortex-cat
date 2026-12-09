//! Аудио и видео встроенным в Windows Media Foundation — без ffmpeg.
//!
//! Читает то, что умеет Windows (MP4, MOV, AVI, WMV, MKV, MP3, WAV, M4A, WMA,
//! FLAC…), пишет MP4 (H.264 + AAC), M4A (AAC), MP3 и WAV. Source Reader
//! раскодирует (и уменьшает кадр), Sink Writer кодирует; WAV пишем сами.

use std::io::Write;
use std::path::Path;

use windows::core::{Interface, HSTRING};
use windows::Win32::Media::MediaFoundation::*;

/// Во что перевести.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    /// Видео MP4: короткая сторона не больше `short`, видео `vbr` бит/с, звук `abr` байт/с.
    Mp4 { short: u32, vbr: u32, abr: u32 },
    M4a,
    Mp3,
    Wav,
}

/// Что внутри файла.
#[derive(Clone, Copy, Debug, Default)]
pub struct Info {
    pub secs: f64,
    pub video: Option<(u32, u32)>,
    pub audio: bool,
}

const ANY: u32 = 0xFFFF_FFFE; // MF_SOURCE_READER_ANY_STREAM

struct Mf;
impl Mf {
    fn start() -> Result<Mf, String> {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| crate::drop::why(&e))?;
        }
        Ok(Mf)
    }
}
impl Drop for Mf {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

fn m(e: windows::core::Error) -> String {
    crate::drop::why(&e)
}

fn hi_lo(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

fn pack(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

unsafe fn reader(src: &Path, scale: bool) -> Result<IMFSourceReader, String> {
    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 2).map_err(m)?;
    let attrs = attrs.ok_or("нет атрибутов")?;
    if scale {
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(m)?;
    }
    MFCreateSourceReaderFromURL(&HSTRING::from(src.to_string_lossy().as_ref()), &attrs).map_err(|_| "Windows не открывает этот файл: нет кодека или файл повреждён".to_string())
}

/// Номера первого видео- и первого аудиопотока.
unsafe fn streams(r: &IMFSourceReader) -> (Option<u32>, Option<u32>) {
    let (mut v, mut a) = (None, None);
    for i in 0..64u32 {
        let Ok(t) = r.GetNativeMediaType(i, 0) else { break };
        match t.GetMajorType() {
            Ok(g) if g == MFMediaType_Video && v.is_none() => v = Some(i),
            Ok(g) if g == MFMediaType_Audio && a.is_none() => a = Some(i),
            _ => {}
        }
    }
    (v, a)
}

unsafe fn duration(r: &IMFSourceReader) -> f64 {
    let Ok(p) = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) else { return 0.0 };
    p.Anonymous.Anonymous.Anonymous.uhVal as f64 / 1e7
}

/// Длительность и что внутри.
pub fn info(src: &Path) -> Result<Info, String> {
    let _mf = Mf::start()?;
    unsafe {
        let r = reader(src, false)?;
        let (v, a) = streams(&r);
        let video = v.and_then(|i| r.GetNativeMediaType(i, 0).ok()).and_then(|t| t.GetUINT64(&MF_MT_FRAME_SIZE).ok()).map(hi_lo);
        Ok(Info { secs: duration(&r), video, audio: a.is_some() })
    }
}

/// Размер кадра: короткая сторона не больше `short`, обе стороны чётные.
pub fn fit(w: u32, h: u32, short: u32) -> (u32, u32) {
    let s = w.min(h);
    let (w, h) = if s > short {
        let k = short as f64 / s as f64;
        ((w as f64 * k).round() as u32, (h as f64 * k).round() as u32)
    } else {
        (w, h)
    };
    ((w & !1).max(2), (h & !1).max(2))
}

/// Перевести `src` → `out`. `progress` — 0..100.
pub fn convert(src: &Path, out: &Path, to: Out, progress: &dyn Fn(u8)) -> Result<(), String> {
    let _mf = Mf::start()?;
    let r = unsafe { run(src, out, to, progress) };
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
}

unsafe fn run(src: &Path, out: &Path, to: Out, progress: &dyn Fn(u8)) -> Result<(), String> {
    let video_out = matches!(to, Out::Mp4 { .. });
    let r = reader(src, video_out)?;
    let (vs, aus) = streams(&r);
    let vs = if video_out { Some(vs.ok_or("В файле нет видео")?) } else { None };
    if !video_out && aus.is_none() {
        return Err("В файле нет звука".into());
    }
    let secs = duration(&r).max(0.001);
    r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(m)?;

    // --- что читаем
    let mut vin = None;
    if let (Some(i), Out::Mp4 { short, .. }) = (vs, to) {
        let nat = r.GetNativeMediaType(i, 0).map_err(m)?;
        let (w, h) = hi_lo(nat.GetUINT64(&MF_MT_FRAME_SIZE).map_err(m)?);
        let (w, h) = fit(w, h, short);
        let t = MFCreateMediaType().map_err(m)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(m)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(m)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h)).map_err(m)?;
        if let Ok(fr) = nat.GetUINT64(&MF_MT_FRAME_RATE) {
            t.SetUINT64(&MF_MT_FRAME_RATE, fr).map_err(m)?;
        }
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(m)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).map_err(m)?;
        r.SetStreamSelection(i, true).map_err(m)?;
        r.SetCurrentMediaType(i, None, &t).map_err(|_| "Windows не раскодирует это видео: нет кодека".to_string())?;
        let cur = r.GetCurrentMediaType(i).map_err(m)?;
        if cur.GetUINT64(&MF_MT_FRAME_RATE).is_err() {
            cur.SetUINT64(&MF_MT_FRAME_RATE, nat.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(pack(30, 1))).map_err(m)?;
        }
        let rot = nat.GetUINT32(&MF_MT_VIDEO_ROTATION).unwrap_or(0);
        vin = Some((i, cur, rot));
    }
    let mut ain = None;
    if let Some(i) = aus {
        let nat = r.GetNativeMediaType(i, 0).map_err(m)?;
        let rate = match nat.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(48000) {
            44100 => 44100,
            _ => 48000,
        };
        let ch = nat.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).clamp(1, 2);
        let t = MFCreateMediaType().map_err(m)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(m)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(m)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(m)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate).map_err(m)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, ch).map_err(m)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, ch * 2).map_err(m)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * ch * 2).map_err(m)?;
        r.SetStreamSelection(i, true).map_err(m)?;
        let ok = r.SetCurrentMediaType(i, None, &t).is_ok();
        if !ok {
            // без пересчёта частоты: просто PCM
            let t = MFCreateMediaType().map_err(m)?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(m)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(m)?;
            t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(m)?;
            if r.SetCurrentMediaType(i, None, &t).is_err() {
                if video_out {
                    // видео без звука лучше, чем ничего
                    r.SetStreamSelection(i, false).map_err(m)?;
                } else {
                    return Err("Windows не раскодирует этот звук: нет кодека".into());
                }
            }
        }
        if r.GetStreamSelection(i).unwrap_or_default().as_bool() {
            let cur = r.GetCurrentMediaType(i).map_err(m)?;
            ain = Some((i, cur));
        }
    }

    // --- WAV пишем сами
    if to == Out::Wav {
        let (i, cur) = ain.ok_or("В файле нет звука")?;
        let rate = cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).map_err(m)?;
        let ch = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(m)?;
        let mut f = std::io::BufWriter::new(std::fs::File::create(out).map_err(|e| crate::drop::io_why(&e))?);
        f.write_all(&wav_head(rate, ch, 0)).map_err(|e| crate::drop::io_why(&e))?;
        let mut n = 0u64;
        let mut last = 0u8;
        loop {
            let (mut flags, mut ts, mut s) = (0u32, 0i64, None);
            r.ReadSample(i, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut s)).map_err(m)?;
            if let Some(s) = s {
                let b = s.ConvertToContiguousBuffer().map_err(m)?;
                let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                b.Lock(&mut p, None, Some(&mut len)).map_err(m)?;
                let w = f.write_all(std::slice::from_raw_parts(p, len as usize));
                let _ = b.Unlock();
                w.map_err(|e| crate::drop::io_why(&e))?;
                n += len as u64;
            }
            let pc = ((ts as f64 / 1e7 / secs) * 100.0).clamp(0.0, 99.0) as u8;
            if pc != last {
                last = pc;
                progress(pc);
            }
            crate::drop::check()?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            if n > u32::MAX as u64 - 64 {
                return Err("Звук длиннее, чем помещается в WAV (4 ГБ)".into());
            }
        }
        let mut f = f.into_inner().map_err(|e| crate::drop::io_why(e.error()))?;
        use std::io::Seek;
        f.seek(std::io::SeekFrom::Start(0)).map_err(|e| crate::drop::io_why(&e))?;
        f.write_all(&wav_head(rate, ch, n as u32)).map_err(|e| crate::drop::io_why(&e))?;
        progress(100);
        return Ok(());
    }

    // --- остальное кодирует Sink Writer
    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 3).map_err(m)?;
    let attrs = attrs.ok_or("нет атрибутов")?;
    attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(m)?;
    let container = match to {
        Out::Mp3 => MFTranscodeContainerType_MP3,
        _ => MFTranscodeContainerType_MPEG4,
    };
    attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &container).map_err(m)?;
    let w = MFCreateSinkWriterFromURL(&HSTRING::from(out.to_string_lossy().as_ref()), None, &attrs).map_err(|e| crate::drop::why(&e))?;

    let mut map: Vec<(u32, u32)> = Vec::new(); // поток читателя → поток писателя
    if let (Some((i, cur, rot)), Out::Mp4 { vbr, .. }) = (&vin, to) {
        let t = MFCreateMediaType().map_err(m)?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(m)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(m)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, vbr).map_err(m)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(m)?).map_err(m)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, cur.GetUINT64(&MF_MT_FRAME_RATE).map_err(m)?).map_err(m)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).map_err(m)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(m)?;
        t.SetUINT32(&MF_MT_MPEG2_PROFILE, 77).map_err(m)?; // Main: открывается везде
        if *rot != 0 {
            // видео с телефона «на боку»: поворот пишем в файл, как было
            let _ = t.SetUINT32(&MF_MT_VIDEO_ROTATION, *rot);
        }
        let k = w.AddStream(&t).map_err(|e| format!("Видео не перекодировалось: {}", crate::drop::why(&e)))?;
        w.SetInputMediaType(k, cur, None).map_err(|e| format!("Видео не перекодировалось: {}", crate::drop::why(&e)))?;
        map.push((*i, k));
    }
    if let Some((i, cur)) = &ain {
        let rate = cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).map_err(m)?;
        let ch = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).map_err(m)?;
        let (sub, want): (GUID, u32) = match to {
            Out::Mp3 => (MFAudioFormat_MP3, 24000),
            Out::Mp4 { abr, .. } => (MFAudioFormat_AAC, abr),
            _ => (MFAudioFormat_AAC, 24000),
        };
        // тип выхода берём из тех, что предлагает сам кодировщик: свой он часто не принимает
        let t = audio_type(&sub, rate, ch, want);
        let k = match t {
            Some(t) => w.AddStream(&t).and_then(|k| w.SetInputMediaType(k, cur, None).map(|_| k)).map_err(|e| crate::drop::why(&e)),
            None => Err(format!("Windows не умеет сохранять такой звук ({rate} Гц, {ch} кан.)")),
        };
        match k {
            Ok(k) => map.push((*i, k)),
            Err(_) if video_out => {
                r.SetStreamSelection(*i, false).map_err(m)?;
            }
            Err(e) => return Err(format!("Звук не перекодировался: {e}")),
        }
    }
    if map.is_empty() {
        return Err("Нечего записывать".into());
    }
    w.BeginWriting().map_err(|e| format!("Не перекодировалось: {}", crate::drop::why(&e)))?;
    let mut ended = 0;
    let mut last = 0u8;
    let mut first: Option<i64> = None;
    while ended < map.len() {
        let (mut idx, mut flags, mut ts, mut s) = (0u32, 0u32, 0i64, None);
        r.ReadSample(ANY, 0, Some(&mut idx), Some(&mut flags), Some(&mut ts), Some(&mut s)).map_err(m)?;
        let Some(&(_, k)) = map.iter().find(|(i, _)| *i == idx) else {
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                continue;
            }
            continue;
        };
        if flags & MF_SOURCE_READERF_STREAMTICK.0 as u32 != 0 {
            let _ = w.SendStreamTick(k, ts - first.unwrap_or(0));
        }
        if let Some(s) = s {
            // начинаем с нуля: у многих файлов первый кадр не на 0
            let t0 = *first.get_or_insert(ts);
            if let Ok(t) = s.GetSampleTime() {
                let _ = s.SetSampleTime((t - t0).max(0));
            }
            w.WriteSample(k, &s).map_err(|e| format!("Не перекодировалось: {}", crate::drop::why(&e)))?;
        }
        let pc = ((ts as f64 / 1e7 / secs) * 100.0).clamp(0.0, 99.0) as u8;
        if pc > last {
            last = pc;
            progress(pc);
        }
        crate::drop::check()?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            ended += 1;
        }
    }
    w.Finalize().map_err(|e| format!("Не дописал файл: {}", crate::drop::why(&e)))?;
    progress(100);
    Ok(())
}

use windows::core::GUID;

/// Тип сжатого звука из предложенных кодировщиком: та же частота и каналы,
/// битрейт — ближайший к `want` (байт/с).
unsafe fn audio_type(sub: &GUID, rate: u32, ch: u32, want: u32) -> Option<IMFMediaType> {
    let list = MFTranscodeGetAudioOutputAvailableTypes(sub, MFT_ENUM_FLAG_ALL.0 as u32, None).ok()?;
    let n = list.GetElementCount().ok()?;
    let mut best: Option<(u32, IMFMediaType)> = None;
    for i in 0..n {
        let Some(t) = list.GetElement(i).ok().and_then(|u| u.cast::<IMFMediaType>().ok()) else { continue };
        if t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok() != Some(rate) || t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).ok() != Some(ch) {
            continue;
        }
        let d = t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).map_or(u32::MAX, |b| b.abs_diff(want));
        if best.as_ref().is_none_or(|(bd, _)| d < *bd) {
            best = Some((d, t));
        }
    }
    best.map(|b| b.1)
}

/// Заголовок WAV (PCM 16 бит).
fn wav_head(rate: u32, ch: u32, data: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(44);
    h.extend(b"RIFF");
    h.extend((36u32.saturating_add(data)).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes());
    h.extend((ch as u16).to_le_bytes());
    h.extend(rate.to_le_bytes());
    h.extend((rate * ch * 2).to_le_bytes());
    h.extend(((ch * 2) as u16).to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(data.to_le_bytes());
    h
}

/// Звук для проверок: WAV с синусом.
#[cfg(test)]
pub fn test_wav(path: &Path, secs: u32) {
    let rate = 44100u32;
    let n = rate * secs;
    let mut b = wav_head(rate, 2, n * 4);
    for i in 0..n {
        let v = ((i as f32 * 440.0 * 2.0 * std::f32::consts::PI / rate as f32).sin() * 8000.0) as i16;
        b.extend(v.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Видео для проверок: `secs` секунд движущейся полосы, 640×360, со звуком.
#[cfg(test)]
pub fn test_mp4(path: &Path, secs: u32, w: u32, h: u32) {
    let _mf = Mf::start().unwrap();
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1).unwrap();
        let attrs = attrs.unwrap();
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4).unwrap();
        let wr = MFCreateSinkWriterFromURL(&HSTRING::from(path.to_string_lossy().as_ref()), None, &attrs).unwrap();
        let t = MFCreateMediaType().unwrap();
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).unwrap();
        t.SetUINT32(&MF_MT_AVG_BITRATE, 4_000_000).unwrap();
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h)).unwrap();
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(25, 1)).unwrap();
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).unwrap();
        t.SetUINT32(&MF_MT_INTERLACE_MODE, 2).unwrap();
        let k = wr.AddStream(&t).unwrap();
        let i = MFCreateMediaType().unwrap();
        i.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
        i.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).unwrap();
        i.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h)).unwrap();
        i.SetUINT64(&MF_MT_FRAME_RATE, pack(25, 1)).unwrap();
        i.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).unwrap();
        i.SetUINT32(&MF_MT_INTERLACE_MODE, 2).unwrap();
        wr.SetInputMediaType(k, &i, None).unwrap();
        // звук
        let a = MFCreateMediaType().unwrap();
        a.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
        a.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).unwrap();
        a.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).unwrap();
        a.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000).unwrap();
        a.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).unwrap();
        a.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 16000).unwrap();
        let ka = wr.AddStream(&a).unwrap();
        let ai = MFCreateMediaType().unwrap();
        ai.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).unwrap();
        ai.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).unwrap();
        ai.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).unwrap();
        ai.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000).unwrap();
        ai.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).unwrap();
        ai.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4).unwrap();
        ai.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192000).unwrap();
        wr.SetInputMediaType(ka, &ai, None).unwrap();
        wr.BeginWriting().unwrap();
        let frame = (w * h * 3 / 2) as usize;
        let mut seed = 1u32;
        for f in 0..secs * 25 {
            let b = MFCreateMemoryBuffer(frame as u32).unwrap();
            let mut p = std::ptr::null_mut();
            b.Lock(&mut p, None, None).unwrap();
            let px = std::slice::from_raw_parts_mut(p, frame);
            for y in 0..h {
                for x in 0..w {
                    // шум, чтобы было что сжимать, и полоса, чтобы было движение
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    let band = (x + f * 8) % w < 60;
                    px[(y * w + x) as usize] = if band { 235 } else { 60 + (seed >> 24) as u8 / 2 };
                }
            }
            for v in &mut px[(w * h) as usize..] {
                *v = 128;
            }
            b.Unlock().unwrap();
            b.SetCurrentLength(frame as u32).unwrap();
            let s = MFCreateSample().unwrap();
            s.AddBuffer(&b).unwrap();
            s.SetSampleTime(f as i64 * 400_000).unwrap();
            s.SetSampleDuration(400_000).unwrap();
            wr.WriteSample(k, &s).unwrap();
            // 40 мс звука
            let n = 1920usize;
            let ab = MFCreateMemoryBuffer((n * 4) as u32).unwrap();
            let mut p = std::ptr::null_mut();
            ab.Lock(&mut p, None, None).unwrap();
            let snd = std::slice::from_raw_parts_mut(p as *mut i16, n * 2);
            for j in 0..n {
                let t = (f as usize * n + j) as f32 / 48000.0;
                let v = ((t * 440.0 * 2.0 * std::f32::consts::PI).sin() * 6000.0) as i16;
                snd[j * 2] = v;
                snd[j * 2 + 1] = v;
            }
            ab.Unlock().unwrap();
            ab.SetCurrentLength((n * 4) as u32).unwrap();
            let s = MFCreateSample().unwrap();
            s.AddBuffer(&ab).unwrap();
            s.SetSampleTime(f as i64 * 400_000).unwrap();
            s.SetSampleDuration(400_000).unwrap();
            wr.WriteSample(ka, &s).unwrap();
        }
        wr.Finalize().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("claudecat-media-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Файлы для проверки тестовым котиком: `CLAUDECAT_FIXTURES=<папка> cargo test make_fixtures -- --ignored`.
    #[test]
    #[ignore]
    fn make_fixtures() {
        let d = std::path::PathBuf::from(std::env::var("CLAUDECAT_FIXTURES").unwrap());
        std::fs::create_dir_all(&d).unwrap();
        test_mp4(&d.join("кино.mp4"), 6, 1920, 1080);
        // большое: шумное видео 1080p, больше 50 МБ
        test_mp4(&d.join("большое.mp4"), 40, 1920, 1080);
        test_wav(&d.join("звук.wav"), 5);
    }

    #[test]
    fn frame_fit() {
        assert_eq!(fit(1920, 1080, 720), (1280, 720));
        assert_eq!(fit(1080, 1920, 720), (720, 1280));
        assert_eq!(fit(641, 361, 720), (640, 360));
    }

    #[test]
    fn audio_round_trip() {
        let d = tmp("audio");
        let wav = d.join("мяу.wav");
        test_wav(&wav, 3);
        let none = |_| {};
        for (to, ext) in [(Out::Mp3, "mp3"), (Out::M4a, "m4a")] {
            let out = d.join(format!("мяу.{ext}"));
            convert(&wav, &out, to, &none).unwrap_or_else(|e| panic!("{to:?}: {e}"));
            let i = info(&out).unwrap();
            assert!(i.audio && i.video.is_none(), "{to:?}");
            assert!((i.secs - 3.0).abs() < 0.3, "{to:?}: {}", i.secs);
            // и обратно в WAV
            let back = d.join(format!("из-{ext}.wav"));
            convert(&out, &back, Out::Wav, &none).unwrap();
            let len = std::fs::metadata(&back).unwrap().len();
            assert!(len > 400_000, "{to:?}: {len}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn video_shrink_and_sound() {
        let d = tmp("video");
        let src = d.join("кино.mp4");
        test_mp4(&src, 4, 1280, 720);
        let i = info(&src).unwrap();
        assert_eq!(i.video, Some((1280, 720)));
        assert!(i.audio);
        let pc = std::cell::Cell::new(0u8);
        let small = d.join("кино (сжато).mp4");
        convert(&src, &small, Out::Mp4 { short: 360, vbr: 400_000, abr: 16000 }, &|p| pc.set(p)).unwrap();
        assert_eq!(pc.get(), 100);
        let s = info(&small).unwrap();
        assert_eq!(s.video, Some((640, 360)));
        assert!(s.audio && (s.secs - 4.0).abs() < 0.3, "{s:?}");
        assert!(std::fs::metadata(&small).unwrap().len() < std::fs::metadata(&src).unwrap().len());
        let snd = d.join("кино.m4a");
        convert(&src, &snd, Out::M4a, &|_| {}).unwrap();
        let a = info(&snd).unwrap();
        assert!(a.audio && a.video.is_none());
        // видео из звука — честная ошибка
        assert!(convert(&snd, &d.join("x.mp4"), Out::Mp4 { short: 720, vbr: 1_000_000, abr: 24000 }, &|_| {}).is_err());
        assert!(!d.join("x.mp4").exists(), "недоделанное не остаётся");
        let _ = std::fs::remove_dir_all(&d);
    }
}
