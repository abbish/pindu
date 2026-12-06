//! 试卷（模拟考试）命令：新建、出卷方向、大纲、复制已有题组、改题、删除。
//! 界面与 AI 老师（`mcp/tools/exams.rs`）调同一组。

use super::finish;
use crate::error::AppResult;
use crate::logger::Logger;
use crate::services::exam::{self, ExamService};
use crate::types::exam::{
    AddExamQuestionSetRequest, CreateExamRequest, ExamDetail, ExamSource, ExamSourcePage,
    ExamSummary, PrototypeInfo, SaveExamOutlineRequest, UpdateExamDirectionRequest,
    UpdateExamGroupRequest, UpdateExamInfoRequest, UpdateExamItemRequest, UpdateExamSectionRequest,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

fn service(app: &AppHandle) -> ExamService {
    ExamService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

/// 作答原型的说明与示例（大纲编辑、AI 老师拼大纲时看）
#[tauri::command]
pub async fn get_exam_prototypes(app: AppHandle) -> AppResult<Vec<PrototypeInfo>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam_prototypes", None);
    finish(&logger, "get_exam_prototypes", Ok(exam::prototypes()))
}

/// 照原卷录入的原卷：每页图片的本机地址与录入说明（核对、插图用，D91）
#[tauri::command]
pub async fn get_exam_source(app: AppHandle, exam_id: i64) -> AppResult<ExamSource> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam_source", Some(&format!("exam_id: {exam_id}")));
    let result = async {
        let exam = service(&app).get(exam_id).await?;
        let data_dir = crate::app_paths::dirs(&app).data;
        let server = app
            .try_state::<crate::media_server::ExamSourceServer>()
            .map(|s| s.inner().0.clone());
        let pages_dir = crate::services::exam_source::pages_dir(&data_dir, exam_id);
        let pages = match crate::services::exam_source::manifest(&data_dir, exam_id) {
            Ok(m) => m
                .pages
                .into_iter()
                .map(|p| ExamSourcePage {
                    url: server
                        .as_ref()
                        .and_then(|s| s.url(&pages_dir.join(&p.file))),
                    n: p.n,
                    origin: p.origin,
                    origin_page: p.origin_page,
                })
                .collect(),
            // AI 出的卷、或原卷文件已经没了：没有页面
            Err(_) => Vec::new(),
        };
        Ok(ExamSource {
            exam_id,
            pages,
            note: exam.source_note,
        })
    }
    .await;
    finish(&logger, "get_exam_source", result)
}

/// 试卷库：全部试卷（最近改过的在前）
#[tauri::command]
pub async fn get_exams(app: AppHandle) -> AppResult<Vec<ExamSummary>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exams", None);
    let result = service(&app).list().await;
    finish(&logger, "get_exams", result)
}

/// 试卷详情：出卷方向、模型的理解、部分 → 题组 → 题目（含答案）
#[tauri::command]
pub async fn get_exam(app: AppHandle, exam_id: i64) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request("get_exam", Some(&format!("exam_id: {exam_id}")));
    let result = service(&app).get(exam_id).await;
    finish(&logger, "get_exam", result)
}

/// 新建试卷（草稿）；`copyFromExamId` 照那份试卷的结构
#[tauri::command]
pub async fn create_exam(app: AppHandle, request: CreateExamRequest) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "create_exam",
        Some(&format!(
            "style: {:?}, skills: {:?}, copy_from: {:?}",
            request.direction.exam_style, request.direction.skills, request.copy_from_exam_id
        )),
    );
    let result = service(&app).create(&request).await;
    finish(&logger, "create_exam", result)
}

/// 改出卷方向
#[tauri::command]
pub async fn update_exam_direction(
    app: AppHandle,
    request: UpdateExamDirectionRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_exam_direction",
        Some(&format!("exam_id: {}", request.exam_id)),
    );
    let result = service(&app).update_direction(&request).await;
    finish(&logger, "update_exam_direction", result)
}

/// 改名称与说明
#[tauri::command]
pub async fn update_exam_info(
    app: AppHandle,
    request: UpdateExamInfoRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_exam_info",
        Some(&format!("exam_id: {}", request.exam_id)),
    );
    let result = service(&app).update_info(&request).await;
    finish(&logger, "update_exam_info", result)
}

/// 整体替换大纲（题目没受影响的题组保留题目）
#[tauri::command]
pub async fn save_exam_outline(
    app: AppHandle,
    request: SaveExamOutlineRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "save_exam_outline",
        Some(&format!(
            "exam_id: {}, sections: {}",
            request.exam_id,
            request.outline.sections.len()
        )),
    );
    // 规划 / 出题 / 录入在跑时它们也在写结构，这时不能手动改
    let result = match super::exam_ai::check_not_busy(&app, request.exam_id) {
        Ok(()) => service(&app).save_outline(&request).await,
        Err(e) => Err(e),
    };
    finish(&logger, "save_exam_outline", result)
}

/// 复制一套已有题组进试卷
#[tauri::command]
pub async fn add_exam_question_set(
    app: AppHandle,
    request: AddExamQuestionSetRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "add_exam_question_set",
        Some(&format!(
            "exam_id: {}, set_id: {}, section_id: {:?}",
            request.exam_id, request.set_id, request.section_id
        )),
    );
    let result = service(&app).add_question_set(&request).await;
    finish(&logger, "add_exam_question_set", result)
}

/// 改一道题
#[tauri::command]
pub async fn update_exam_item(
    app: AppHandle,
    request: UpdateExamItemRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_exam_item",
        Some(&format!("item_id: {}", request.item_id)),
    );
    let result = service(&app).update_item(&request).await;
    if let Ok(exam) = &result {
        rejudge_after_answer_change(&app, &logger, exam.summary.id).await;
    }
    finish(&logger, "update_exam_item", result)
}

/// 改了按意思判的填空的答案（D101）：交过的卷里这道题的分数清掉了，后台补评；补不了（没连 AI 等）只记一条，
/// 成绩报告里这道题会给出「重新评分」
async fn rejudge_after_answer_change(app: &AppHandle, logger: &Logger, exam_id: i64) {
    let attempts = crate::services::exam_attempt::ExamAttemptService::new(
        std::sync::Arc::new(app.state::<sqlx::SqlitePool>().inner().clone()),
        std::sync::Arc::new(logger.clone()),
    )
    .attempts_awaiting_judgment(exam_id)
    .await;
    let attempts = match attempts {
        Ok(a) => a,
        Err(e) => {
            logger.warn("EXAM", "改答案后没能找出要补评的作答", Some(&e.to_string()));
            return;
        }
    };
    for attempt_id in attempts {
        if let Err(e) = crate::services::exam_grading::start_job(app, attempt_id, true) {
            logger.warn(
                "EXAM",
                &format!("改答案后作答 {attempt_id} 没能开始补评"),
                Some(&e.to_string()),
            );
        }
    }
}

/// 照原卷录入：这几道题核对过了（清掉待核对，AI 给的答案记为确认过）
#[tauri::command]
pub async fn resolve_exam_items(app: AppHandle, item_ids: Vec<i64>) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "resolve_exam_items",
        Some(&format!("items: {}", item_ids.len())),
    );
    let result = service(&app).resolve_items(&item_ids).await;
    finish(&logger, "resolve_exam_items", result)
}

/// 改一个题组（不动题目）：题型名称、作答说明、每题分值；可以补听力原文、改插图
#[tauri::command]
pub async fn update_exam_group(
    app: AppHandle,
    request: UpdateExamGroupRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_exam_group",
        Some(&format!(
            "group_id: {}, script: {} chars",
            request.group_id,
            request.script.as_deref().map(str::len).unwrap_or(0)
        )),
    );
    let result = async {
        let svc = service(&app);
        super::exam_ai::check_not_busy(&app, svc.exam_of_group(request.group_id).await?)?;
        svc.update_group(&request).await
    }
    .await;
    finish(&logger, "update_exam_group", result)
}

/// 改一部分的标题、说明与限时（不动题组）
#[tauri::command]
pub async fn update_exam_section(
    app: AppHandle,
    request: UpdateExamSectionRequest,
) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_exam_section",
        Some(&format!("section_id: {}", request.section_id)),
    );
    let result = service(&app).update_section(&request).await;
    finish(&logger, "update_exam_section", result)
}

/// 删一组题
#[tauri::command]
pub async fn delete_exam_group(app: AppHandle, group_id: i64) -> AppResult<ExamDetail> {
    let logger = app.state::<Logger>();
    logger.api_request("delete_exam_group", Some(&format!("group_id: {group_id}")));
    let result = async {
        let svc = service(&app);
        super::exam_ai::check_not_busy(&app, svc.exam_of_group(group_id).await?)?;
        svc.delete_group(group_id).await
    }
    .await;
    finish(&logger, "delete_exam_group", result)
}

/// 删除试卷（连同作答记录）
#[tauri::command]
pub async fn delete_exam(app: AppHandle, exam_id: i64) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("delete_exam", Some(&format!("exam_id: {exam_id}")));
    let result = async {
        let attempts = crate::repositories::exam_repository::ExamRepository::new(Arc::new(
            app.state::<SqlitePool>().inner().clone(),
        ))
        .attempt_ids(exam_id)
        .await?;
        service(&app).delete(exam_id).await?;
        for id in attempts {
            crate::services::exam_grading::remove_attempt_files(&app, id);
        }
        crate::services::exam_source::remove_source_files(&app, exam_id);
        Ok(())
    }
    .await;
    finish(&logger, "delete_exam", result)
}
