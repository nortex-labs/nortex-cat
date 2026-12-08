//! Документы для «Перетащи на котика»: фото → PDF (свой простой PDF),
//! PDF → картинки (встроенный в Windows `Windows.Data.Pdf`), Word ↔ PDF —
//! самим Word, если он стоит.

use std::io::Write;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------- фото → PDF

/// A4 в пунктах.
const A4: (f64, f64) = (595.28, 841.89);

/// Страница: JPEG и его размер.
pub struct Page {
    pub jpg: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

/// Страницы A4 (альбомные — для широких фото), фото вписано по центру.
pub fn write_pdf(pages: &[Page], out: &Path) -> std::io::Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(out)?);
    let mut pos = 0usize;
    let mut offs: Vec<usize> = Vec::new();
    let put = |f: &mut std::io::BufWriter<std::fs::File>, b: &[u8], pos: &mut usize| -> std::io::Result<()> {
        f.write_all(b)?;
        *pos += b.len();
        Ok(())
    };
    put(&mut f, b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n", &mut pos)?;
    // 1 — каталог, 2 — страницы, дальше по три объекта на страницу
    let n = pages.len();
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    offs.push(pos);
    put(&mut f, b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n", &mut pos)?;
    offs.push(pos);
    put(&mut f, format!("2 0 obj\n<< /Type /Pages /Kids [{}] /Count {n} >>\nendobj\n", kids.join(" ")).as_bytes(), &mut pos)?;
    for (i, p) in pages.iter().enumerate() {
        let (page, content, img) = (3 + i * 3, 4 + i * 3, 5 + i * 3);
        let (pw, ph) = if p.w > p.h { (A4.1, A4.0) } else { A4 };
        let k = (pw / p.w as f64).min(ph / p.h as f64);
        let (dw, dh) = (p.w as f64 * k, p.h as f64 * k);
        let (x, y) = ((pw - dw) / 2.0, (ph - dh) / 2.0);
        offs.push(pos);
        put(
            &mut f,
            format!("{page} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {img} 0 R >> >> /Contents {content} 0 R >>\nendobj\n").as_bytes(),
            &mut pos,
        )?;
        let draw = format!("q {dw:.2} 0 0 {dh:.2} {x:.2} {y:.2} cm /Im0 Do Q\n");
        offs.push(pos);
        put(&mut f, format!("{content} 0 obj\n<< /Length {} >>\nstream\n{draw}endstream\nendobj\n", draw.len()).as_bytes(), &mut pos)?;
        offs.push(pos);
        put(
            &mut f,
            format!("{img} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", p.w, p.h, p.jpg.len()).as_bytes(),
            &mut pos,
        )?;
        put(&mut f, &p.jpg, &mut pos)?;
        put(&mut f, b"\nendstream\nendobj\n", &mut pos)?;
    }
    let xref = pos;
    let mut t = format!("xref\n0 {}\n0000000000 65535 f \n", offs.len() + 1);
    for o in &offs {
        t += &format!("{o:010} 00000 n \n");
    }
    t += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offs.len() + 1);
    put(&mut f, t.as_bytes(), &mut pos)?;
    f.flush()
}

// ---------------------------------------------------------------- PDF → картинки

/// Каждая страница → PNG в папку `dir` («стр. 01.png»…). Возвращает число страниц.
pub fn render(pdf: &Path, dir: &Path, progress: &dyn Fn(u8)) -> Result<u32, String> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let full = std::path::absolute(pdf).map_err(|e| e.to_string())?;
    let file = StorageFile::GetFileFromPathAsync(&windows::core::HSTRING::from(full.to_string_lossy().as_ref())).and_then(|a| a.join()).map_err(|e| format!("не открыть файл: {}", e.message()))?;
    let doc = PdfDocument::LoadFromFileAsync(&file).and_then(|a| a.join()).map_err(|_| "PDF не открылся: он под паролем или повреждён".to_string())?;
    let n = doc.PageCount().map_err(|e| e.message())?;
    if n == 0 {
        return Err("В PDF нет страниц".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("не создать папку: {e}"))?;
    let digits = n.to_string().len().max(2);
    for i in 0..n {
        let run = || -> windows::core::Result<Vec<u8>> {
            let page = doc.GetPage(i)?;
            let size = page.Size()?;
            // вдвое крупнее экранного (≈190 точек на дюйм), но не больше 4000 px
            let w = ((size.Width * 2.0) as u32).clamp(200, 4000);
            let opt = PdfPageRenderOptions::new()?;
            opt.SetDestinationWidth(w)?;
            let stream = InMemoryRandomAccessStream::new()?;
            page.RenderWithOptionsToStreamAsync(&stream, &opt)?.join()?;
            let len = stream.Size()? as u32;
            let rd = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
            rd.LoadAsync(len)?.join()?;
            let mut b = vec![0u8; len as usize];
            rd.ReadBytes(&mut b)?;
            Ok(b)
        };
        let png = run().map_err(|e| format!("страница {}: {}", i + 1, e.message()))?;
        std::fs::write(dir.join(format!("стр. {:0digits$}.png", i + 1)), png).map_err(|e| format!("не записать картинку: {e}"))?;
        progress(((i + 1) * 100 / n) as u8);
    }
    Ok(n)
}

// ---------------------------------------------------------------- Word

/// Стоит ли Word (для «Word ↔ PDF»).
pub fn has_word() -> bool {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ};
    let k: Vec<u16> = "Word.Application\\CLSID".encode_utf16().chain([0]).collect();
    let mut h: HKEY = std::ptr::null_mut();
    let ok = unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, k.as_ptr(), 0, KEY_READ, &mut h) } == 0;
    if ok {
        unsafe { RegCloseKey(h) };
    }
    ok
}

/// Word открывает и сохраняет: `fmt` 17 — PDF, 16 — DOCX. Свой Word человека
/// (открытый, с документами) не закрываем.
const WORD_PS: &str = r#"
$ErrorActionPreference = 'Stop'
# PDF Word открывает с вопросом «Сейчас превращу PDF…» — на время глушим его
$opt = 'HKCU:\Software\Microsoft\Office\16.0\Word\Options'
$quiet = $false
if ($env:NC_FMT -eq '16' -and (Test-Path $opt) -and $null -eq (Get-ItemProperty $opt -Name DisableConvertPdfWarning -ErrorAction SilentlyContinue)) {
  New-ItemProperty $opt -Name DisableConvertPdfWarning -Value 1 -PropertyType DWord | Out-Null; $quiet = $true
}
$w = New-Object -ComObject Word.Application
$mine = -not $w.Visible
try {
  if ($mine) { $w.Visible = $false }
  $w.DisplayAlerts = 0
  # пароль-заглушка: документ под паролем выдаст ошибку, а не окно с вопросом
  $d = $w.Documents.Open($env:NC_IN, $false, $true, $false, 'nortex-no-password')
  try { $d.SaveAs2($env:NC_OUT, [int]$env:NC_FMT) } finally { $d.Close(0) }
} catch {
  [Console]::Error.WriteLine($_.Exception.Message); $code = 1
} finally {
  try { if ($mine -and $w.Documents.Count -eq 0) { $w.Quit([ref]0) } } catch {}
  [void][Runtime.InteropServices.Marshal]::ReleaseComObject($w)
  if ($quiet) { Remove-ItemProperty $opt -Name DisableConvertPdfWarning -ErrorAction SilentlyContinue }
}
exit $code
"#;

/// Word → PDF (`to_pdf`) или PDF → DOCX.
pub fn word(src: &Path, out: &Path, to_pdf: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let full = std::path::absolute(src).map_err(|e| e.to_string())?;
    let out_full = std::path::absolute(out).map_err(|e| e.to_string())?;
    let before = word_pids();
    let mut child = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", WORD_PS])
        .env("NC_IN", &full)
        .env("NC_OUT", &out_full)
        .env("NC_FMT", if to_pdf { "17" } else { "16" })
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000) // без окна
        .spawn()
        .map_err(|e| format!("не запустить PowerShell: {e}"))?;
    // большой документ Word переводит долго; дольше 5 минут — что-то не так
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if start.elapsed() > std::time::Duration::from_secs(300) {
            let _ = child.kill();
            // Word, запущенный нами, завис с окном, которого не видно, — закрываем его
            for pid in word_pids().into_iter().filter(|p| !before.contains(p)) {
                kill(pid);
            }
            return Err("Word не ответил за 5 минут".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    };
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        use std::io::Read;
        let mut b = Vec::new();
        let _ = e.read_to_end(&mut b);
        err = String::from_utf8_lossy(&b).trim().to_string();
    }
    if !status.success() || !out_full.exists() {
        let _ = std::fs::remove_file(&out_full);
        crate::mood::note(&format!("word: {err}"));
        let why = if err.to_lowercase().contains("password") || err.contains("парол") { "Документ под паролем".to_string() } else { "Word не смог сохранить".to_string() };
        return Err(why);
    }
    Ok(())
}

fn word_pids() -> Vec<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let n = String::from_utf16_lossy(&e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0)]);
            if n.eq_ignore_ascii_case("WINWORD.EXE") {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        windows_sys::Win32::Foundation::CloseHandle(snap);
    }
    out
}

fn kill(pid: u32) {
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            windows_sys::Win32::Foundation::CloseHandle(h);
        }
    }
}

/// Папка для страниц PDF рядом с ним: «отчёт — страницы».
pub fn pages_dir(pdf: &Path) -> PathBuf {
    let dir = pdf.parent().unwrap_or(Path::new("."));
    let stem = pdf.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "PDF".into());
    crate::drop::free_name(dir, &format!("{stem} — страницы"), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_to_pdf_and_back() {
        let d = std::env::temp_dir().join(format!("claudecat-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let red: Vec<u8> = (0..300 * 200).flat_map(|_| [0u8, 0, 255, 255]).collect();
        let blue: Vec<u8> = (0..200 * 300).flat_map(|_| [255u8, 0, 0, 255]).collect();
        let pages = vec![
            Page { jpg: crate::drop::jpg_bytes(&red, 300, 200, 0.9).unwrap(), w: 300, h: 200 },
            Page { jpg: crate::drop::jpg_bytes(&blue, 200, 300, 0.9).unwrap(), w: 200, h: 300 },
        ];
        let pdf = d.join("фото.pdf");
        write_pdf(&pages, &pdf).unwrap();
        // открываем тем же Windows.Data.Pdf: две страницы, первая альбомная и красная
        let out = d.join("стр");
        let n = render(&pdf, &out, &|_| {}).unwrap();
        assert_eq!(n, 2);
        let a = out.join("стр. 01.png");
        let png = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&a).unwrap()));
        let mut r = png.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        let info = r.next_frame(&mut buf).unwrap();
        assert!(info.width > info.height, "альбомная");
        let ch = info.line_size / info.width as usize;
        let mid = (info.height as usize / 2) * info.line_size + info.width as usize / 2 * ch;
        assert!(buf[mid] > 200 && buf[mid + 1] < 60, "красная: {:?}", &buf[mid..mid + ch]);
        assert!(out.join("стр. 02.png").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Word есть не везде: проверка вручную (`cargo test word_live -- --ignored`).
    #[test]
    #[ignore]
    fn word_live() {
        assert!(has_word());
        let d = std::env::temp_dir().join(format!("claudecat-word-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rtf = d.join("письмо.rtf");
        std::fs::write(&rtf, r"{\rtf1\ansi Hello from Nortex Cat\par}").unwrap();
        let pdf = d.join("письмо.pdf");
        word(&rtf, &pdf, true).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        let docx = d.join("назад.docx");
        word(&pdf, &docx, false).unwrap();
        assert!(std::fs::read(&docx).unwrap().starts_with(b"PK"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
