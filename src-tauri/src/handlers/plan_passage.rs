//! 学习计划里的短文：计划的短文任务、修改练习内容与短文、今日短文任务、可选短文、只朗读任务的完成

use super::finish;
use crate::error::AppResult;
use crate::logger::Logger;
use crate::services::plan_passages::PlanPassageService;
use crate::types::passage::{
    PlanPassage, PlanPassageCandidate, PlanPassageCandidatesRequest, SetPlanPassagesRequest,
    TodayPassageTask,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

fn service(app: &AppHandle) -> PlanPassageService {
    PlanPassageService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

/// 计划里的短文任务（按顺序，含状态与完成作答）
#[tauri::command]
pub async fn get_plan_passages(app: AppHandle, plan_id: i64) -> AppResult<Vec<PlanPassage>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_plan_passages", Some(&format!("plan_id: {}", plan_id)));
    let result = service(&app).get_plan_passages(plan_id).await;
    finish(&logger, "get_plan_passages", result)
}

/// 修改计划的练习内容、短文（完整顺序）与间隔天数
#[tauri::command]
pub async fn set_plan_passages(app: AppHandle, request: SetPlanPassagesRequest) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("set_plan_passages", Some(&format!("{:?}", request)));
    let result = service(&app).set_plan_passages(&request).await;
    if result.is_ok() {
        if let Err(e) = start_awaiting_question_sets(&app, request.plan_id).await {
            logger.warn(
                "API",
                "练习安排存好了，没能开始自动出题",
                Some(&e.to_string()),
            );
        }
    }
    finish(&logger, "set_plan_passages", result)
}

/// 今天的短文任务（到期没完成的 + 今天完成的）
#[tauri::command]
pub async fn get_today_passage_tasks(app: AppHandle) -> AppResult<Vec<TodayPassageTask>> {
    let logger = app.state::<Logger>();
    logger.api_request("get_today_passage_tasks", None);
    let result = service(&app).today_tasks().await;
    finish(&logger, "get_today_passage_tasks", result)
}

/// 可加进计划的短文（按与计划单词 / 所选词汇本的相关度排序，含题组）
#[tauri::command]
pub async fn get_plan_passage_candidates(
    app: AppHandle,
    request: PlanPassageCandidatesRequest,
) -> AppResult<Vec<PlanPassageCandidate>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_plan_passage_candidates",
        Some(&format!("{:?}", request)),
    );
    let result = service(&app).candidates(&request).await;
    finish(&logger, "get_plan_passage_candidates", result)
}

/// 只朗读的短文任务（没有题组）：读完了
#[tauri::command]
pub async fn complete_plan_passage_reading(
    app: AppHandle,
    plan_id: i64,
    passage_id: i64,
    read_ms: Option<i64>,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "complete_plan_passage_reading",
        Some(&format!(
            "plan_id: {}, passage_id: {}, read_ms: {:?}",
            plan_id, passage_id, read_ms
        )),
    );
    let result = service(&app)
        .complete_reading(plan_id, passage_id, read_ms.unwrap_or(0))
        .await;
    finish(&logger, "complete_plan_passage_reading", result)
}

/// 新建 / 调整计划时可选的全部素材（D69）：词汇本（带词汇理解题组）+ 短文与场景片段
#[tauri::command]
pub async fn get_plan_material_candidates(
    app: AppHandle,
    request: PlanPassageCandidatesRequest,
) -> AppResult<crate::types::passage::PlanMaterialCandidates> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_plan_material_candidates",
        Some(&format!("{:?}", request)),
    );
    let result = service(&app).material_candidates(&request).await;
    finish(&logger, "get_plan_material_candidates", result)
}

/// 预览：所选素材里的词按顺序排出的单词日程（不用 AI）
#[tauri::command]
pub async fn preview_plan_materials(
    app: AppHandle,
    request: crate::services::plan_materials::PlanMaterialsPreviewRequest,
) -> AppResult<crate::types::study::StudyPlanAIResult> {
    let logger = app.state::<Logger>();
    logger.api_request("preview_plan_materials", Some(&format!("{:?}", request)));
    let result = materials(&app).preview(&request).await;
    finish(&logger, "preview_plan_materials", result)
}

/// 从素材新建计划（D69）：收词、排日程、建计划与短文任务；短文里还没有单词卡的词在后台补
#[tauri::command]
pub async fn create_plan_from_materials(
    app: AppHandle,
    request: crate::services::plan_materials::CreatePlanFromMaterialsRequest,
) -> AppResult<i64> {
    create_plan_from_materials_with(app, request, true).await
}

/// 同 `create_plan_from_materials`；`ai_name` 为 false 时不在后台另起名字（AI 老师建计划时已经按对话起好了名字）
pub(crate) async fn create_plan_from_materials_with(
    app: AppHandle,
    request: crate::services::plan_materials::CreatePlanFromMaterialsRequest,
    ai_name: bool,
) -> AppResult<i64> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "create_plan_from_materials",
        Some(&format!(
            "name: {}, words: {:?}, passages: {}",
            request.name,
            request.word_sources,
            request.passages.len()
        )),
    );
    let auto_name = request.name.clone();
    let result = async {
        let created = materials(&app).create(request).await?;
        crate::services::study_plan::StudyPlanService::new(
            Arc::new(app.state::<SqlitePool>().inner().clone()),
            Arc::new(logger.inner().clone()),
        )
        .refresh_wordbook_counts()
        .await;
        for passage_id in created.passages_missing_cards {
            // 补单词卡失败不影响计划：之后打开短文还会再补
            if let Err(e) = super::start_word_cards(app.clone(), passage_id).await {
                logger.warn(
                    "API",
                    &format!("计划建好了，没能开始补短文 {passage_id} 的单词卡"),
                    Some(&e.to_string()),
                );
            }
        }
        // 起名字和说明（D78）：新建页不再填，建好后由 AI 起；失败时沿用按素材起的名字
        if ai_name {
            if let Err(e) = start_plan_naming(&app, created.plan_id, auto_name).await {
                logger.warn("API", "计划建好了，没能开始起名字", Some(&e.to_string()));
            }
        }
        // 缺题的练习：后台自动出题（D71），出题失败不影响计划
        if let Err(e) = start_awaiting_question_sets(&app, created.plan_id).await {
            logger.warn("API", "计划建好了，没能开始自动出题", Some(&e.to_string()));
        }
        Ok(created.plan_id)
    }
    .await;
    finish(&logger, "create_plan_from_materials", result)
}

fn materials(app: &AppHandle) -> crate::services::plan_materials::PlanMaterialService {
    crate::services::plan_materials::PlanMaterialService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

/// 计划里在等题的练习：按默认题量在后台出题，出好自动挂上（D71）。同一篇同一种方式已经在出的不重复出；
/// 返回新开始出题的个数。建计划、改练习安排之后调用，也可以从界面重试
/// 往已有计划里加单词拼读的词（D77）：词汇本、短文、场景片段都行，与新建计划同一套收词规则
#[tauri::command]
pub async fn add_plan_word_sources(
    app: AppHandle,
    request: crate::services::plan_materials::AddPlanWordSourcesRequest,
) -> AppResult<crate::services::plan_pace::PlanPaceResult> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "add_plan_word_sources",
        Some(&format!(
            "plan_id: {}, sources: {:?}",
            request.plan_id, request.sources
        )),
    );
    let result = async {
        let (paced, missing_cards) = materials(&app)
            .add_sources(request.plan_id, &request.sources)
            .await?;
        crate::services::study_plan::StudyPlanService::new(
            Arc::new(app.state::<SqlitePool>().inner().clone()),
            Arc::new(logger.inner().clone()),
        )
        .refresh_wordbook_counts()
        .await;
        for passage_id in missing_cards {
            // 补单词卡失败不影响加词：之后打开短文还会再补
            if let Err(e) = super::start_word_cards(app.clone(), passage_id).await {
                logger.warn(
                    "API",
                    &format!("没能开始补短文 {passage_id} 的单词卡"),
                    Some(&e.to_string()),
                );
            }
        }
        Ok(paced)
    }
    .await;
    super::finish(&logger, "add_plan_word_sources", result)
}

/// 「准备学习计划」里的一步：AI 给计划起名字、写说明（D78）
async fn start_plan_naming(app: &AppHandle, plan_id: i64, auto_name: String) -> AppResult<()> {
    use crate::jobs::{JobLink, JobModule, JobSpec, Jobs, Lane};
    let paths = super::agent_paths(app)?;
    let service = crate::services::plan_naming::PlanNamingService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    );
    let id = app.state::<Jobs>().spawn(
        JobSpec {
            kind: "plan_naming",
            module: Some(JobModule::Plans),
            title: "起名字和说明".to_string(),
            lane: Lane::Agent,
            detached: true,
            link: Some(JobLink::new(
                "plan-detail",
                serde_json::json!({ "planId": plan_id }),
            )),
        },
        move |_ctx| async move {
            let name = service.name_plan(plan_id, &auto_name, &paths).await?;
            Ok(serde_json::json!({ "name": name }))
        },
    );
    super::join_plan_preparation(app, plan_id, &id).await;
    Ok(())
}

pub(crate) async fn start_awaiting_question_sets(
    app: &AppHandle,
    plan_id: i64,
) -> AppResult<usize> {
    use crate::repositories::passage_repository::PassageRepository;
    use crate::repositories::plan_passage_repository::PlanPassageRepository;
    let pool = Arc::new(app.state::<SqlitePool>().inner().clone());
    let awaiting = PlanPassageRepository::new(pool.clone())
        .awaiting(plan_id)
        .await?;
    if awaiting.is_empty() {
        return Ok(0);
    }
    let running: Vec<(i64, String)> = app
        .state::<crate::jobs::Jobs>()
        .list()
        .into_iter()
        .filter(|j| j.kind == "question_set" && j.status.is_active())
        .filter_map(|j| {
            let params = j.link?.params;
            Some((
                params.get("passageId")?.as_i64()?,
                params.get("mode")?.as_str()?.to_string(),
            ))
        })
        .collect();
    let difficulty = crate::services::material_settings::load(&pool)
        .await?
        .question_difficulty;
    let passages = PassageRepository::new(pool.clone());
    let mut started = 0;
    for (passage_id, mode) in awaiting {
        if running.iter().any(|(p, m)| *p == passage_id && *m == mode) {
            continue;
        }
        let Some(passage) = passages.find(passage_id).await? else {
            continue;
        };
        // 词汇本的练习载体：词汇数按词汇本里的词算
        let vocab_count = match passage.word_book_id {
            Some(book_id) => {
                crate::repositories::wordbook_repository::WordBookRepository::new(
                    pool.clone(),
                    Arc::new(app.state::<Logger>().inner().clone()),
                )
                .count_words(book_id)
                .await? as usize
            }
            None => passage.target_words.len(),
        };
        let spec = crate::services::passage_rules::default_spec(
            &mode,
            &passage.level,
            &difficulty,
            vocab_count,
        );
        // 一篇出题没能开始不影响其余的（之后可以从计划详情重新出题）
        match super::start_question_set_generation(
            app.clone(),
            crate::types::passage::GenerateQuestionSetRequest {
                passage_id,
                mode: Some(mode),
                name: None,
                spec,
            },
        )
        .await
        {
            Ok(id) => {
                // 出题属于「准备学习计划」（D76）
                super::join_plan_preparation(app, plan_id, &id).await;
                started += 1;
            }
            Err(e) => app.state::<Logger>().warn(
                "JOB",
                &format!("没能给计划 {plan_id} 的短文 {passage_id} 开始出题"),
                Some(&e.to_string()),
            ),
        }
    }
    Ok(started)
}

/// 重新给计划里在等题的练习出题（出题失败后从界面重试，D71）；返回开始出题的个数
#[tauri::command]
pub async fn start_plan_question_sets(app: AppHandle, plan_id: i64) -> AppResult<usize> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_plan_question_sets",
        Some(&format!("plan_id: {plan_id}")),
    );
    let result = async {
        super::ensure_ai(
            &app,
            crate::services::agent_settings::AgentTaskKind::Passage,
        )
        .await?;
        start_awaiting_question_sets(&app, plan_id).await
    }
    .await;
    finish(&logger, "start_plan_question_sets", result)
}
