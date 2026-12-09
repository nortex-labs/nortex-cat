//! Короткий HTTP-запрос через WinHTTP (http и https, любой порт, GET и POST).
//!
//! WinHTTP берёт настройки прокси Windows и не требует ничего ставить.

use crate::win::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

/// Закрывает дескрипторы WinHTTP при выходе.
struct H(*mut core::ffi::c_void);

impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// Разбирает ссылку: (https ли, хост, порт, путь с запросом).
pub fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let (hostport, path) = rest.split_once('/').map_or((rest, "/".to_string()), |(h, p)| (h, format!("/{p}")));
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (hostport, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    Some((secure, host.to_string(), port, path))
}

/// Запрос. `body` — (тип содержимого, байты) для POST. Возвращает код ответа и тело.
/// `wait_ms` — сколько ждать ответа (для долгого опроса — дольше).
pub fn request(url: &str, body: Option<(&str, &[u8])>, wait_ms: i32) -> Result<(u32, Vec<u8>), String> {
    request_t(url, body, 15_000, wait_ms)
}

/// То же, но со своим временем на отправку: большой файл уходит долго.
pub fn request_t(url: &str, body: Option<(&str, &[u8])>, send_ms: i32, wait_ms: i32) -> Result<(u32, Vec<u8>), String> {
    let mut out = Vec::new();
    let status = fetch(url, body, send_ms, wait_ms, &mut |b| {
        out.extend_from_slice(b);
        if out.len() > 4 << 20 {
            return Err("слишком длинный ответ".into());
        }
        Ok(())
    })?;
    Ok((status, out))
}

/// Скачать в файл (GET, переходы по ссылкам WinHTTP делает сам). `progress` — скачано байт.
pub fn download(url: &str, dest: &std::path::Path, progress: &dyn Fn(u64)) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(dest).map_err(|e| format!("не записать файл: {e}"))?);
    let mut got = 0u64;
    let r = fetch(url, None, 15_000, 60_000, &mut |b| {
        got += b.len() as u64;
        progress(got);
        f.write_all(b).map_err(|e| format!("не записать файл: {e}"))
    });
    let r = r.and_then(|status| {
        f.flush().map_err(|e| format!("не записать файл: {e}"))?;
        if status == 200 { Ok(()) } else { Err(format!("сервер ответил {status}")) }
    });
    if r.is_err() {
        drop(f);
        let _ = std::fs::remove_file(dest);
    }
    r
}

/// Запрос; тело ответа уходит в `sink` кусками.
fn fetch(url: &str, body: Option<(&str, &[u8])>, send_ms: i32, wait_ms: i32, sink: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<u32, String> {
    let (secure, host, port, path) = split_url(url).ok_or("неверная ссылка")?;
    let err = || unsafe { windows_sys::Win32::Foundation::GetLastError() };
    unsafe {
        let session = H(WinHttpOpen(wide("NortexCat").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err("нет доступа в интернет".into());
        }
        WinHttpSetTimeouts(session.0, 10_000, 10_000, send_ms, wait_ms);
        let conn = H(WinHttpConnect(session.0, wide(&host).as_ptr(), port, 0));
        if conn.0.is_null() {
            return Err(format!("нет связи ({})", err()));
        }
        let verb = if body.is_some() { "POST" } else { "GET" };
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let req = H(WinHttpOpenRequest(conn.0, wide(verb).as_ptr(), wide(&path).as_ptr(), null(), null(), null(), flags));
        if req.0.is_null() {
            return Err(format!("нет связи ({})", err()));
        }
        let (headers, data): (Vec<u16>, &[u8]) = match body {
            Some((ctype, b)) => (wide(&format!("Content-Type: {ctype}\r\n")), b),
            None => (vec![0], &[]),
        };
        let hlen = if body.is_some() { u32::MAX } else { 0 };
        let hptr = if body.is_some() { headers.as_ptr() } else { null() };
        if WinHttpSendRequest(req.0, hptr, hlen, data.as_ptr() as _, data.len() as u32, data.len() as u32, 0) == 0 {
            return Err(net_error(err()));
        }
        if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return Err(net_error(err()));
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as _,
            &mut len,
            null_mut(),
        );
        let mut buf = vec![0u8; 64 << 10];
        loop {
            let mut n = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 {
                return Err("связь оборвалась".into());
            }
            if n == 0 {
                break;
            }
            sink(&buf[..n as usize])?;
        }
        Ok(status)
    }
}

/// Понятное слово вместо кода ошибки WinHTTP.
fn net_error(code: u32) -> String {
    match code {
        12002 => "сервер долго не отвечает".into(),
        12007 => "не нашёл сервер — нет интернета?".into(),
        12029 | 12030 | 12031 => "нет связи с сервером".into(),
        12175 | 12045 | 12038 | 12037 => "не удалось проверить защищённое соединение".into(),
        _ => format!("нет связи ({code})"),
    }
}

#[cfg(test)]
mod tests {
    use super::split_url;

    #[test]
    fn splits_urls() {
        assert_eq!(split_url("https://api.telegram.org/bot1:x/getMe"), Some((true, "api.telegram.org".into(), 443, "/bot1:x/getMe".into())));
        assert_eq!(split_url("http://127.0.0.1:8765/bot1:x/getMe?a=1"), Some((false, "127.0.0.1".into(), 8765, "/bot1:x/getMe?a=1".into())));
        assert_eq!(split_url("http://host"), Some((false, "host".into(), 80, "/".into())));
        assert_eq!(split_url("ftp://host/"), None);
    }
}
