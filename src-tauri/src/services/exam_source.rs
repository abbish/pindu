//! 照原卷录入的原卷文件（D91）：`<数据目录>/exams/sources/<试卷 id>/`。
//! - `source/`：上传的原文件（重录某一组时还要用）
//! - `pages/`：每页一张图 `p001.png`、`p002.jpg`……（页码跨文件连续，从 1 开始；PDF 由 sidecar 的 PDFium 渲染，
//!   有文字层的页另存 `p001.txt`），Word 只有文字 `document-<n>.txt`。读原卷的工具只能看这个目录，界面经本机媒体服务显示这些图
//! - `manifest.json`：每页来自哪个文件的第几页
//!
//! 作答录音在旁边的 `exams/attempts/`（`exam_grading.rs`）。

use crate::agent::AgentPaths;
use crate::error::{AppError, AppResult};
use crate::services::passage_import_files::docx_text;
use crate::types::common::Id;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::AppHandle;

/// 一份原卷最多几页（太多的一次录不完，也看不过来）
pub const MAX_PAGES: usize = 30;
/// 一次最多几个文件（几张照片拍一份卷子）
pub const MAX_FILES: usize = 30;
const IMAGE_TYPES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// 原卷的一页
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourcePage {
    /// 页码（从 1 开始，跨文件连续）
    pub n: u32,
    /// pages/ 下的图片文件名
    pub file: String,
    /// 来自哪个上传的文件（文件名）
    pub origin: String,
    /// PDF 的第几页；图片为空
    pub origin_page: Option<u32>,
    /// 有文字层（pages/ 下有同名 .txt）
    pub has_text: bool,
}

/// 原卷清单（manifest.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SourceManifest {
    pub pages: Vec<SourcePage>,
    /// Word 文件取出的文字（pages/ 下的文件名）：没有页面图
    pub texts: Vec<String>,
}

fn io(e: std::io::Error) -> AppError {
    AppError::InternalError(format!("保存原卷文件失败：{e}"))
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("原卷")
        .to_string()
}

/// 一份试卷的原卷目录
pub fn source_dir(data_dir: &Path, exam_id: Id) -> PathBuf {
    data_dir
        .join("exams")
        .join("sources")
        .join(exam_id.to_string())
}

/// 原卷每页图片所在的目录（读原卷的工具只能看这里）
pub fn pages_dir(data_dir: &Path, exam_id: Id) -> PathBuf {
    source_dir(data_dir, exam_id).join("pages")
}

/// 页面图的文件名（与 sidecar 的 `pageImageName` 一致）
pub fn page_file(n: u32, ext: &str) -> String {
    format!("p{n:03}.{ext}")
}

/// 上传的文件：PDF、图片或 Word，数量有上限
pub fn check_files(files: &[String]) -> AppResult<Vec<PathBuf>> {
    if files.is_empty() {
        return Err(AppError::ValidationError("请先选择原卷文件".to_string()));
    }
    if files.len() > MAX_FILES {
        return Err(AppError::ValidationError(format!(
            "一次最多选 {MAX_FILES} 个文件"
        )));
    }
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    for p in &paths {
        let ext = extension(p);
        if !(ext == "pdf" || ext == "docx" || IMAGE_TYPES.contains(&ext.as_str())) {
            return Err(AppError::ValidationError(format!(
                "不支持这种文件：{}（可以用 PDF、图片或 Word）",
                file_name(p)
            )));
        }
        if !p.is_file() {
            return Err(AppError::ValidationError(format!(
                "找不到文件：{}",
                file_name(p)
            )));
        }
    }
    Ok(paths)
}

/// 有没有只能看图才读得出来的文件（图片；PDF 也可能是扫描件，录入时一律要看页面）
pub fn needs_vision(files: &[PathBuf]) -> bool {
    files.iter().any(|f| extension(f) != "docx")
}

/// 用 sidecar 把 PDF 的每一页渲染成图片，返回页数
async fn render_pdf(paths: &AgentPaths, pdf: &Path, out: &Path, first: u32) -> AppResult<u32> {
    let output = tokio::time::timeout(
        Duration::from_secs(180),
        crate::process::command(&paths.program)
            .arg("--redlark-render-pages")
            .arg(pdf)
            .arg(out)
            .arg(first.to_string())
            .env("PI_OFFLINE", "1")
            .env("PI_TELEMETRY", "0")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| AppError::ExternalServiceError("PDF 的页面太多，处理超时".to_string()))?
    .map_err(|e| {
        AppError::ExternalServiceError(format!(
            "{}（{}）：{}",
            crate::agent::session::SPAWN_FAILURE,
            paths.program.display(),
            e
        ))
    })?;
    if !output.status.success() {
        return Err(AppError::ValidationError(format!(
            "PDF 打不开：{}",
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(200)
                .collect::<String>()
        )));
    }
    #[derive(Deserialize)]
    struct Rendered {
        pages: u32,
    }
    serde_json::from_slice::<Rendered>(&output.stdout)
        .map(|r| r.pages)
        .map_err(|e| AppError::ExternalServiceError(format!("PDF 页面没有渲染出来：{e}")))
}

/// 准备原卷：原文件复制进 `source/`，每页存成图片放进 `pages/`，写出清单。目录已有内容时先清空
pub async fn prepare(
    paths: &AgentPaths,
    data_dir: &Path,
    exam_id: Id,
    files: &[PathBuf],
) -> AppResult<SourceManifest> {
    let dir = source_dir(data_dir, exam_id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(io)?;
    }
    let (source, pages) = (dir.join("source"), dir.join("pages"));
    std::fs::create_dir_all(&source).map_err(io)?;
    std::fs::create_dir_all(&pages).map_err(io)?;
    let mut manifest = SourceManifest::default();
    for (i, f) in files.iter().enumerate() {
        let name = file_name(f);
        std::fs::copy(f, source.join(format!("{}-{name}", i + 1)))
            .map_err(|e| AppError::ValidationError(format!("无法读取文件 {name}：{e}")))?;
        let ext = extension(f);
        let next = manifest.pages.len() as u32 + 1;
        if IMAGE_TYPES.contains(&ext.as_str()) {
            let file = page_file(next, &ext);
            std::fs::copy(f, pages.join(&file)).map_err(io)?;
            manifest.pages.push(SourcePage {
                n: next,
                file,
                origin: name,
                origin_page: None,
                has_text: false,
            });
        } else if ext == "pdf" {
            let count = render_pdf(paths, f, &pages, next).await?;
            for k in 0..count {
                let n = next + k;
                let file = page_file(n, "png");
                manifest.pages.push(SourcePage {
                    n,
                    has_text: pages.join(page_file(n, "txt")).is_file(),
                    file,
                    origin: name.clone(),
                    origin_page: Some(k + 1),
                });
            }
        } else if ext == "docx" {
            let bytes = std::fs::read(f)
                .map_err(|e| AppError::ValidationError(format!("无法读取文件 {name}：{e}")))?;
            let text_file = format!("document-{}.txt", i + 1);
            std::fs::write(pages.join(&text_file), docx_text(&bytes)?).map_err(io)?;
            manifest.texts.push(text_file);
        }
        if manifest.pages.len() > MAX_PAGES {
            return Err(AppError::ValidationError(format!(
                "原卷最多 {MAX_PAGES} 页，这次选的文件超过了；可以分成几份试卷录入"
            )));
        }
    }
    if manifest.pages.is_empty() && manifest.texts.is_empty() {
        return Err(AppError::ValidationError(
            "原卷里没有能读的页面".to_string(),
        ));
    }
    write_json(&dir.join("manifest.json"), &manifest)?;
    Ok(manifest)
}

/// 读原卷清单（重录某一组、界面对照原卷时）
pub fn manifest(data_dir: &Path, exam_id: Id) -> AppResult<SourceManifest> {
    read_json(&source_dir(data_dir, exam_id).join("manifest.json"))
        .ok_or_else(|| AppError::NotFound("找不到这份试卷的原卷文件".to_string()))
}

/// 一页的文字层（没有为 None）
pub fn page_text(data_dir: &Path, exam_id: Id, n: u32) -> Option<String> {
    std::fs::read_to_string(pages_dir(data_dir, exam_id).join(page_file(n, "txt"))).ok()
}

/// 给模型看的页面清单
pub fn pages_text(manifest: &SourceManifest) -> String {
    let mut lines: Vec<String> = manifest
        .pages
        .iter()
        .map(|p| {
            let origin = match p.origin_page {
                Some(k) => format!("来自 {} 第 {k} 页", p.origin),
                None => format!("照片 / 图片 {}", p.origin),
            };
            let text = if p.has_text {
                format!("；文字层 {}", page_file(p.n, "txt"))
            } else {
                String::new()
            };
            format!("- {}：第 {} 页（{origin}{text}）", p.file, p.n)
        })
        .collect();
    for t in &manifest.texts {
        lines.push(format!("- {t}：Word 文件的文字（没有页面图）"));
    }
    lines.join("\n")
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> AppResult<()> {
    let text =
        serde_json::to_string_pretty(value).map_err(|e| AppError::InternalError(e.to_string()))?;
    std::fs::write(path, text).map_err(io)
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// 删掉一份试卷的原卷文件（删试卷时）；没有就算了，删不掉只占空间，记一条警告
pub fn remove_source_files(app: &AppHandle, exam_id: Id) {
    remove_dir(&source_dir(&crate::app_paths::dirs(app).data, exam_id));
}

/// 删掉全部试卷文件（原卷与作答录音，初始化数据、清空试卷表时）
pub fn remove_all_exam_files(app: &AppHandle) {
    remove_dir(&crate::app_paths::dirs(app).data.join("exams"));
}

/// 删掉全部作答录音（只清空作答记录时）
pub fn remove_all_attempt_files(app: &AppHandle) {
    remove_dir(
        &crate::app_paths::dirs(app)
            .data
            .join("exams")
            .join("attempts"),
    );
}

fn remove_dir(dir: &Path) {
    if let Err(e) = std::fs::remove_dir_all(dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(
                component = "EXAM",
                "试卷文件没删掉（{}）：{e}",
                dir.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_sit_beside_the_recordings() {
        let data = Path::new("data");
        assert_eq!(
            source_dir(data, 7),
            data.join("exams").join("sources").join("7")
        );
        assert_ne!(
            source_dir(data, 7).parent(),
            crate::services::exam_grading::attempt_dir(data, 7).parent()
        );
    }

    #[test]
    fn page_list_says_where_each_page_comes_from() {
        let manifest = SourceManifest {
            pages: vec![
                SourcePage {
                    n: 1,
                    file: page_file(1, "png"),
                    origin: "unit3.pdf".into(),
                    origin_page: Some(1),
                    has_text: true,
                },
                SourcePage {
                    n: 2,
                    file: page_file(2, "jpg"),
                    origin: "IMG_01.jpg".into(),
                    origin_page: None,
                    has_text: false,
                },
            ],
            texts: vec!["document-3.txt".into()],
        };
        let text = pages_text(&manifest);
        assert!(text.contains("- p001.png：第 1 页（来自 unit3.pdf 第 1 页；文字层 p001.txt）"));
        assert!(text.contains("- p002.jpg：第 2 页（照片 / 图片 IMG_01.jpg）"));
        assert!(text.contains("document-3.txt：Word 文件的文字"));
    }

    #[test]
    fn only_papers_and_photos_are_accepted() {
        let dir = std::env::temp_dir().join(format!("pindu-src-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("a.JPG");
        let bad = dir.join("a.mp3");
        std::fs::write(&ok, b"x").unwrap();
        std::fs::write(&bad, b"x").unwrap();
        assert!(check_files(&[ok.to_string_lossy().into()]).is_ok());
        let err = check_files(&[bad.to_string_lossy().into()]).unwrap_err();
        assert!(err.to_string().contains("不支持这种文件"), "{err}");
        assert!(check_files(&[]).is_err());
        assert!(needs_vision(&[ok]));
        assert!(!needs_vision(&[dir.join("a.docx")]));
        std::fs::remove_dir_all(&dir).ok();
    }
}
