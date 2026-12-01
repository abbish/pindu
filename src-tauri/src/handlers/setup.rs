//! 首次使用设置向导的命令（业务在 services/setup.rs、services/setup_ai.rs）

use crate::agent::catalog;
use crate::error::AppResult;
use crate::handlers::{agent_paths, finish};
use crate::logger::Logger;
use crate::services::setup::SetupService;
use crate::services::setup_ai::SetupAiService;
use crate::services::tts::TTSService;
use crate::types::setup::{
    ConnectAiRequest, ConnectAiResult, ConnectSpeechRequest, SetupRecord, SetupStatus,
    UpdateSetupRecordRequest,
};
use sqlx::SqlitePool;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

fn setup_service(app: &AppHandle) -> SetupService {
    SetupService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
}

/// 能不能正常用的现状（向导、「完成设置」清单、功能入口的就地引导共用）
#[tauri::command]
pub async fn get_setup_status(app: AppHandle) -> AppResult<SetupStatus> {
    let logger = app.state::<Logger>();
    logger.api_request("get_setup_status", None);
    let result = setup_service(&app)
        .status(&crate::app_paths::dirs(&app))
        .await;
    finish(&logger, "get_setup_status", result)
}

/// 记下向导走完 / 不再提示 / 跳过了哪些步骤
#[tauri::command]
pub async fn update_setup_record(
    app: AppHandle,
    request: UpdateSetupRecordRequest,
) -> AppResult<SetupRecord> {
    let logger = app.state::<Logger>();
    logger.api_request(
        "update_setup_record",
        Some(&format!(
            "completed: {:?}, dismissed: {:?}, skipped: {:?}",
            request.completed, request.dismissed, request.skipped
        )),
    );
    let result = setup_service(&app).update_record(request).await;
    finish(&logger, "update_setup_record", result)
}

/// 连接一家推荐的国内 AI 服务商（存密钥、挑模型、测试、设为默认）；失败按原因返回下一步
#[tauri::command]
pub async fn connect_ai_service(
    app: AppHandle,
    request: ConnectAiRequest,
) -> AppResult<ConnectAiResult> {
    let logger = app.state::<Logger>();
    // 不记密钥
    logger.api_request(
        "connect_ai_service",
        Some(&format!(
            "preset: {}, key_length: {}",
            request.preset,
            request.api_key.trim().len()
        )),
    );
    let result = async {
        let paths = agent_paths(&app)?;
        let catalog = catalog::load_catalog(&paths).await?;
        SetupAiService::new(
            Arc::new(app.state::<SqlitePool>().inner().clone()),
            Arc::new(logger.inner().clone()),
        )
        .connect(&request.preset, &request.api_key, &paths, &catalog)
        .await
    }
    .await;
    finish(&logger, "connect_ai_service", result)
}

/// 连接豆包语音（API Key）：保存并真实合成一个词；没通过时恢复原来的密钥并返回原因
#[tauri::command]
pub async fn connect_speech_service(
    app: AppHandle,
    request: ConnectSpeechRequest,
) -> AppResult<()> {
    let logger = app.state::<Logger>();
    // 不记密钥
    logger.api_request(
        "connect_speech_service",
        Some(&format!("key_length: {}", request.api_key.trim().len())),
    );
    let result = TTSService::new(
        Arc::new(app.state::<SqlitePool>().inner().clone()),
        Arc::new(logger.inner().clone()),
        crate::app_paths::dirs(&app).cache.join("tts"),
    )
    .connect_api_key(&request.api_key)
    .await;
    finish(&logger, "connect_speech_service", result)
}
