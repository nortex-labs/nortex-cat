//! Нейросеть для Мяу-свитчера: котик не уверен — она смотрит на всё предложение и выбирает
//! вариант. Работает на этом компьютере: текст никуда не уходит.
//!
//! Модель — RuModernBERT-small (deepvk, Apache 2.0): угадывает закрытое слово по соседям.
//! С Hugging Face скачивается как есть (143 МБ), здесь ужимается до 36 МБ (числа по байту)
//! и лежит рядом с котиком. В память читается, только когда есть о чём спросить,
//! и через пару минут без вопросов выгружается.
//!
//! Здесь: скачивание, разбивка текста на куски, счёт. Когда спросить и что с ответом —
//! `switcher.rs`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- файл

/// Точная версия модели: другой файл по этой ссылке не появится.
const URL: &str = "https://huggingface.co/deepvk/RuModernBERT-small/resolve/06d09cc59b2c4f61cb84e398e96e17aeead5b8b8/";
/// (файл, размер, SHA-256)
const PARTS: [(&str, u64, &str); 2] = [
    ("model.safetensors", 138_366_344, "48b495cbb8e5add5c723c6cb34a812028f2f85f6a4196670bac207e55255336c"),
    ("tokenizer.json", 4_753_266, "c166ae391d765915521dce27bf940cc9c7bff5050260f652f9327a7df1b9cd56"),
];
const MAGIC: &[u8; 8] = b"NCBRAIN1";

/// Где лежит ужатая модель: рядом с моделью голоса.
pub fn path() -> PathBuf {
    crate::voice::model_path().with_file_name("brain.bin")
}

pub fn ready() -> bool {
    std::fs::metadata(path()).is_ok_and(|m| m.len() > 20 << 20)
}

static DL_ON: AtomicBool = AtomicBool::new(false);
static DL: crate::voice::Progress = crate::voice::Progress::new();
/// Сколько уже скачано файлами до текущего.
static DL_BASE: AtomicU64 = AtomicU64::new(0);
static DL_ERR: Mutex<Option<String>> = Mutex::new(None);

pub fn state() -> crate::voice::Model {
    use crate::voice::Model;
    if DL_ON.load(Ordering::Relaxed) {
        let done = DL_BASE.load(Ordering::Relaxed) + DL.done.load(Ordering::Relaxed);
        return Model::Downloading { done, total: PARTS.iter().map(|p| p.1).sum() };
    }
    if ready() {
        return Model::Ready;
    }
    match DL_ERR.lock().ok().and_then(|g| g.clone()) {
        Some(e) => Model::Failed(e),
        None => Model::Missing,
    }
}

/// Скачать и ужать модель в фоне (если ещё нет и не качается).
pub fn download() {
    if ready() || DL_ON.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Ok(mut g) = DL_ERR.lock() {
        *g = None;
    }
    std::thread::spawn(|| {
        let mut r = Err(String::new());
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_secs(15));
            }
            r = fetch_all();
            if r.is_ok() {
                break;
            }
            crate::mood::note(&format!("нейросеть: попытка {} не удалась: {r:?}", attempt + 1));
        }
        match &r {
            Ok(()) => crate::mood::note("нейросеть: модель готова"),
            Err(e) => {
                if let Ok(mut g) = DL_ERR.lock() {
                    *g = Some(e.clone());
                }
            }
        }
        DL_ON.store(false, Ordering::Relaxed);
    });
}

fn fetch_all() -> Result<(), String> {
    let to = path();
    let file = |name: &str| to.with_file_name(format!("brain-{name}"));
    DL_BASE.store(0, Ordering::Relaxed);
    for (name, size, sha) in PARTS {
        let f = file(name);
        let good = || crate::fleas::sha256(&f.to_string_lossy()).is_some_and(|h| h.eq_ignore_ascii_case(sha));
        // прошлая попытка могла успеть скачать этот файл
        if !good() {
            crate::voice::fetch(&format!("{URL}{name}"), &f, size, &DL)?;
            if !good() {
                let _ = std::fs::remove_file(&f);
                return Err("скачалось с ошибкой".into());
            }
        }
        DL.done.store(0, Ordering::Relaxed);
        DL_BASE.fetch_add(size, Ordering::Relaxed);
    }
    let raw = std::fs::read(file(PARTS[0].0)).map_err(|e| e.to_string())?;
    let tok = std::fs::read(file(PARTS[1].0)).map_err(|e| e.to_string())?;
    let packed = pack(&raw, &tok).ok_or("файл модели не разобрать")?;
    let tmp = to.with_extension("part");
    std::fs::write(&tmp, packed).and_then(|_| std::fs::rename(&tmp, &to)).map_err(|e| e.to_string())?;
    for (name, ..) in PARTS {
        let _ = std::fs::remove_file(file(name));
    }
    Ok(())
}

// ---------------------------------------------------------------- ужать

const DIM: usize = 384;
const HEADS: usize = 6;
const HEAD: usize = DIM / HEADS;
const FF: usize = 576;
const LAYERS: usize = 12;
const VOCAB: usize = 50_368;
const CLS: u16 = 50_281;
const SEP: u16 = 50_282;
const MASK: u16 = 50_284;

/// Буквы, которыми словарь модели записывает байты (как в GPT-2): символ → байт.
fn byte_of() -> HashMap<char, u8> {
    let plain = |b: u32| (33..=126).contains(&b) || (161..=172).contains(&b) || (174..=255).contains(&b);
    let mut extra = 256;
    (0..256u32)
        .map(|b| {
            let c = if plain(b) { b } else { extra += 1; extra - 1 };
            (char::from_u32(c).unwrap_or(' '), b as u8)
        })
        .collect()
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect()
}

/// Из файлов Hugging Face — один свой: куски слов, правила склейки, числа по байту.
fn pack(raw: &[u8], tok: &[u8]) -> Option<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    // куски слов: длина и байты, по номеру
    let j: serde_json::Value = serde_json::from_slice(tok).ok()?;
    let vocab = j["model"]["vocab"].as_object()?;
    let map = byte_of();
    let mut words: Vec<Vec<u8>> = vec![Vec::new(); VOCAB];
    let mut ids: HashMap<&str, u16> = HashMap::new();
    for (w, id) in vocab {
        let id = id.as_u64()? as usize;
        ids.insert(w, id as u16);
        *words.get_mut(id)? = w.chars().map(|c| map.get(&c).copied()).collect::<Option<Vec<u8>>>().unwrap_or_default();
    }
    for w in &words {
        out.push(w.len().min(255) as u8);
        out.extend(&w[..w.len().min(255)]);
    }
    // склейки по порядку: левый, правый, что вышло
    let merges = j["model"]["merges"].as_array()?;
    out.extend((merges.len() as u32).to_le_bytes());
    for m in merges {
        let (a, b) = match m {
            serde_json::Value::Array(v) => (v.first()?.as_str()?, v.get(1)?.as_str()?),
            m => m.as_str()?.split_once(' ')?,
        };
        for id in [*ids.get(a)?, *ids.get(b)?, *ids.get(format!("{a}{b}").as_str())?] {
            out.extend(id.to_le_bytes());
        }
    }
    // числа
    let head = u64::from_le_bytes(raw.get(..8)?.try_into().ok()?) as usize;
    let h: serde_json::Value = serde_json::from_slice(raw.get(8..8 + head)?).ok()?;
    let tensor = |name: &str, len: usize| -> Option<Vec<f32>> {
        let t = &h[name];
        let (a, b) = (t["data_offsets"][0].as_u64()? as usize, t["data_offsets"][1].as_u64()? as usize);
        let v = floats(raw.get(8 + head + a..8 + head + b)?);
        (t["dtype"] == "F32" && v.len() == len).then_some(v)
    };
    for (name, rows, cols) in layout() {
        let v = tensor(&name, rows * cols)?;
        if rows == 1 {
            v.iter().for_each(|x| out.extend(x.to_le_bytes()));
            continue;
        }
        for row in v.chunks_exact(cols) {
            let k = row.iter().fold(0f32, |m, x| m.max(x.abs())) / 127.0;
            out.extend(k.to_le_bytes());
            out.extend(row.iter().map(|x| if k > 0.0 { (x / k).round() as i8 as u8 } else { 0 }));
        }
    }
    Some(out)
}

/// Какие числа и в каком порядке лежат: (имя, строк, в строке). Одна строка — без сжатия.
fn layout() -> Vec<(String, usize, usize)> {
    let mut v = vec![("model.embeddings.tok_embeddings.weight".to_string(), VOCAB, DIM), ("decoder.bias".into(), 1, VOCAB), ("model.embeddings.norm.weight".into(), 1, DIM)];
    for i in 0..LAYERS {
        let p = format!("model.layers.{i}.");
        if i > 0 {
            v.push((format!("{p}attn_norm.weight"), 1, DIM));
        }
        v.push((format!("{p}attn.Wqkv.weight"), 3 * DIM, DIM));
        v.push((format!("{p}attn.Wo.weight"), DIM, DIM));
        v.push((format!("{p}mlp_norm.weight"), 1, DIM));
        v.push((format!("{p}mlp.Wi.weight"), 2 * FF, DIM));
        v.push((format!("{p}mlp.Wo.weight"), DIM, FF));
    }
    v.push(("model.final_norm.weight".into(), 1, DIM));
    v.push(("head.dense.weight".into(), DIM, DIM));
    v.push(("head.norm.weight".into(), 1, DIM));
    v
}

// ---------------------------------------------------------------- модель в памяти

struct Layer {
    /// У первого слоя выравнивания перед вниманием нет.
    an: Option<Vec<f32>>,
    qkv: Vec<f32>,
    o: Vec<f32>,
    mn: Vec<f32>,
    wi: Vec<f32>,
    wo: Vec<f32>,
}

struct Net {
    /// Кусок слова → номер.
    ids: HashMap<Vec<u8>, u16>,
    /// (левый, правый) → (очередь, что вышло).
    merges: HashMap<(u16, u16), (u32, u16)>,
    /// Таблица слов — по байту на число, с множителем строки: она больше всего остального.
    emb: Vec<i8>,
    emb_k: Vec<f32>,
    bias: Vec<f32>,
    en: Vec<f32>,
    layers: Vec<Layer>,
    fin: Vec<f32>,
    dense: Vec<f32>,
    hn: Vec<f32>,
}

struct Rd<'a>(&'a [u8]);

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn row(&mut self, n: usize) -> Option<Vec<f32>> {
        self.take(n * 4).map(floats)
    }

    fn matrix(&mut self, rows: usize, cols: usize) -> Option<Vec<f32>> {
        let mut v = Vec::with_capacity(rows * cols);
        for _ in 0..rows {
            let k = self.row(1)?[0];
            v.extend(self.take(cols)?.iter().map(|&x| x as i8 as f32 * k));
        }
        Some(v)
    }
}

impl Net {
    fn load(data: &[u8]) -> Option<Net> {
        let mut r = Rd(data);
        if r.take(8)? != MAGIC {
            return None;
        }
        let mut ids = HashMap::with_capacity(VOCAB);
        for id in 0..VOCAB {
            let n = r.take(1)?[0] as usize;
            let w = r.take(n)?;
            if n > 0 {
                ids.insert(w.to_vec(), id as u16);
            }
        }
        let n = u32::from_le_bytes(r.take(4)?.try_into().ok()?) as usize;
        let mut merges = HashMap::with_capacity(n);
        for (i, m) in r.take(n * 6)?.as_chunks::<6>().0.iter().enumerate() {
            let id = |k: usize| u16::from_le_bytes([m[k], m[k + 1]]);
            merges.insert((id(0), id(2)), (i as u32, id(4)));
        }
        let (mut emb, mut emb_k) = (Vec::with_capacity(VOCAB * DIM), Vec::with_capacity(VOCAB));
        for _ in 0..VOCAB {
            emb_k.push(r.row(1)?[0]);
            emb.extend(r.take(DIM)?.iter().map(|&x| x as i8));
        }
        let (bias, en) = (r.row(VOCAB)?, r.row(DIM)?);
        let mut layers = Vec::with_capacity(LAYERS);
        for i in 0..LAYERS {
            layers.push(Layer {
                an: if i > 0 { Some(r.row(DIM)?) } else { None },
                qkv: r.matrix(3 * DIM, DIM)?,
                o: r.matrix(DIM, DIM)?,
                mn: r.row(DIM)?,
                wi: r.matrix(2 * FF, DIM)?,
                wo: r.matrix(DIM, FF)?,
            });
        }
        let (fin, dense, hn) = (r.row(DIM)?, r.matrix(DIM, DIM)?, r.row(DIM)?);
        r.0.is_empty().then_some(Net { ids, merges, emb, emb_k, bias, en, layers, fin, dense, hn })
    }

    /// Текст → номера кусков (пробелы внутри — одиночные).
    fn encode(&self, text: &str) -> Vec<u16> {
        let mut out = Vec::new();
        for w in pieces(text) {
            let mut v: Vec<u16> = w.bytes().filter_map(|b| self.ids.get(&vec![b]).copied()).collect();
            // склеиваем ту пару, что в списке раньше
            while let Some((i, &(_, id))) = v.windows(2).enumerate().filter_map(|(i, p)| self.merges.get(&(p[0], p[1])).map(|m| (i, m))).min_by_key(|x| x.1 .0) {
                v[i] = id;
                v.remove(i + 1);
            }
            out.extend(v);
        }
        out
    }

    /// ln P каждого нужного куска на месте `at` при таких кусках вокруг.
    fn guess(&self, ids: &[u16], at: usize, want: &[u16]) -> Vec<f32> {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
            // SAFETY: процессор умеет AVX2 и FMA — проверили
            return unsafe { self.guess_avx2(ids, at, want) };
        }
        self.guess_any(ids, at, want)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    fn guess_avx2(&self, ids: &[u16], at: usize, want: &[u16]) -> Vec<f32> {
        self.guess_any(ids, at, want)
    }

    /// Прямой проход ModernBERT. Предложение короткое (до `CTX` кусков), поэтому
    /// «ближнее» внимание (64 куска в стороны) здесь то же, что и полное.
    #[inline(always)]
    fn guess_any(&self, ids: &[u16], at: usize, want: &[u16]) -> Vec<f32> {
        let n = ids.len();
        let mut x: Vec<f32> = Vec::with_capacity(n * DIM);
        for &id in ids {
            let (a, k) = (id as usize * DIM, self.emb_k[id as usize]);
            x.extend(self.emb[a..a + DIM].iter().map(|&v| v as f32 * k));
        }
        norm(&mut x, &self.en);
        let (far, near) = (turns(n, 160_000.0), turns(n, 10_000.0));
        let (mut h, mut qkv, mut att) = (Vec::new(), Vec::new(), Vec::new());
        for (i, l) in self.layers.iter().enumerate() {
            // внимание
            h.clone_from(&x);
            if let Some(an) = &l.an {
                norm(&mut h, an);
            }
            mul(&h, &l.qkv, DIM, &mut qkv);
            let rot = if i % 3 == 0 { &far } else { &near };
            att.clear();
            att.resize(n * DIM, 0.0);
            for hd in 0..HEADS {
                attend(&mut qkv, n, hd, rot, &mut att);
            }
            mul(&att, &l.o, DIM, &mut h);
            add(&mut x, &h);
            // остальное
            h.clone_from(&x);
            norm(&mut h, &l.mn);
            mul(&h, &l.wi, DIM, &mut qkv);
            att.clear();
            for row in qkv.chunks_exact(2 * FF) {
                let (a, g) = row.split_at(FF);
                att.extend(a.iter().zip(g).map(|(&a, &g)| gelu(a) * g));
            }
            mul(&att, &l.wo, FF, &mut h);
            add(&mut x, &h);
        }
        // дальше — только нужное место
        let mut y = x[at * DIM..(at + 1) * DIM].to_vec();
        norm(&mut y, &self.fin);
        mul(&y, &self.dense, DIM, &mut h);
        h.iter_mut().for_each(|v| *v = gelu(*v));
        norm(&mut h, &self.hn);
        let logits: Vec<f32> = self.emb.as_chunks::<DIM>().0.iter().zip(&self.emb_k).zip(&self.bias).map(|((r, k), b)| dot_i8(&h, r) * k + b).collect();
        let top = logits.iter().copied().fold(f32::MIN, f32::max);
        let sum: f32 = logits.iter().map(|v| (v - top).exp()).sum();
        want.iter().map(|&w| logits[w as usize] - top - sum.ln()).collect()
    }
}

/// Внимание одной «головы»: `qkv` — по строке на кусок (запросы, ключи, значения).
#[inline(always)]
fn attend(qkv: &mut [f32], n: usize, hd: usize, rot: &[(f32, f32)], out: &mut [f32]) {
    let half = HEAD / 2;
    for t in 0..n {
        for part in 0..2 {
            let a = t * 3 * DIM + part * DIM + hd * HEAD;
            let v = &mut qkv[a..a + HEAD];
            for i in 0..half {
                let (c, s) = rot[t * half + i];
                let (p, q) = (v[i], v[i + half]);
                v[i] = p * c - q * s;
                v[i + half] = q * c + p * s;
            }
        }
    }
    let at = |t: usize, part: usize| t * 3 * DIM + part * DIM + hd * HEAD;
    let mut w = vec![0f32; n];
    for t in 0..n {
        let q = &qkv[at(t, 0)..at(t, 0) + HEAD];
        for (k, w) in w.iter_mut().enumerate() {
            *w = dot(q, &qkv[at(k, 1)..at(k, 1) + HEAD]) / (HEAD as f32).sqrt();
        }
        let top = w.iter().copied().fold(f32::MIN, f32::max);
        w.iter_mut().for_each(|v| *v = (*v - top).exp());
        let sum: f32 = w.iter().sum();
        let o = &mut out[t * DIM + hd * HEAD..t * DIM + (hd + 1) * HEAD];
        for (k, w) in w.iter().enumerate() {
            for (o, v) in o.iter_mut().zip(&qkv[at(k, 2)..at(k, 2) + HEAD]) {
                *o += w / sum * v;
            }
        }
    }
}

/// Повороты по месту куска: (cos, sin).
fn turns(n: usize, base: f32) -> Vec<(f32, f32)> {
    let half = HEAD / 2;
    (0..n * half).map(|i| (i / half) as f32 / base.powf((i % half) as f32 / half as f32)).map(|a| (a.cos(), a.sin())).collect()
}

#[inline(always)]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut s = [0f32; 16];
    let (a, b) = (a.as_chunks::<16>().0, b.as_chunks::<16>().0);
    for (x, y) in a.iter().zip(b) {
        for i in 0..16 {
            s[i] = x[i].mul_add_fast(y[i], s[i]);
        }
    }
    s.iter().sum()
}

#[inline(always)]
fn dot_i8(a: &[f32], b: &[i8; DIM]) -> f32 {
    let mut s = [0f32; 16];
    for (x, y) in a.as_chunks::<16>().0.iter().zip(b.as_chunks::<16>().0) {
        for i in 0..16 {
            s[i] = x[i].mul_add_fast(y[i] as f32, s[i]);
        }
    }
    s.iter().sum()
}

trait Fast {
    fn mul_add_fast(self, b: f32, c: f32) -> f32;
}

impl Fast for f32 {
    /// Без FMA `mul_add` считает в столбик и в десятки раз медленнее — поэтому просто.
    #[inline(always)]
    fn mul_add_fast(self, b: f32, c: f32) -> f32 {
        self * b + c
    }
}

/// Каждую строку `x` (по `cols` чисел) умножить на матрицу `m` (строки по `cols`).
#[inline(always)]
fn mul(x: &[f32], m: &[f32], cols: usize, out: &mut Vec<f32>) {
    out.clear();
    for row in x.chunks_exact(cols) {
        out.extend(m.chunks_exact(cols).map(|w| dot(row, w)));
    }
}

#[inline(always)]
fn add(x: &mut [f32], y: &[f32]) {
    x.iter_mut().zip(y).for_each(|(a, b)| *a += b);
}

/// LayerNorm без сдвига.
#[inline(always)]
fn norm(x: &mut [f32], w: &[f32]) {
    for row in x.chunks_exact_mut(DIM) {
        let mean = row.iter().sum::<f32>() / DIM as f32;
        let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / DIM as f32;
        let k = 1.0 / (var + 1e-5).sqrt();
        row.iter_mut().zip(w).for_each(|(v, w)| *v = (*v - mean) * k * w);
    }
}

/// GELU: x · Ф(x); erf — приближение 7.1.26 из справочника Абрамовица и Стиган.
#[inline(always)]
fn gelu(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let p = ((((1.061_405_4 * t - 1.453_152_1) * t + 1.421_413_8) * t - 0.284_496_74) * t + 0.254_829_6) * t;
    let erf = 1.0 - p * (-z * z).exp();
    0.5 * x * (1.0 + if x < 0.0 { -erf } else { erf })
}

/// Разбить, как словарь модели: слово, число или знаки — вместе с пробелом перед ними.
fn pieces(text: &str) -> Vec<&str> {
    let kind = |c: char| if c.is_alphabetic() { 0 } else if c.is_numeric() { 1 } else if c.is_whitespace() { 3 } else { 2 };
    let c: Vec<(usize, char)> = text.char_indices().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        let from = i;
        if c[i].1 == ' ' && c.get(i + 1).is_some_and(|x| kind(x.1) != 3) {
            i += 1;
        }
        let k = kind(c[i].1);
        while i < c.len() && kind(c[i].1) == k {
            i += 1;
        }
        out.push(&text[c[from].0..c.get(i).map_or(text.len(), |x| x.0)]);
    }
    out
}

// ---------------------------------------------------------------- вопрос и ответ

/// Кусков предложения не больше: дальше от слова смысла почти нет, а считать дольше.
const CTX: usize = 56;

/// Вариант: слово, цена опечатки и общая — с частотой (`typo::weigh`).
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    pub word: String,
    pub typo: u32,
    pub score: i32,
}

/// Вопрос: что набрано до слова и после (вплотную, со знаками), само слово и варианты.
pub struct Ask {
    pub id: u64,
    pub left: String,
    pub right: String,
    pub word: String,
    pub opts: Vec<Opt>,
}

/// Ответ: варианты от лучшего и уверена ли, что первый — тот самый.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub id: u64,
    pub best: Vec<String>,
    pub sure: bool,
}

/// Насколько первый вариант должен обойти второй и само набранное (в ln P).
/// Подобрано на 1060 словах, где котик сомневался (`dump_ask`): верных 94 %.
const LEAD: f32 = 3.0;
const OVER_TYPED: f32 = 8.0;
/// Дороже этой опечатки сама не правит — только подсказывает.
const TYPO_MAX: u32 = 20;

/// Варианты по порядку: (номер, счёт), и насколько каждый вероятнее набранного.
fn judge(opts: &[Opt], lp: &[f32], typed: f32) -> (Vec<(usize, f32)>, bool) {
    let mut v: Vec<(usize, f32)> = opts.iter().zip(lp).enumerate().map(|(i, (o, lp))| (i, lp - o.typo as f32 - 0.1 * (o.score - o.typo as i32) as f32)).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    let sure = v.first().is_some_and(|&(i, s)| opts[i].typo <= TYPO_MAX && v.get(1).is_none_or(|b| s - b.1 >= LEAD) && lp[i] - typed >= OVER_TYPED);
    (v, sure)
}

impl Net {
    /// ln P каждого слова на этом месте: все его куски закрыты, открываем слева направо.
    fn words(&self, left: &str, right: &str, words: &[String]) -> Vec<f32> {
        // пробел перед словом — часть слова
        let (left, gap) = left.strip_suffix(' ').map_or((left, ""), |l| (l, " "));
        let (l, r) = (self.encode(left), self.encode(right));
        let forms: Vec<Vec<u16>> = words.iter().map(|w| self.encode(&format!("{gap}{w}"))).collect();
        let most = forms.iter().map(Vec::len).max().unwrap_or(0);
        let room = CTX.saturating_sub(most + 2);
        // место после слова нужно меньше: чаще его ещё нет
        let rn = r.len().min(room / 2).max(room.saturating_sub(l.len()).min(r.len()));
        let l = &l[l.len() - l.len().min(room - rn)..];
        // одинаковые начала считаем один раз
        let mut todo: HashMap<(usize, &[u16]), Vec<u16>> = HashMap::new();
        for f in &forms {
            for k in 0..f.len() {
                let w = todo.entry((f.len(), &f[..k])).or_default();
                if !w.contains(&f[k]) {
                    w.push(f[k]);
                }
            }
        }
        let rows: Vec<((usize, &[u16]), Vec<u16>)> = todo.into_iter().collect();
        let one = |row: &((usize, &[u16]), Vec<u16>)| -> Vec<f32> {
            let ((len, open), want) = row;
            let mut ids = vec![CLS];
            ids.extend(l);
            ids.extend(*open);
            ids.extend(std::iter::repeat_n(MASK, len - open.len()));
            ids.extend(&r[..rn]);
            ids.push(SEP);
            self.guess(&ids, 1 + l.len() + open.len(), want)
        };
        // считаем в несколько потоков, но не на всех ядрах
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 3).clamp(1, 4));
        let done: Mutex<HashMap<(usize, &[u16], u16), f32>> = Mutex::new(HashMap::new());
        std::thread::scope(|s| {
            for _ in 0..threads.min(rows.len()) {
                s.spawn(|| {
                    calm();
                    while let Some(row) = rows.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let lp = one(row);
                        if let Ok(mut d) = done.lock() {
                            d.extend(row.1.iter().zip(lp).map(|(&w, p)| ((row.0 .0, row.0 .1, w), p)));
                        }
                    }
                });
            }
        });
        let done = done.into_inner().unwrap_or_default();
        forms.iter().map(|f| (0..f.len()).map(|k| done.get(&(f.len(), &f[..k], f[k])).copied().unwrap_or(-99.0)).sum()).collect()
    }

    fn answer(&self, a: &Ask) -> Answer {
        let mut words: Vec<String> = a.opts.iter().map(|o| o.word.clone()).collect();
        words.push(a.word.clone());
        let lp = self.words(&a.left, &a.right, &words);
        let (v, sure) = judge(&a.opts, &lp, *lp.last().unwrap_or(&0.0));
        Answer { id: a.id, best: v.into_iter().map(|(i, _)| a.opts[i].word.clone()).collect(), sure }
    }
}

/// Счёт — не в ущерб остальному: приоритет ниже обычного.
fn calm() {
    use windows_sys::Win32::System::Threading::*;
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// Столько без вопросов — и модель выгружается из памяти.
const IDLE: Duration = Duration::from_secs(120);

static ASKS: Mutex<Option<mpsc::Sender<Ask>>> = Mutex::new(None);

/// Спросить. Ответ придёт в `done` из потока нейросети. Модели нет — ответа не будет.
pub fn ask(a: Ask, done: fn(Answer)) {
    let Ok(mut g) = ASKS.lock() else { return };
    let a = match g.as_ref() {
        Some(tx) => match tx.send(a) {
            Ok(()) => return,
            Err(mpsc::SendError(a)) => a, // поток уже уснул
        },
        None => a,
    };
    let (tx, rx) = mpsc::channel::<Ask>();
    let _ = tx.send(a);
    *g = Some(tx);
    std::thread::spawn(move || {
        calm();
        let t = Instant::now();
        let Some(net) = std::fs::read(path()).ok().and_then(|d| Net::load(&d)) else {
            crate::mood::note("нейросеть: файл модели не прочитать");
            return;
        };
        crate::mood::note(&format!("нейросеть: загружена за {} мс", t.elapsed().as_millis()));
        while let Ok(a) = rx.recv_timeout(IDLE) {
            done(net.answer(&a));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_text_like_the_model() {
        assert_eq!(pieces("Привет, как дела 2024?"), ["Привет", ",", " как", " дела", " 2024", "?"]);
        assert_eq!(pieces("«да» "), ["«", "да", "»", " "]);
        assert!(pieces("").is_empty());
    }

    #[test]
    fn counts_right() {
        for (x, y) in [(0.0, 0.0), (1.0, 0.841_345), (-1.0, -0.158_655), (3.0, 2.995_95)] {
            assert!((gelu(x) - y).abs() < 1e-4, "gelu({x}) = {}", gelu(x));
        }
        let b = byte_of();
        assert!(b.len() == 256 && b[&'A'] == 65 && b[&'Ġ'] == 32 && b[&'Ñ'] == 0xD1);
    }

    #[test]
    fn fixes_only_when_sure() {
        let o = |w: &str, typo, score| Opt { word: w.into(), typo, score };
        let v = [o("тебя", 12, 20), o("тебе", 12, 20), o("себе", 17, 27)];
        // явно лучше остальных и набранного
        let (r, sure) = judge(&v, &[-9.0, -1.0, -6.0], -20.0);
        assert!(sure && r[0].0 == 1);
        // два похожих — только подсказать порядок
        assert!(!judge(&v, &[-2.0, -1.0, -6.0], -20.0).1);
        // набранное само по себе вероятно (сленг, имя) — не трогать
        assert!(!judge(&v, &[-9.0, -1.0, -6.0], -5.0).1);
        // слишком далёкое слово
        assert!(!judge(&[o("рыба", 24, 30)], &[-1.0], -30.0).1);
        assert!(!judge(&[], &[], -1.0).1);
    }

    /// Ужать скачанное: `BRAIN_SRC` — папка с model.safetensors и tokenizer.json,
    /// `CLAUDECAT_MODEL_DIR` — куда положить brain.bin.
    #[test]
    #[ignore]
    fn make_brain() {
        let d = PathBuf::from(std::env::var("BRAIN_SRC").unwrap());
        let v = pack(&std::fs::read(d.join(PARTS[0].0)).unwrap(), &std::fs::read(d.join(PARTS[1].0)).unwrap()).unwrap();
        println!("{} МБ", v.len() >> 20);
        std::fs::write(path(), v).unwrap();
    }

    /// Сверка с PyTorch и замер: `BRAIN_REF` — ответы `dump_ask`, посчитанные там
    /// (`lp` — ln P каждого варианта, последним — набранное).
    #[test]
    #[ignore]
    fn live_brain() {
        let t = Instant::now();
        let net = Net::load(&std::fs::read(path()).unwrap()).unwrap();
        println!("загрузка {:?}", t.elapsed());
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(std::env::var("BRAIN_REF").unwrap()).unwrap()).unwrap();
        let every: usize = std::env::var("BRAIN_EVERY").ok().and_then(|x| x.parse().ok()).unwrap_or(1);
        let low = |s: &str| s.to_lowercase().replace('ё', "е");
        let (mut diff, mut worst, mut slow, mut spent, mut n) = (0f64, 0f32, Duration::ZERO, Duration::ZERO, 0);
        let mut res = [[0; 4]; 2]; // [ошибки, нормальные слова]: сама верно, сама неверно, подсказала верно, всего
        let from: usize = std::env::var("BRAIN_FROM").ok().and_then(|x| x.parse().ok()).unwrap_or(0);
        let mut odd = String::new();
        for r in rows.iter().skip(from).step_by(every) {
            let s = |v: &serde_json::Value| v.as_str().unwrap().to_string();
            let (i, words) = (r["i"].as_u64().unwrap() as usize, r["s"].as_array().unwrap().iter().map(s).collect::<Vec<_>>());
            if r["kind"] != "ask" {
                continue;
            }
            let (pre, _, post) = crate::typo::split(&words[i]);
            let left = words[..i].iter().map(|w| format!("{w} ")).collect::<String>() + pre;
            let right = post.to_string() + &words[i + 1..].iter().map(|w| format!(" {w}")).collect::<String>();
            let opts: Vec<Opt> = r["opts"].as_array().unwrap().iter().zip(r["costs"].as_array().unwrap()).map(|(w, c)| Opt { word: s(w), typo: c[0].as_u64().unwrap() as u32, score: c[1].as_i64().unwrap() as i32 }).collect();
            let mut all: Vec<String> = opts.iter().map(|o| o.word.clone()).collect();
            all.push(s(&r["typed"]));
            let t = Instant::now();
            let lp = net.words(&left, &right, &all);
            let el = t.elapsed();
            (spent, slow, n) = (spent + el, slow.max(el), n + 1);
            for (a, b) in lp.iter().zip(r["lp"].as_array().unwrap()) {
                let d = (a - b[0].as_f64().unwrap() as f32).abs();
                diff += d as f64 / lp.len() as f64;
                if d > worst {
                    (worst, odd) = (d, format!("{left}[{}]{right}: {lp:?} {}", s(&r["typed"]), r["lp"]));
                }
            }
            let (v, sure) = judge(&opts, &lp, lp[lp.len() - 1]);
            let ok = low(&opts[v[0].0].word) == low(r["want"].as_str().unwrap());
            let k = usize::from(r["typed"] == r["want"]);
            res[k][3] += 1;
            res[k][if !sure { 2 } else if ok { 0 } else { 1 }] += usize::from(sure || ok);
        }
        println!("слов {n}: отличие от PyTorch в среднем {:.3}, худшее {worst:.2}; на слово {:?}, дольше всего {slow:?}", diff / n as f64, spent / n as u32);
        println!("худшее: {odd}");
        for (r, name) in res.iter().zip(["ошибки", "нормальные слова"]) {
            println!("{name}: всего {}, сама верно {}, сама неверно {}, первой подсказала верное ещё {}", r[3], r[0], r[1], r[2]);
        }
    }
}
