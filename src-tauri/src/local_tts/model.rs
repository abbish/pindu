//! Kokoro 推理：音素 → 编号（模型自带的音素表，编进程序）→ ONNX → 24 kHz 波形。
//! 会话与词典加载一次后常驻，空闲 `IDLE_UNLOAD` 后卸载（模型常驻要几百 MB 内存）。

use super::g2p::{phonemize, Lexicon};
use crate::error::{AppError, AppResult};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

pub const SAMPLE_RATE: u32 = 24_000;
/// 一次最多送进模型的音素数（模型上限 510）；长段按句子拆开分几次合成再接起来
const MAX_TOKENS: usize = 400;
/// 音色文件：每行 256 个 float，第 N 行用于 N 个音素的输入
const STYLE_DIM: usize = 256;

pub const IDLE_UNLOAD: std::time::Duration = std::time::Duration::from_secs(600);

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// 已加载的词典：美音 false / 英音 true
static LEXICONS: Mutex<Vec<(bool, Arc<Lexicon>)>> = Mutex::new(Vec::new());
static LAST_USED: Mutex<Option<std::time::Instant>> = Mutex::new(None);

fn vocab() -> &'static HashMap<char, i64> {
    static VOCAB: OnceLock<HashMap<char, i64>> = OnceLock::new();
    VOCAB.get_or_init(|| {
        let raw: HashMap<String, i64> =
            serde_json::from_str(include_str!("vocab.json")).expect("音素表格式");
        raw.into_iter()
            .filter_map(|(k, v)| {
                let mut chars = k.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Some((c, v)),
                    _ => None,
                }
            })
            .collect()
    })
}

/// 卸载会话与词典（删除模型时、空闲够久时）
pub fn unload() {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
    LEXICONS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// 空闲够久就卸载；正在合成（拿着锁）时不动
pub fn unload_if_idle() {
    let idle = LAST_USED
        .lock()
        .map(|t| t.is_some_and(|t| t.elapsed() >= IDLE_UNLOAD))
        .unwrap_or(false);
    if idle {
        if let Ok(mut session) = SESSION.try_lock() {
            *session = None;
            LEXICONS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }
}

fn lexicon(british: bool, files: [&Path; 2]) -> AppResult<Arc<Lexicon>> {
    let mut loaded = LEXICONS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, lex)) = loaded.iter().find(|(b, _)| *b == british) {
        return Ok(lex.clone());
    }
    let read = |p: &Path| {
        std::fs::read_to_string(p)
            .map_err(|e| AppError::InternalError(format!("读取读音词典失败：{e}")))
    };
    let lex = Arc::new(
        Lexicon::from_json(&read(files[0])?, &read(files[1])?, british)
            .map_err(AppError::InternalError)?,
    );
    loaded.push((british, lex.clone()));
    Ok(lex)
}

/// 按句子拆成每段不超过 `MAX_TOKENS` 个音素；一句本身太长时在逗号或空格处再拆
fn chunks(phonemes: &str) -> Vec<String> {
    let mut sentences: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in phonemes.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | ';') {
            sentences.push(std::mem::take(&mut current).trim().to_string());
        }
    }
    if !current.trim().is_empty() {
        sentences.push(current.trim().to_string());
    }
    let mut out: Vec<String> = Vec::new();
    for sentence in sentences {
        for piece in split_long(&sentence) {
            match out.last_mut() {
                Some(last) if last.chars().count() + 1 + piece.chars().count() <= MAX_TOKENS => {
                    last.push(' ');
                    last.push_str(&piece);
                }
                _ => out.push(piece),
            }
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

fn split_long(sentence: &str) -> Vec<String> {
    if sentence.chars().count() <= MAX_TOKENS {
        return vec![sentence.to_string()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    for word in sentence.split(' ') {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > MAX_TOKENS {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        // 一个“词”本身就超长（不会出现在正常文字里）：截断
        current.extend(word.chars().take(MAX_TOKENS));
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn ids_of(phonemes: &str) -> Vec<i64> {
    let vocab = vocab();
    phonemes
        .chars()
        .filter_map(|c| vocab.get(&c).copied())
        .collect()
}

fn threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(1, 4)
}

/// 合成一段英文，返回 24 kHz 波形
pub fn synthesize(
    model: &Path,
    voice: &Path,
    dicts: [&Path; 2],
    british: bool,
    text: &str,
    speed: f32,
) -> AppResult<Vec<f32>> {
    // 只有标点或中文时不合成（否则会读出一小段杂音）
    if !text.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(AppError::ValidationError("没有能朗读的英文".to_string()));
    }
    let lex = lexicon(british, dicts)?;
    let phonemes = phonemize(text, &lex);
    let pieces: Vec<Vec<i64>> = chunks(&phonemes)
        .iter()
        .map(|p| ids_of(p))
        .filter(|ids| !ids.is_empty())
        .collect();
    if pieces.is_empty() {
        return Err(AppError::ValidationError("没有能朗读的英文".to_string()));
    }
    let styles =
        std::fs::read(voice).map_err(|e| AppError::InternalError(format!("读取音色失败：{e}")))?;
    let style_rows = styles.len() / (STYLE_DIM * 4);
    if style_rows == 0 {
        return Err(AppError::InternalError("音色文件不完整".to_string()));
    }

    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut t) = LAST_USED.lock() {
        *t = Some(std::time::Instant::now());
    }
    if guard.is_none() {
        crate::onnx_runtime::ensure()?;
        let load = |e: String| AppError::InternalError(format!("加载本机朗读模型失败：{e}"));
        let session = Session::builder()
            .map_err(|e| load(e.to_string()))?
            .with_intra_threads(threads())
            .map_err(|e| load(e.to_string()))?
            .commit_from_file(model)
            .map_err(|e| load(e.to_string()))?;
        *guard = Some(session);
    }
    let session = guard.as_mut().expect("刚加载");
    let ort_err = |e: ort::Error| AppError::InternalError(format!("本机朗读失败：{e}"));

    let mut audio = Vec::new();
    for ids in pieces {
        let row = ids.len().min(style_rows - 1);
        let style: Vec<f32> = styles[row * STYLE_DIM * 4..(row + 1) * STYLE_DIM * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let mut input = Vec::with_capacity(ids.len() + 2);
        input.push(0);
        input.extend(ids);
        input.push(0);
        let n = input.len();
        let input_ids = Tensor::from_array(([1usize, n], input)).map_err(ort_err)?;
        let style = Tensor::from_array(([1usize, STYLE_DIM], style)).map_err(ort_err)?;
        let speed = Tensor::from_array(([1usize], vec![speed])).map_err(ort_err)?;
        let out = session
            .run(ort::inputs!["input_ids" => input_ids, "style" => style, "speed" => speed])
            .map_err(ort_err)?;
        let (_, wave) = out
            .get("waveform")
            .ok_or_else(|| AppError::InternalError("本机朗读模型没有输出声音".to_string()))?
            .try_extract_tensor::<f32>()
            .map_err(ort_err)?;
        audio.extend_from_slice(wave);
    }
    // 空闲计时从合成完算起（排队、加载、合成都不算空闲）
    if let Ok(mut t) = LAST_USED.lock() {
        *t = Some(std::time::Instant::now());
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocab_covers_misaki_symbols() {
        let v = vocab();
        for c in ['ˈ', 'ə', 'ɹ', 'A', 'I', 'O', 'ᵻ', ' ', '.', ',', 'ʧ', 'ʤ'] {
            assert!(v.contains_key(&c), "{c}");
        }
        assert!(!ids_of("həlˈO, wˈɜɹld!").is_empty());
    }

    #[test]
    fn long_text_is_split_at_sentences() {
        let sentence = "ab ".repeat(60).trim().to_string() + ".";
        let text = format!("{sentence} {sentence} {sentence}");
        let parts = chunks(&text);
        assert!(parts.len() >= 2);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_TOKENS));
        // 一句超长：按空格拆
        let long = "abcd ".repeat(200);
        assert!(split_long(long.trim())
            .iter()
            .all(|p| p.chars().count() <= MAX_TOKENS));
    }
}
