//! Яркость встроенного экрана ноутбука — через WMI (`root\WMI`,
//! `WmiMonitorBrightness`), как ползунок в Windows. Без админа.

use windows::core::{BSTR, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn connect() -> Option<IWbemServices> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let svc = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
        CoSetProxyBlanket(&svc, 10 /* RPC_C_AUTHN_WINNT */, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
        Some(svc)
    }
}

/// Все объекты по запросу.
fn query(svc: &IWbemServices, q: &str) -> Vec<IWbemClassObject> {
    let mut out = Vec::new();
    unsafe {
        let Ok(en) = svc.ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None) else {
            return out;
        };
        loop {
            let mut objs = [None];
            let mut n = 0u32;
            if en.Next(WBEM_INFINITE, &mut objs, &mut n).is_err() || n == 0 {
                break;
            }
            if let Some(o) = objs[0].take() {
                out.push(o);
            }
        }
    }
    out
}

enum Val {
    Num(i64),
    Text(String),
    None,
}

fn get(o: &IWbemClassObject, name: &str) -> Val {
    let n = wstr(name);
    unsafe {
        let mut v = VARIANT::default();
        if o.Get(PCWSTR(n.as_ptr()), 0, &mut v, None, None).is_err() {
            return Val::None;
        }
        let inner = &v.Anonymous.Anonymous;
        let r = match inner.vt {
            VT_UI1 => Val::Num(inner.Anonymous.bVal as i64),
            VT_I4 | VT_UI4 => Val::Num(inner.Anonymous.lVal as i64),
            VT_BSTR => Val::Text(inner.Anonymous.bstrVal.to_string()),
            _ => Val::None,
        };
        let _ = VariantClear(&mut v);
        r
    }
}

fn num_variant(vt: VARENUM, v: i32) -> VARIANT {
    let mut x = VARIANT::default();
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = vt;
        inner.Anonymous.lVal = v;
    }
    x
}

/// Яркость встроенного экрана (0–100), None — его нет (настольный ПК).
pub fn read() -> Option<u32> {
    let svc = connect()?;
    query(&svc, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE").iter().find_map(|o| match get(o, "CurrentBrightness") {
        Val::Num(n) => Some(n.clamp(0, 100) as u32),
        _ => None,
    })
}

/// Поставить яркость встроенного экрана. false — не вышло.
pub fn set(pct: u32) -> bool {
    let Some(svc) = connect() else { return false };
    let paths: Vec<String> = query(&svc, "SELECT __PATH FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")
        .iter()
        .filter_map(|o| match get(o, "__PATH") {
            Val::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    if paths.is_empty() {
        return false;
    }
    unsafe {
        let mut class = None;
        if svc.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None).is_err() {
            return false;
        }
        let Some(class) = class else { return false };
        let name = wstr("WmiSetBrightness");
        let mut sig = None;
        if class.GetMethod(PCWSTR(name.as_ptr()), 0, &mut sig, std::ptr::null_mut()).is_err() {
            return false;
        }
        let Some(sig) = sig else { return false };
        let Ok(args) = sig.SpawnInstance(0) else { return false };
        let (t, b) = (wstr("Timeout"), wstr("Brightness"));
        let timeout = num_variant(VT_I4, 0);
        let level = num_variant(VT_UI1, pct.min(100) as i32);
        if args.Put(PCWSTR(t.as_ptr()), 0, &timeout, 0).is_err() || args.Put(PCWSTR(b.as_ptr()), 0, &level, 0).is_err() {
            return false;
        }
        let mut ok = false;
        for p in paths {
            ok |= svc.ExecMethod(&BSTR::from(p), &BSTR::from("WmiSetBrightness"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &args, None, None).is_ok();
        }
        ok
    }
}
