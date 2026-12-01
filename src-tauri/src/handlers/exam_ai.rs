//! 试卷的 AI 命令：规划结构、出题、分析样卷（后台任务）；口语录音的保存与回放。

use super::{agent_paths, finish};
use crate::error::{AppError, AppResult};
use crate::jobs::{JobLink, JobModule, JobSpec, Jobs, Lane};
use crate::logger::Logger;
use crate::services::agent_settings::{AgentSettingsService, AgentTaskKind};
use crate::services::exam::ExamService;
use crate::services::exam_analysis::{check_files, file_label, ExamAnalysisService};
use crate::services::exam_generation::ExamGenerationService;
use crate::services::exam_source;
use crate::services::exam_transcription::{self, ExamTranscriptionService, TranscribeInput};
use crate::types::exam::{
    ExamOrigin, SaveExamRecordingRequest, StartExamAnalysisRequest, StartExamGenerationRequest,
    StartExamPlanningRequest, StartExamTranscriptionRequest,
};
use serde_json::json;
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

fn pool(app: &AppHandle) -> Arc<SqlitePool> {
    Arc::new(app.state::<SqlitePool>().inner().clone())
}

fn logger(app: &AppHandle) -> Arc<Logger> {
    Arc::new(app.state::<Logger>().inner().clone())
}

/// 同一份试卷已有在跑的规划 / 出题 / 样卷分析时不再提交（结构会被两边同时改）
pub(crate) fn check_not_busy(app: &AppHandle, exam_id: i64) -> AppResult<()> {
    let busy = app.state::<Jobs>().list().into_iter().any(|j| {
        matches!(
            j.kind.as_str(),
            "exam_plan" | "exam_generate" | "exam_analyze" | "exam_transcribe"
        ) && matches!(
            j.status,
            crate::jobs::JobStatus::Queued | crate::jobs::JobStatus::Running
        ) && j
            .link
            .as_ref()
            .and_then(|l| l.params.get("examId"))
            .and_then(|v| v.as_i64())
            == Some(exam_id)
    });
    if busy {
        return Err(AppError::ValidationError(
            "这份试卷正在规划、出题或录入，等它完成或停止后再试".to_string(),
        ));
    }
    Ok(())
}

fn exam_link(exam_id: i64) -> JobLink {
    JobLink::new("exam-detail", json!({ "examId": exam_id }))
}

/// AI 规划结构（后台任务）：写出「它的理解」与大纲，整体替换这份试卷的结构；
/// 带 `feedback` 时在上一版规划的基础上按意见改。job.result 为 `{ examId }`
#[tauri::command]
pub async fn start_exam_planning(
    app: AppHandle,
    request: StartExamPlanningRequest,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "start_exam_planning",
        Some(&format!(
            "exam_id: {}, feedback: {} chars",
            request.exam_id,
            request.feedback.as_deref().map(str::len).unwrap_or(0)
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let exams = ExamService::new(pool(&app), logger(&app));
        let exam = exams.get(request.exam_id).await?;
        ExamService::ensure_generated(&exam)?;
        exams.ensure_can_replan(request.exam_id).await?;
        check_not_busy(&app, request.exam_id)?;
        super::ensure_ai(&app, AgentTaskKind::Exam).await?;
        let spec = JobSpec {
            kind: "exam_plan",
            module: Some(JobModule::Exams),
            title: format!("规划试卷 · {}", exam.summary.title),
            lane: Lane::Agent,
            detached: true,
            link: Some(exam_link(request.exam_id)),
        };
        let svc = ExamGenerationService::new(pool(&app), logger(&app));
        let id = app.state::<Jobs>().spawn(spec, move |ctx| async move {
            ctx.stage("正在规划试卷结构");
            let exam = svc
                .plan(request.exam_id, request.feedback.as_deref(), &paths, || {
                    ctx.is_cancelled()
                })
                .await?;
            Ok(json!({ "examId": exam.summary.id, "sections": exam.summary.section_count }))
        });
        Ok(id)
    }
    .await;
    finish(&log, "start_exam_planning", result)
}

/// 出题（后台任务）：先写缺的材料（存进短文库），再逐组出题；`groupIds` 为空出全部还没出好的组
#[tauri::command]
pub async fn start_exam_generation(
    app: AppHandle,
    request: StartExamGenerationRequest,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "start_exam_generation",
        Some(&format!(
            "exam_id: {}, groups: {:?}",
            request.exam_id, request.group_ids
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let exams = ExamService::new(pool(&app), logger(&app));
        let exam = exams.get(request.exam_id).await?;
        ExamService::ensure_generated(&exam)?;
        exams.ensure_can_regenerate(&request.group_ids).await?;
        super::ensure_ai(&app, AgentTaskKind::Exam).await?;
        if exam.sections.is_empty() {
            return Err(AppError::ValidationError(
                "这份试卷还没有结构，先规划或排好部分与题组".to_string(),
            ));
        }
        check_not_busy(&app, request.exam_id)?;
        let spec = JobSpec {
            kind: "exam_generate",
            module: Some(JobModule::Exams),
            title: format!("出题 · {}", exam.summary.title),
            lane: Lane::Agent,
            detached: true,
            link: Some(exam_link(request.exam_id)),
        };
        let svc = ExamGenerationService::new(pool(&app), logger(&app));
        let id = app.state::<Jobs>().spawn(spec, move |ctx| async move {
            svc.generate(
                request.exam_id,
                &request.group_ids,
                &paths,
                || ctx.is_cancelled(),
                |done, total, stage| {
                    ctx.progress(done, total);
                    ctx.stage(stage);
                },
            )
            .await
        });
        Ok(id)
    }
    .await;
    finish(&log, "start_exam_generation", result)
}

/// 分析样卷（后台任务）：读出结构写进出卷方向；job.result 是分析结果（结构、像哪种考试、技能）
#[tauri::command]
pub async fn start_exam_analysis(
    app: AppHandle,
    request: StartExamAnalysisRequest,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "start_exam_analysis",
        Some(&format!(
            "exam_id: {}, files: {}",
            request.exam_id,
            request.files.len()
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let files = check_files(&request.files)?;
        let exams = ExamService::new(pool(&app), logger(&app));
        let exam = exams.get(request.exam_id).await?;
        ExamService::ensure_generated(&exam)?;
        // 读样卷之后要重新规划：考过的试卷先拒绝，不白跑一趟 AI
        exams.ensure_can_replan(request.exam_id).await?;
        check_not_busy(&app, request.exam_id)?;
        super::ensure_ai(&app, AgentTaskKind::Exam).await?;
        let spec = JobSpec {
            kind: "exam_analyze",
            module: Some(JobModule::Exams),
            title: format!("分析样卷 · {}", file_label(&files)),
            lane: Lane::Agent,
            detached: true,
            link: Some(exam_link(request.exam_id)),
        };
        let svc = ExamAnalysisService::new(pool(&app), logger(&app));
        let exam_id = request.exam_id;
        let id = app.state::<Jobs>().spawn(spec, move |ctx| async move {
            let analysis = svc
                .analyze(
                    exam_id,
                    &files,
                    &paths,
                    || ctx.is_cancelled(),
                    |stage| ctx.stage(stage),
                )
                .await?;
            Ok(serde_json::to_value(analysis).unwrap_or_default())
        });
        Ok(id)
    }
    .await;
    finish(&log, "start_exam_analysis", result)
}

/// 照原卷录入（后台任务 exam_transcribe，D91）：没有 examId 时新建一份录入的试卷，把原卷原样录进来；
/// 有 examId + groupIds 时重录这几组。返回任务编号；新建的试卷编号在任务的 link 与 result 里
#[tauri::command]
pub async fn start_exam_transcription(
    app: AppHandle,
    request: StartExamTranscriptionRequest,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "start_exam_transcription",
        Some(&format!(
            "exam_id: {:?}, files: {}, groups: {:?}, note: {} chars",
            request.exam_id,
            request.files.len(),
            request.group_ids,
            request
                .note
                .as_deref()
                .or(request.group_note.as_deref())
                .map(str::len)
                .unwrap_or(0)
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let data_dir = crate::app_paths::dirs(&app).data;
        let model = AgentSettingsService::new(pool(&app), logger(&app))
            .model_for(AgentTaskKind::Exam, None)
            .await?;
        let note_too_long = [&request.note, &request.group_note].iter().any(|n| {
            n.as_deref()
                .is_some_and(|n| n.trim().chars().count() > exam_transcription::NOTE_MAX)
        });
        if note_too_long {
            return Err(AppError::ValidationError(format!(
                "说明最多 {} 个字",
                exam_transcription::NOTE_MAX
            )));
        }
        let svc = ExamTranscriptionService::new(pool(&app), logger(&app));
        let (exam_id, title, files) = match request.exam_id {
            None => {
                let files = exam_source::check_files(&request.files)?;
                if exam_source::needs_vision(&files) {
                    ensure_sees_images(&paths, &model).await?;
                }
                let exam = svc.create(request.title.as_deref()).await?;
                (
                    exam.summary.id,
                    format!("录入试卷 · {}", file_label(&files)),
                    files,
                )
            }
            Some(exam_id) => {
                let exams = ExamService::new(pool(&app), logger(&app));
                let exam = exams.get(exam_id).await?;
                if exam.summary.origin != ExamOrigin::Transcribed {
                    return Err(AppError::ValidationError(
                        "这份试卷不是照原卷录入的".to_string(),
                    ));
                }
                if request.group_ids.is_empty() {
                    return Err(AppError::ValidationError("请选择要重录的题组".to_string()));
                }
                exams.ensure_can_regenerate(&request.group_ids).await?;
                check_not_busy(&app, exam_id)?;
                if exam.source_pages.unwrap_or(0) > 0 {
                    ensure_sees_images(&paths, &model).await?;
                }
                (
                    exam_id,
                    format!("重录 · {}", exam.summary.title),
                    Vec::new(),
                )
            }
        };
        let spec = JobSpec {
            kind: "exam_transcribe",
            module: Some(JobModule::Exams),
            title,
            lane: Lane::Agent,
            detached: true,
            link: Some(exam_link(exam_id)),
        };
        let input = TranscribeInput {
            title_given: request
                .title
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty()),
            note: request
                .note
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string),
            files,
        };
        let id = app.state::<Jobs>().spawn(spec, move |ctx| async move {
            let progress = |done: u64, total: u64, stage: String| {
                ctx.progress(done, total);
                ctx.stage(stage);
            };
            if request.exam_id.is_some() {
                svc.retranscribe(
                    exam_id,
                    &request.group_ids,
                    request.group_note.as_deref(),
                    &paths,
                    &data_dir,
                    || ctx.is_cancelled(),
                    progress,
                )
                .await
            } else {
                let result = svc
                    .transcribe(
                        exam_id,
                        &input,
                        &paths,
                        &data_dir,
                        || ctx.is_cancelled(),
                        progress,
                    )
                    .await;
                if result.is_err() {
                    svc.discard_if_empty(exam_id, &data_dir).await;
                }
                result
            }
        });
        Ok(id)
    }
    .await;
    finish(&log, "start_exam_transcription", result)
}

/// 照原卷录入要看原卷页面：模型不能看图时在开始前就拒绝
async fn ensure_sees_images(
    paths: &crate::agent::AgentPaths,
    model: &crate::types::AIModelConfig,
) -> AppResult<()> {
    if !crate::services::material_read::model_sees_images(paths, model).await {
        return Err(AppError::ValidationError(format!(
            "现在用的模型「{}」不能看图片，照原卷录入要看原卷的页面。请在「设置 → AI 任务」给「试卷」换一个能看图片的模型（模型列表里带图片图标的）",
            model.display_name
        )));
    }
    Ok(())
}

/// 保存一道口头作答的录音（16kHz 单声道 16 位 PCM 的 base64），返回文件名
#[tauri::command]
pub async fn save_exam_recording(
    app: AppHandle,
    request: SaveExamRecordingRequest,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "save_exam_recording",
        Some(&format!(
            "attempt_id: {}, item_id: {}, audio: {} chars",
            request.attempt_id,
            request.item_id,
            request.audio.len()
        )),
    );
    let result = crate::services::exam_grading::save_recording(
        &app,
        request.attempt_id,
        request.item_id,
        &request.audio,
    )
    .await;
    finish(&log, "save_exam_recording", result)
}

/// 读一道题的录音（回看时播放），返回 WAV 的 base64
#[tauri::command]
pub async fn get_exam_recording(
    app: AppHandle,
    attempt_id: i64,
    item_id: i64,
) -> AppResult<String> {
    let log = app.state::<Logger>();
    log.api_request(
        "get_exam_recording",
        Some(&format!("attempt_id: {attempt_id}, item_id: {item_id}")),
    );
    let result = crate::services::exam_grading::recording_base64(&app, attempt_id, item_id);
    finish(&log, "get_exam_recording", result)
}
