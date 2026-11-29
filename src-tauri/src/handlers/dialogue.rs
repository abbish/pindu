//! 对话练习命令（D92）。AI 老师的话、步骤、提问都以 pi 的原始事件经 `dialogue-event` 推送
//! （按 dialogueId 区分，带递增序号 seq；与 AI 老师对话的 `tutor-event` 同一格式）。

use crate::agent::chat::Emit;
use crate::error::AppResult;
use crate::handlers::{agent_paths, finish};
use crate::logger::Logger;
use crate::services::dialogue::{DialogueEnv, DialogueHub, DialogueService};
use crate::types::dialogue::{
    DialogueOpened, DialoguePreparation, DialogueSendRequest, DialogueSession, DialogueUiAnswer,
    StartDialogueRequest,
};
use serde_json::json;
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

fn service(app: &AppHandle) -> DialogueService {
    DialogueService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

fn hub(app: &AppHandle) -> DialogueHub {
    app.state::<DialogueHub>().inner().clone()
}

fn emitter(app: &AppHandle) -> Emit {
    let app = app.clone();
    Arc::new(move |id, seq, event| {
        let _ = app.emit(
            "dialogue-event",
            json!({ "dialogueId": id, "seq": seq, "event": event }),
        );
    })
}

/// 开始前的准备：素材名、候选词与学习情况、默认挑的词、最近的练习
#[tauri::command]
pub async fn get_dialogue_preparation(
    app: AppHandle,
    kind: String,
    ref_id: i64,
) -> AppResult<DialoguePreparation> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_dialogue_preparation",
        Some(&format!("kind: {kind}, ref_id: {ref_id}")),
    );
    let result = service(&app).prepare(&kind, ref_id).await;
    finish(&logger, "get_dialogue_preparation", result)
}

/// 开始一次对话练习：返回练习记录（目标词等）；AI 老师的开场经事件推送
#[tauri::command]
pub async fn start_dialogue(
    app: AppHandle,
    request: StartDialogueRequest,
) -> AppResult<DialogueSession> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "start_dialogue",
        Some(&format!(
            "kind: {}, ref_id: {}, words: {}, mode: {:?}",
            request.kind,
            request.ref_id,
            request.words.len(),
            request.mode
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let hub = hub(&app);
        let mcp = crate::mcp::dialogue_endpoint(&app).await?;
        let env = DialogueEnv {
            paths: &paths,
            hub: &hub,
            mcp: &mcp,
            emit: emitter(&app),
        };
        service(&app).start(&env, &request).await
    }
    .await;
    finish(&logger, "start_dialogue", result)
}

/// 打开一次练习：记录 + 对话消息 + 正在进行的现状（界面丢掉序号不大于 seq 的事件）
#[tauri::command]
pub async fn open_dialogue(app: AppHandle, dialogue_id: String) -> AppResult<DialogueOpened> {
    let logger = app.state::<Logger>();
    logger.api_request("open_dialogue", Some(&dialogue_id));
    let result = async {
        let paths = agent_paths(&app)?;
        let hub = hub(&app);
        let mcp = crate::mcp::dialogue_endpoint(&app).await?;
        let env = DialogueEnv {
            paths: &paths,
            hub: &hub,
            mcp: &mcp,
            emit: emitter(&app),
        };
        service(&app).open(&env, &dialogue_id).await
    }
    .await;
    finish(&logger, "open_dialogue", result)
}

/// 学生说一句：返回更新后的练习记录（这句用到的目标词已记下）；AI 老师的回答经事件推送
#[tauri::command]
pub async fn send_dialogue_message(
    app: AppHandle,
    request: DialogueSendRequest,
) -> AppResult<DialogueSession> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "send_dialogue_message",
        Some(&format!(
            "dialogue_id: {}, message: {} 字, action: {:?}",
            request.dialogue_id,
            request.message.chars().count(),
            request.action
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let hub = hub(&app);
        let mcp = crate::mcp::dialogue_endpoint(&app).await?;
        let env = DialogueEnv {
            paths: &paths,
            hub: &hub,
            mcp: &mcp,
            emit: emitter(&app),
        };
        service(&app).send(&env, &request).await
    }
    .await;
    finish(&logger, "send_dialogue_message", result)
}

/// 记一段有效时长（毫秒，每次最多 5 分钟）：计入学习时长
#[tauri::command]
pub async fn add_dialogue_time(
    app: AppHandle,
    dialogue_id: String,
    active_ms: i64,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "add_dialogue_time",
        Some(&format!(
            "dialogue_id: {dialogue_id}, active_ms: {active_ms}"
        )),
    );
    let result = service(&app).add_time(&dialogue_id, active_ms).await;
    finish(&logger, "add_dialogue_time", result)
}

/// 停止 AI 老师正在说的话，返回被清掉的排队消息
#[tauri::command]
pub async fn stop_dialogue(app: AppHandle, dialogue_id: String) -> AppResult<Vec<String>> {
    let logger = app.state::<Logger>();
    logger.api_request("stop_dialogue", Some(&dialogue_id));
    let result = service(&app).abort(&hub(&app), &dialogue_id).await;
    finish(&logger, "stop_dialogue", result)
}

/// 学生结束通话：停下 AI 老师，练习标为已结束（没有小结），返回练习记录
#[tauri::command]
pub async fn end_dialogue(app: AppHandle, dialogue_id: String) -> AppResult<DialogueSession> {
    let logger = app.state::<Logger>();
    logger.api_request("end_dialogue", Some(&dialogue_id));
    let result = service(&app).end(&hub(&app), &dialogue_id).await;
    finish(&logger, "end_dialogue", result)
}

/// 离开练习页面：关掉这次练习的 AI 进程（AI 正在回答时不打断，留给闲置回收）
#[tauri::command]
pub async fn close_dialogue(app: AppHandle, dialogue_id: String) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request("close_dialogue", Some(&dialogue_id));
    let result = service(&app).close(&hub(&app), &dialogue_id).await;
    finish(&logger, "close_dialogue", result)
}

/// 一份素材的对话练习记录（学生说过话的，新的在前）
#[tauri::command]
pub async fn get_dialogues(
    app: AppHandle,
    kind: String,
    ref_id: i64,
) -> AppResult<Vec<DialogueSession>> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "get_dialogues",
        Some(&format!("kind: {kind}, ref_id: {ref_id}")),
    );
    let result = service(&app).history(&kind, ref_id).await;
    finish(&logger, "get_dialogues", result)
}

/// 回答 AI 老师的提问（请学生读一句）
#[tauri::command]
pub async fn answer_dialogue_question(app: AppHandle, answer: DialogueUiAnswer) -> AppResult<()> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "answer_dialogue_question",
        Some(&format!("dialogue_id: {}", answer.dialogue_id)),
    );
    let result = service(&app).answer(&hub(&app), &answer).await;
    finish(&logger, "answer_dialogue_question", result)
}
