//! 分析样卷（plan exam-library B7）：学习者上传一份试卷（PDF、扫描图片、照片、Word），
//! AI 读出它的结构（部分、题型、题量、时长、计分与作答方式），写进出卷方向的「样卷」，
//! 之后规划时以它为准、优先于模型自己对考试的了解。只分析结构，不导入原题。
//! 读文件复用素材阅读的工作目录与只读工具（`services/material_read.rs`）。

use crate::agent::config::TaskWorkspace;
use crate::agent::{exam_tasks, AgentPaths};
use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::exam::ExamService;
use crate::services::material_read::{
    is_pi_material, model_sees_images, prepare_workspace, write_skills,
};
use crate::services::prompt_profile::PromptProfileService;
use crate::types::common::Id;
use crate::types::exam::{ExamSampleAnalysis, Skill, UpdateExamDirectionRequest};
use serde::Deserialize;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 一次最多几个文件（几张照片拍一份卷子）
pub const MAX_FILES: usize = 12;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SampleSubmission {
    structure: String,
    #[serde(default)]
    exam_style: Option<String>,
    #[serde(default)]
    skills: Vec<String>,
}

/// 上传的文件：都要是能交给 AI 读的类型，Word 最多一份（取出的正文会互相覆盖）
pub fn check_files(files: &[String]) -> AppResult<Vec<PathBuf>> {
    if files.is_empty() {
        return Err(AppError::ValidationError("请先选择样卷文件".to_string()));
    }
    if files.len() > MAX_FILES {
        return Err(AppError::ValidationError(format!(
            "一次最多选 {MAX_FILES} 个文件"
        )));
    }
    let paths: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
    for p in &paths {
        if !is_pi_material(p) {
            return Err(AppError::ValidationError(format!(
                "不支持这种文件：{}（可以用 PDF、图片或 Word）",
                p.file_name().and_then(|n| n.to_str()).unwrap_or("")
            )));
        }
    }
    let docx = paths
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
        })
        .count();
    if docx > 1 {
        return Err(AppError::ValidationError(
            "Word 文件一次只能选一份".to_string(),
        ));
    }
    Ok(paths)
}

pub struct ExamAnalysisService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl ExamAnalysisService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    /// 读样卷、写进这份试卷的出卷方向（样卷；参照的考试还空着时一并补上）。
    /// 要考的技能不改：学习者可能只想练样卷里的一部分，界面按结果里的技能提示
    pub async fn analyze(
        &self,
        exam_id: Id,
        files: &[PathBuf],
        paths: &AgentPaths,
        cancelled: impl Fn() -> bool,
        on_stage: impl Fn(String),
    ) -> AppResult<ExamSampleAnalysis> {
        let exams = ExamService::new(self.pool.clone(), self.logger.clone());
        let exam = exams.get(exam_id).await?;
        let model = AgentSettingsService::new(self.pool.clone(), self.logger.clone())
            .model_for(AgentTaskKind::Exam, None)
            .await?;
        let profile = PromptProfileService::load(&self.pool).await?;
        let dir = paths
            .root
            .join("materials")
            .join(uuid::Uuid::new_v4().to_string());
        for f in files {
            prepare_workspace(&dir, f)?;
        }
        let images = model_sees_images(paths, &model).await;
        let workspace = TaskWorkspace {
            dir: dir.clone(),
            skills: write_skills(&paths.root)?,
            env: vec![
                (
                    "REDLARK_MATERIAL_DIR".to_string(),
                    dir.to_string_lossy().into_owned(),
                ),
                (
                    "REDLARK_MODEL_IMAGES".to_string(),
                    if images { "1" } else { "0" }.to_string(),
                ),
            ],
        };
        let names: Vec<String> = files
            .iter()
            .filter_map(|f| f.file_name().and_then(|n| n.to_str()).map(str::to_string))
            .collect();
        let message = format!(
            "样卷文件：{}\n请分析这份试卷的结构。{}",
            names.join("、"),
            if images {
                ""
            } else {
                "（当前模型不能看图片，只能读文字层；扫描件读不出来时如实说明。）"
            }
        );
        on_stage("正在读样卷".to_string());
        let result = exam_tasks::analyze_sample(
            paths,
            &model,
            &profile,
            &workspace,
            &message,
            &self.logger,
            cancelled,
            |_| {},
        )
        .await;
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            self.logger
                .warn("EXAM", "样卷的临时目录没删掉", Some(&e.to_string()));
        }
        let sub: SampleSubmission = serde_json::from_value(result?)
            .map_err(|e| AppError::ExternalServiceError(format!("样卷分析的格式不对：{e}")))?;
        let skills: Vec<Skill> = sub
            .skills
            .iter()
            .filter_map(|s| serde_json::from_value(serde_json::json!(s.trim().to_lowercase())).ok())
            .collect();
        let analysis = ExamSampleAnalysis {
            structure: sub.structure.trim().chars().take(8000).collect(),
            exam_style: sub
                .exam_style
                .map(|s| s.trim().chars().take(60).collect::<String>())
                .filter(|s| !s.is_empty()),
            skills,
        };
        let mut direction = exam.direction.clone();
        direction.sample = Some(analysis.structure.clone());
        if direction.exam_style.is_none() {
            direction.exam_style = analysis.exam_style.clone();
        }
        exams
            .update_direction(&UpdateExamDirectionRequest { exam_id, direction })
            .await?;
        self.logger.info(
            "EXAM",
            &format!("试卷 {exam_id} 分析了样卷（{} 个文件）", files.len()),
        );
        Ok(analysis)
    }
}

/// 文件名（日志、任务标题用）
pub fn file_label(files: &[PathBuf]) -> String {
    let first = files
        .first()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("样卷")
        .to_string();
    if files.len() > 1 {
        format!("{first} 等 {} 个文件", files.len())
    } else {
        first
    }
}
