//! Распознавание текста встроенным в Windows OCR (`Windows.Media.Ocr`).
//!
//! Без интернета и без своих моделей: языки — те, что стоят в Windows
//! (Параметры → Время и язык → Язык). Читает тем языком, что первый в списке
//! и умеет распознавание; латиницу понимает любой.

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

/// Текст с картинки (пиксели 0x00RRGGBB построчно). Ошибка — фраза для котика.
pub fn read(px: &[u32], w: i32, h: i32) -> Result<String, String> {
    unsafe {
        use windows_sys::Win32::System::Com::*;
        CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32);
    }
    // все языки распознавания из Windows: английский читает «котик» как «KOTVIK»,
    // поэтому читаем каждым и берём подходящий по буквам
    let engines: Vec<OcrEngine> = OcrEngine::AvailableRecognizerLanguages()
        .map(|l| l.into_iter().filter_map(|l| OcrEngine::TryCreateFromLanguage(&l).ok()).collect())
        .unwrap_or_default();
    let engines = if engines.is_empty() { vec![OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| NO_LANG.to_string())?] } else { engines };
    let max = OcrEngine::MaxImageDimension().unwrap_or(4000) as i32;
    // мелкий текст читается лучше увеличенным вдвое
    let (px, w, h) = if w * 2 <= max && h * 2 <= max && w * h <= 1_500_000 { (upscale2(px, w, h), w * 2, h * 2) } else { (px.to_vec(), w, h) };
    if w > max || h > max {
        return Err("Рамка слишком большая — обведи поменьше".into());
    }
    let bytes: Vec<u8> = px.iter().flat_map(|p| [(p & 0xFF) as u8, (p >> 8 & 0xFF) as u8, (p >> 16 & 0xFF) as u8, 255]).collect();
    let run = || -> windows::core::Result<String> {
        let buf = CryptographicBuffer::CreateFromByteArray(&bytes)?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w, h)?;
        let mut found = Vec::new();
        for engine in &engines {
            let res = engine.RecognizeAsync(&bmp)?.join()?;
            let mut lines = Vec::new();
            for line in res.Lines()? {
                lines.push(line.Text()?.to_string_lossy());
            }
            found.push(lines.join("\n"));
        }
        Ok(best(found))
    };
    match run() {
        Ok(t) if !t.trim().is_empty() => Ok(t),
        Ok(_) => Err("Не нашёл тут текста".into()),
        Err(e) => {
            crate::mood::note(&format!("ocr: {e}"));
            Err("Не получилось прочитать".into())
        }
    }
}

/// Из прочитанного разными языками: где много не латинских букв (кириллица и
/// т. п.) — тот язык и верен; иначе — где больше всего латиницы.
fn best(found: Vec<String>) -> String {
    let share = |t: &str, ascii: bool| {
        let letters: Vec<char> = t.chars().filter(|c| c.is_alphabetic()).collect();
        if letters.is_empty() {
            return 0.0;
        }
        letters.iter().filter(|c| c.is_ascii() == ascii).count() as f32 / letters.len() as f32
    };
    let by = |ascii: bool| found.iter().map(|t| share(t, ascii)).enumerate().fold((0, -1.0f32), |b, (i, v)| if v > b.1 { (i, v) } else { b });
    let (i, v) = by(false);
    let i = if v >= 0.3 { i } else { by(true).0 };
    found.into_iter().nth(i).unwrap_or_default()
}

const NO_LANG: &str = "Нет языка для распознавания: Параметры → Время и язык → Язык";

/// Увеличение вдвое со сглаживанием (среднее соседей).
fn upscale2(px: &[u32], w: i32, h: i32) -> Vec<u32> {
    let get = |x: i32, y: i32| px[(y.min(h - 1) * w + x.min(w - 1)) as usize];
    let avg = |a: u32, b: u32| {
        let ch = |s: u32| (((a >> s & 0xFF) + (b >> s & 0xFF) + 1) / 2) << s;
        ch(16) | ch(8) | ch(0)
    };
    let mut out = vec![0u32; (w * h * 4) as usize];
    let w2 = w * 2;
    for y in 0..h {
        for x in 0..w {
            let p = get(x, y);
            let r = get(x + 1, y);
            let d = get(x, y + 1);
            let rd = get(x + 1, y + 1);
            let i = (y * 2 * w2 + x * 2) as usize;
            out[i] = p;
            out[i + 1] = avg(p, r);
            out[i + w2 as usize] = avg(p, d);
            out[i + w2 as usize + 1] = avg(avg(p, r), avg(d, rd));
        }
    }
    out
}

/// Коротко для облачка: первая строка, не длиннее `n` символов.
pub fn preview(t: &str, n: usize) -> String {
    let first = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let more = t.lines().filter(|l| !l.trim().is_empty()).count() > 1;
    if first.chars().count() > n {
        format!("{}…", first.chars().take(n - 1).collect::<String>().trim_end())
    } else if more {
        format!("{first}…")
    } else {
        first.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_preview() {
        assert_eq!(preview("  \nПривет, мир\nвторая", 40), "Привет, мир…");
        assert_eq!(preview("Одна строка", 40), "Одна строка");
        assert_eq!(preview("абвгдежзик", 5), "абвг…");
    }

    #[test]
    fn picks_language() {
        assert_eq!(best(vec!["Hello KOTVIK".into(), "Hello котик".into()]), "Hello котик");
        assert_eq!(best(vec!["Нello wоrld".into(), "Hello world".into()]), "Hello world");
        assert_eq!(best(vec!["Hello world".into(), "Hello world".into()]), "Hello world");
        assert_eq!(best(vec![]), "");
    }

    #[test]
    fn upscale_size() {
        let v = upscale2(&[0, 0xFF_FFFF, 0, 0xFF_FFFF], 2, 2);
        assert_eq!(v.len(), 16);
        assert_eq!(v[1], 0x80_8080);
    }

    /// Настоящее распознавание: рисуем текст шрифтом Windows и читаем.
    #[test]
    #[ignore]
    fn live_ocr() {
        let f = crate::text::font(28, 400, false);
        let m = crate::text::render("Hello котик 2026", f, 1000);
        let px: Vec<u32> = m.cov.iter().map(|c| { let v = 255 - *c as u32; v << 16 | v << 8 | v }).collect();
        let t = read(&px, m.w, m.h).unwrap();
        println!("{t}");
        assert!(t.contains("Hello") && t.contains("котик") && t.contains("2026"), "{t}");
    }
}
