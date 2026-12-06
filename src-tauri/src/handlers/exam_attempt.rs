//! 模拟考试命令：拿试卷、开始 / 接着考、保存作答、交卷、成绩；计划里的模拟考试。

use super::finish;
use crate::error::AppResult;
use crate::logger::Logger;
use crate::services::exam_attempt::ExamAttemptService;
use crate::services::plan_exams::PlanExamService;
use crate::types::exam::{
    AddExamToPlanRequest, ExamAttempt, ExamAttemptBrief, ExamPaper, PlanExamTask,
    SaveExamResponsesRequest,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

fn attempts(app: &AppHandle) -> ExamAttemptService {
    ExamAttemptService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

fn plan_exams(app: &AppHandle) -> PlanExamService {
    PlanExamService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

/// 作答页的试卷（不含答案）
#[tauri::command]
pub async fn get_exam_paper(app: AppHandle, exam_id: i64) -> AppResult<ExamPaper> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam_paper", Some(&format!("exam_id: {exam_id}")));
    let result = attempts(&app).paper(exam_id).await;
    finish(&logger, "get_exam_paper", result)
}

/// 开始考试（有没交卷的就接着考）；`planId`：计划里的这场模拟考试
#[tauri::command]
pub async fn start_exam_attempt(
    app: AppHandle,
    exam_id: i64,
    plan_id: Option<i64>,
) -> AppResult<ExamAttempt> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_exam_attempt",
        Some(&format!("exam_id: {exam_id}, plan_id: {plan_id:?}")),
    );
    let result = attempts(&app).start(exam_id, plan_id).await;
    finish(&logger, "start_exam_attempt", result)
}

/// 保存作答与各部分用时（定时与切题时）
#[tauri::command]
pub async fn save_exam_responses(
    app: AppHandle,
    request: SaveExamResponsesRequest,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "save_exam_responses",
        Some(&format!(
            "attempt_id: {}, responses: {}",
            request.attempt_id,
            request.responses.len()
        )),
    );
    let result = attempts(&app).save(&request).await;
    finish(&logger, "save_exam_responses", result)
}

/// 交卷：客观题当场判分；有写作 / 口语时提交评分任务（结果里 status 为 submitted，评完是 graded）
#[tauri::command]
pub async fn submit_exam_attempt(app: AppHandle, attempt_id: i64) -> AppResult<ExamAttempt> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "submit_exam_attempt",
        Some(&format!("attempt_id: {attempt_id}")),
    );
    let result = async {
        // 只有这一次真的交上卷的才开评分（同时点两次交卷时，后一次直接拿结果）
        let (attempt, newly) = attempts(&app).submit_once(attempt_id).await?;
        if newly && attempt.brief.status == "submitted" {
            // 交卷已经生效：评分开不起来也不能让交卷报错（前端会以为没交上），出成绩并写明原因，可以重新评分
            if let Err(e) = crate::services::exam_grading::start_job(&app, attempt_id, false) {
                logger.warn(
                    "EXAM",
                    &format!("作答 {attempt_id} 交卷后没能开始评分"),
                    Some(&e.to_string()),
                );
                attempts(&app)
                    .recompute(
                        attempt_id,
                        true,
                        Some(&format!("没能开始评分：{}", e.user_message())),
                    )
                    .await?;
                return attempts(&app).get(attempt_id).await;
            }
        }
        Ok(attempt)
    }
    .await;
    finish(&logger, "submit_exam_attempt", result)
}

/// 重新评分：评分失败或想再评一次时，把书面 / 口头作答重新交给评分任务
#[tauri::command]
pub async fn regrade_exam_attempt(app: AppHandle, attempt_id: i64) -> AppResult<String> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "regrade_exam_attempt",
        Some(&format!("attempt_id: {attempt_id}")),
    );
    let result = async {
        attempts(&app).ensure_submitted(attempt_id).await?;
        super::ensure_ai(&app, crate::services::agent_settings::AgentTaskKind::Exam).await?;
        crate::services::exam_grading::start_job(&app, attempt_id, false)
    }
    .await;
    finish(&logger, "regrade_exam_attempt", result)
}

/// 一次作答（交卷后带标准答案、得分与评语）
#[tauri::command]
pub async fn get_exam_attempt(app: AppHandle, attempt_id: i64) -> AppResult<ExamAttempt> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_exam_attempt",
        Some(&format!("attempt_id: {attempt_id}")),
    );
    let result = attempts(&app).get(attempt_id).await;
    finish(&logger, "get_exam_attempt", result)
}

/// 一份试卷的全部作答（最早的在前，交卷的带各部分成绩）
#[tauri::command]
pub async fn get_exam_attempts(app: AppHandle, exam_id: i64) -> AppResult<Vec<ExamAttemptBrief>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam_attempts", Some(&format!("exam_id: {exam_id}")));
    let result = attempts(&app).list(exam_id).await;
    finish(&logger, "get_exam_attempts", result)
}

/// 放弃一次没交卷的作答
#[tauri::command]
pub async fn discard_exam_attempt(app: AppHandle, attempt_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "discard_exam_attempt",
        Some(&format!("attempt_id: {attempt_id}")),
    );
    let result = async {
        attempts(&app).discard(attempt_id).await?;
        crate::services::exam_grading::remove_attempt_files(&app, attempt_id);
        Ok(())
    }
    .await;
    finish(&logger, "discard_exam_attempt", result)
}

/// 删除一次作答（含成绩与录音）
#[tauri::command]
pub async fn delete_exam_attempt(app: AppHandle, attempt_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "delete_exam_attempt",
        Some(&format!("attempt_id: {attempt_id}")),
    );
    let result = async {
        attempts(&app).delete(attempt_id).await?;
        crate::services::exam_grading::remove_attempt_files(&app, attempt_id);
        Ok(())
    }
    .await;
    finish(&logger, "delete_exam_attempt", result)
}

// ==================== 计划里的模拟考试 ====================

/// 计划里的模拟考试
#[tauri::command]
pub async fn get_plan_exams(app: AppHandle, plan_id: i64) -> AppResult<Vec<PlanExamTask>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_plan_exams", Some(&format!("plan_id: {plan_id}")));
    let result = plan_exams(&app).of_plan(plan_id).await;
    finish(&logger, "get_plan_exams", result)
}

/// 一份试卷在哪些计划里
#[tauri::command]
pub async fn get_exam_plans(app: AppHandle, exam_id: i64) -> AppResult<Vec<PlanExamTask>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam_plans", Some(&format!("exam_id: {exam_id}")));
    let result = plan_exams(&app).of_exam(exam_id).await;
    finish(&logger, "get_exam_plans", result)
}

/// 今天该考的模拟考试（含过了日期还没考的）
#[tauri::command]
pub async fn get_today_exam_tasks(app: AppHandle) -> AppResult<Vec<PlanExamTask>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_today_exam_tasks", None);
    let result = plan_exams(&app).today().await;
    finish(&logger, "get_today_exam_tasks", result)
}

/// 把试卷排进计划的某一天（已在计划里的改日期）
#[tauri::command]
pub async fn add_exam_to_plan(
    app: AppHandle,
    request: AddExamToPlanRequest,
) -> AppResult<Vec<PlanExamTask>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "add_exam_to_plan",
        Some(&format!(
            "plan_id: {}, exam_id: {}, date: {}",
            request.plan_id, request.exam_id, request.scheduled_date
        )),
    );
    let result = plan_exams(&app).add(&request).await;
    finish(&logger, "add_exam_to_plan", result)
}

/// 从计划里去掉这份试卷
#[tauri::command]
pub async fn remove_exam_from_plan(
    app: AppHandle,
    plan_id: i64,
    exam_id: i64,
) -> AppResult<Vec<PlanExamTask>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "remove_exam_from_plan",
        Some(&format!("plan_id: {plan_id}, exam_id: {exam_id}")),
    );
    let result = plan_exams(&app).remove(plan_id, exam_id).await;
    finish(&logger, "remove_exam_from_plan", result)
}
