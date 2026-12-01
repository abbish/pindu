//! 本机朗读（免费，不用账号）：Kokoro-82M（int8 ONNX，Apache-2.0）+ misaki 读音词典（Apache-2.0）。
//! 第一次用前下载到 `<数据目录>/models/kokoro/`（约 115 MB：模型、8 个音色、美音 / 英音词典），之后离线可用；
//! 推理用随应用分发的 ONNX Runtime（`onnx_runtime.rs`），会话加载一次后常驻，空闲一阵卸载。
//!
//! 合成结果是 24 kHz 单声道 16 位 WAV。没有逐词时间。

pub mod g2p;
mod model;

use crate::error::{AppError, AppResult};
use crate::model_download::ModelFile;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub use model::{unload_if_idle, IDLE_UNLOAD};

/// 模型与音色：Hugging Face 固定版本，先试国内镜像
macro_rules! hf {
    ($($part:literal),+) => {
        &[
            concat!("https://hf-mirror.com/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/", $($part),+),
            concat!("https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/", $($part),+),
        ]
    };
}

/// 模型（int8）
const MODEL: ModelFile = ModelFile {
    name: "kokoro/model_quantized.onnx",
    bytes: 92_361_116,
    sha256: "fbae9257e1e05ffc727e951ef9b9c98418e6d79f1c9b6b13bd59f5c9028a1478",
    urls: hf!("onnx/model_quantized.onnx"),
};

macro_rules! voice_file {
    ($id:literal, $sha:literal) => {
        ModelFile {
            name: concat!("kokoro/voices/", $id, ".bin"),
            bytes: 522_240,
            sha256: $sha,
            urls: hf!("voices/", $id, ".bin"),
        }
    };
}

macro_rules! dict_file {
    ($name:literal, $bytes:literal, $sha:literal) => {
        ModelFile {
            name: concat!("kokoro/misaki/", $name, ".json"),
            bytes: $bytes,
            sha256: $sha,
            // misaki 词典：GitHub 固定提交，先试 jsDelivr
            urls: &[
                concat!("https://cdn.jsdelivr.net/gh/hexgrad/misaki@e820629b96334db28227df37f280e4836d46fadb/misaki/data/", $name, ".json"),
                concat!("https://fastly.jsdelivr.net/gh/hexgrad/misaki@e820629b96334db28227df37f280e4836d46fadb/misaki/data/", $name, ".json"),
                concat!(
                    "https://raw.githubusercontent.com/hexgrad/misaki/e820629b96334db28227df37f280e4836d46fadb/misaki/data/",
                    $name,
                    ".json"
                ),
            ],
        }
    };
}

/// 一个音色
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalVoice {
    pub id: &'static str,
    /// 界面上的名字
    pub name: &'static str,
    /// us 美音 / gb 英音
    pub accent: &'static str,
    /// female / male
    pub gender: &'static str,
    #[serde(skip)]
    file: ModelFile,
}

/// 读音规则（g2p）的版本：改了英文转音素的规则或词典就加一，参与朗读缓存键
pub const G2P_VERSION: u32 = 2;

pub const DEFAULT_VOICE: &str = "af_heart";

pub const VOICES: [LocalVoice; 8] = [
    LocalVoice {
        id: "af_heart",
        name: "Heart",
        accent: "us",
        gender: "female",
        file: voice_file!(
            "af_heart",
            "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b"
        ),
    },
    LocalVoice {
        id: "af_bella",
        name: "Bella",
        accent: "us",
        gender: "female",
        file: voice_file!(
            "af_bella",
            "f69d836209b78eb8c66e75e3cda491e26ea838a3674257e9d4e5703cbaf55c8b"
        ),
    },
    LocalVoice {
        id: "am_michael",
        name: "Michael",
        accent: "us",
        gender: "male",
        file: voice_file!(
            "am_michael",
            "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1"
        ),
    },
    LocalVoice {
        id: "am_fenrir",
        name: "Fenrir",
        accent: "us",
        gender: "male",
        file: voice_file!(
            "am_fenrir",
            "c27989f741f7ee34d273a39d8a595cc0837d35f5ced9a29b7cc162614616df43"
        ),
    },
    LocalVoice {
        id: "bf_emma",
        name: "Emma",
        accent: "gb",
        gender: "female",
        file: voice_file!(
            "bf_emma",
            "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73"
        ),
    },
    LocalVoice {
        id: "bf_isabella",
        name: "Isabella",
        accent: "gb",
        gender: "female",
        file: voice_file!(
            "bf_isabella",
            "3754352c4aaa46d17f27654ab7518d65b62ad6163a0f55a5f4330c2da2c4e94f"
        ),
    },
    LocalVoice {
        id: "bm_george",
        name: "George",
        accent: "gb",
        gender: "male",
        file: voice_file!(
            "bm_george",
            "c4b235a4c1f2cd3b939fed08b899ce9385638b763f7b73a59616c4fc9bd6c9bc"
        ),
    },
    LocalVoice {
        id: "bm_fable",
        name: "Fable",
        accent: "gb",
        gender: "male",
        file: voice_file!(
            "bm_fable",
            "f889083196807b4adb15e9204252165f503b8d33d3982e681c52443c49d798f1"
        ),
    },
];

/// 美音 / 英音词典（gold 优先，silver 兜底）
const DICTS: [ModelFile; 4] = [
    dict_file!(
        "us_gold",
        3_000_469,
        "dc414872a49a28ae6c141463d502fd945f3b2fde040484fdc47d00cc4612686f"
    ),
    dict_file!(
        "us_silver",
        3_099_517,
        "de8f67be911bb6c659187b4a65fd966b6a30e56350e0f790d763210b053ac475"
    ),
    dict_file!(
        "gb_gold",
        2_838_552,
        "29e62f4b60261c88f7f3c2c7811ca3825978948090b72d2b27d565b729282f71"
    ),
    dict_file!(
        "gb_silver",
        3_663_898,
        "48131e2d92ccc41655f4543e87e0f938e71463eb5a54be7f0693bb712ebb6bce"
    ),
];

fn files() -> impl Iterator<Item = &'static ModelFile> {
    std::iter::once(&MODEL)
        .chain(VOICES.iter().map(|v| &v.file))
        .chain(DICTS.iter())
}

/// 全部文件一共多大
pub fn total_bytes() -> u64 {
    files().map(|f| f.bytes).sum()
}

/// 全部文件都在（大小对）
pub fn ready(data_dir: &Path) -> bool {
    files().all(|f| f.ready(data_dir))
}

pub fn voice(id: &str) -> Option<&'static LocalVoice> {
    VOICES.iter().find(|v| v.id == id)
}

/// 没有的就下载（依次下，进度按字节算 0–1）
pub async fn ensure(
    data_dir: &Path,
    mut on_progress: impl FnMut(f64),
    cancelled: impl Fn() -> bool,
) -> AppResult<()> {
    let total = total_bytes() as f64;
    let mut done = 0.0;
    for file in files() {
        let size = file.bytes as f64;
        if !file.ready(data_dir) {
            let base = done;
            crate::model_download::ensure(
                data_dir,
                file,
                "本机朗读声音",
                |p| on_progress((base + p * size) / total),
                &cancelled,
            )
            .await?;
        }
        done += size;
        on_progress(done / total);
    }
    Ok(())
}

/// 删掉全部文件（设置里「删除」）；会话与词典同时卸载
pub fn delete(data_dir: &Path) -> AppResult<()> {
    model::unload();
    for file in files() {
        file.delete(data_dir)?;
    }
    let _ = std::fs::remove_dir_all(crate::model_download::models_dir(data_dir).join("kokoro"));
    Ok(())
}

fn path_of(data_dir: &Path, file: &ModelFile) -> PathBuf {
    file.path(data_dir)
}

/// 合成一段英文：返回 WAV 字节。`speed` 1.0 正常、0.8 慢速；`gain` 音量倍数。
/// 会算一阵（一句约 1–2 秒），调用方放进 `spawn_blocking`。
pub fn synthesize(
    data_dir: &Path,
    text: &str,
    voice_id: &str,
    speed: f32,
    gain: f32,
) -> AppResult<Vec<u8>> {
    if !ready(data_dir) {
        return Err(AppError::NotFound("本机朗读声音还没有下载".to_string()));
    }
    let voice = voice(voice_id).unwrap_or(&VOICES[0]);
    let british = voice.accent == "gb";
    let dicts = if british {
        [&DICTS[2], &DICTS[3]]
    } else {
        [&DICTS[0], &DICTS[1]]
    };
    let samples = model::synthesize(
        &path_of(data_dir, &MODEL),
        &path_of(data_dir, &voice.file),
        [&path_of(data_dir, dicts[0]), &path_of(data_dir, dicts[1])],
        british,
        text,
        speed,
    )?;
    Ok(wav(&samples, gain))
}

/// 24 kHz 单声道 16 位 WAV
fn wav(samples: &[f32], gain: f32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 单声道
    out.extend_from_slice(&model::SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(model::SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s * gain).clamp(-1.0, 1.0);
        out.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_unique_and_sized() {
        let names: std::collections::HashSet<_> = files().map(|f| f.name).collect();
        assert_eq!(names.len(), 1 + VOICES.len() + DICTS.len());
        assert!(files().all(|f| f.sha256.len() == 64 && !f.urls.is_empty()));
        // 约 115 MB
        assert!((100_000_000..130_000_000).contains(&total_bytes()));
        assert_eq!(voice(DEFAULT_VOICE).map(|v| v.accent), Some("us"));
    }

    #[test]
    fn wav_header_and_clipping() {
        let w = wav(&[0.0, 2.0, -2.0], 1.0);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([w[46], w[47]]), 32767);
        assert_eq!(i16::from_le_bytes([w[48], w[49]]), -32767);
    }

    #[test]
    fn not_downloaded_is_not_found() {
        let dir = std::env::temp_dir().join(format!("pindu-local-tts-{}", uuid::Uuid::new_v4()));
        assert!(!ready(&dir));
        assert!(matches!(
            synthesize(&dir, "hi", DEFAULT_VOICE, 1.0, 1.0),
            Err(AppError::NotFound(_))
        ));
    }

    /// 真实合成（需要先下载模型）：`PINDU_LOCAL_TTS_DIR=<数据目录> cargo test local_tts::tests::real_ -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_synthesize_a_sentence() {
        let dir =
            PathBuf::from(std::env::var("PINDU_LOCAL_TTS_DIR").expect("需要 PINDU_LOCAL_TTS_DIR"));
        crate::onnx_runtime::ensure().expect("ONNX Runtime");
        for voice in ["af_heart", "bm_george"] {
            let started = std::time::Instant::now();
            let w = synthesize(
                &dir,
                "Could you tell me where the customs office is? I need to declare 2 items.",
                voice,
                1.0,
                1.0,
            )
            .unwrap();
            let seconds = (w.len() - 44) as f64 / 2.0 / model::SAMPLE_RATE as f64;
            println!("{voice}: 音频 {seconds:.2}s，生成 {:?}", started.elapsed());
            assert!(seconds > 2.0 && seconds < 15.0);
            let loud = w[44..]
                .chunks(2)
                .filter(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs() > 1000)
                .count();
            assert!(loud > 1000, "几乎是静音");
            std::fs::write(
                std::env::temp_dir().join(format!("pindu-local-tts-{voice}.wav")),
                &w,
            )
            .unwrap();
        }
    }

    /// 真实下载全部文件（约 115 MB，走镜像 → 官方）：`cargo test local_tts::tests::real_download -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn real_download_everything() {
        let dir = std::env::temp_dir().join(format!("pindu-local-tts-dl-{}", uuid::Uuid::new_v4()));
        let started = std::time::Instant::now();
        let mut last = 0u64;
        ensure(
            &dir,
            |p| {
                let pct = (p * 10.0) as u64;
                if pct > last {
                    last = pct;
                    println!("{}% {:?}", pct * 10, started.elapsed());
                }
            },
            || false,
        )
        .await
        .unwrap();
        assert!(ready(&dir));
        println!("下载完成 {:?}", started.elapsed());
        delete(&dir).unwrap();
        assert!(!ready(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
