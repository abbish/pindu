//! 照原卷录入的原卷文件（D91）：`<数据目录>/exams/sources/<试卷 id>/`（原文件在 `source/`，每页的图在 `pages/`）。
//! 作答录音在旁边的 `exams/attempts/`（`exam_grading.rs`）。

use crate::types::common::Id;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// 一份试卷的原卷目录
pub fn source_dir(data_dir: &Path, exam_id: Id) -> PathBuf {
    data_dir
        .join("exams")
        .join("sources")
        .join(exam_id.to_string())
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
}
