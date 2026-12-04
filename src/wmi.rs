//! Простые запросы к WMI из любого пространства имён (без админа).

use windows::core::{BSTR, PCWSTR};
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

pub struct Wmi(IWbemServices);

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(i64),
    Bool(bool),
    Text(String),
    None,
}

impl Val {
    pub fn num(&self) -> Option<i64> {
        match self {
            Val::Num(n) => Some(*n),
            Val::Text(s) => s.trim().parse().ok(),
            Val::Bool(b) => Some(*b as i64),
            Val::None => None,
        }
    }
    pub fn text(&self) -> Option<String> {
        match self {
            Val::Text(s) => Some(s.clone()),
            Val::Num(n) => Some(n.to_string()),
            _ => None,
        }
    }
    pub fn bool(&self) -> Option<bool> {
        match self {
            Val::Bool(b) => Some(*b),
            Val::Num(n) => Some(*n != 0),
            _ => None,
        }
    }
}

fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

impl Wmi {
    /// Подключиться, например к `ROOT\CIMV2`.
    pub fn connect(ns: &str) -> Option<Wmi> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let svc = loc.ConnectServer(&BSTR::from(ns), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None).ok()?;
            CoSetProxyBlanket(&svc, 10 /* RPC_C_AUTHN_WINNT */, 0, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE).ok()?;
            Some(Wmi(svc))
        }
    }

    /// Строки ответа: значения запрошенных полей по порядку.
    pub fn rows(&self, q: &str, fields: &[&str]) -> Vec<Vec<Val>> {
        let mut out = Vec::new();
        unsafe {
            let Ok(en) = self.0.ExecQuery(&BSTR::from("WQL"), &BSTR::from(q), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None) else {
                return out;
            };
            loop {
                let mut objs = [None];
                let mut n = 0u32;
                if en.Next(10_000, &mut objs, &mut n).is_err() || n == 0 {
                    break;
                }
                if let Some(o) = objs[0].take() {
                    out.push(fields.iter().map(|f| get(&o, f)).collect());
                }
            }
        }
        out
    }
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
            VT_I2 | VT_UI2 => Val::Num(inner.Anonymous.iVal as u16 as i64),
            VT_I4 => Val::Num(inner.Anonymous.lVal as i64),
            VT_UI4 => Val::Num(inner.Anonymous.ulVal as i64),
            VT_I8 | VT_UI8 => Val::Num(inner.Anonymous.llVal),
            VT_BOOL => Val::Bool(inner.Anonymous.boolVal.as_bool()),
            VT_BSTR => Val::Text(inner.Anonymous.bstrVal.to_string()),
            _ => Val::None,
        };
        let _ = VariantClear(&mut v);
        r
    }
}
