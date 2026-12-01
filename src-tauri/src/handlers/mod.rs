//! Tauri 命令处理器模块
//!
//! 按功能域拆分的命令处理器集合

use crate::agent::AgentPaths;
use crate::error::AppResult;
use crate::logger::Logger;
use tauri::AppHandle;

/// 命令出口日志：记录成功 / 失败（失败带用户可读的原因），原样返回结果
pub(crate) fn finish<T>(logger: &Logger, cmd: &str, result: AppResult<T>) -> AppResult<T> {
    logger.api_response(
        cmd,
        result.is_ok(),
        result.as_ref().err().map(|e| e.to_string()).as_deref(),
    );
    result
}

/// 提交要用 AI 的后台任务前确认已经连了 AI 服务（没连时当场返回 `AiNotConfigured`，界面弹出连接引导）
pub(crate) async fn ensure_ai(
    app: &AppHandle,
    task: crate::services::agent_settings::AgentTaskKind,
) -> AppResult<()> {
    use std::sync::Arc;
    use tauri::Manager;
    crate::services::agent_settings::AgentSettingsService::new(
        Arc::new(app.state::<sqlx::SqlitePool>().inner().clone()),
        Arc::new(app.state::<Logger>().inner().clone()),
    )
    .ensure_ready(task)
    .await
}

/// agent sidecar 的程序与工作目录（在应用数据目录下）
pub(crate) fn agent_paths(app: &AppHandle) -> AppResult<AgentPaths> {
    AgentPaths::resolve(&crate::app_paths::dirs(app).data)
}

// 功能域模块
pub mod agent_settings;
pub mod ai_model;
pub mod analysis;
pub mod calendar;
// 只在开发构建里注册（前端不调用，见 CLAUDE.md §4.2）
#[cfg(debug_assertions)]
pub mod diagnostics;
pub mod dialogue;
pub mod dictation;
pub mod exam;
pub mod exam_ai;
pub mod exam_attempt;
pub mod jobs;
pub mod lan;
pub mod material;
pub mod passage;
pub mod passage_import;
pub mod plan_passage;
pub mod practice;
pub mod prompt_profile;
pub mod pronunciation;
pub mod setup;
pub mod statistics;
pub mod study_plan;
pub mod system;
pub mod tts;
pub mod tutor;
pub mod updater;
pub mod video;
pub mod word;
pub mod word_analysis;
pub mod word_explanation;
pub mod wordbook;

// 重新导出所有命令,保持向后兼容
pub use agent_settings::*;
pub use ai_model::*;
pub use analysis::*;
pub use calendar::*;
#[cfg(debug_assertions)]
pub use diagnostics::*;
pub use dialogue::*;
pub use dictation::*;
pub use exam::*;
pub use exam_ai::*;
pub use exam_attempt::*;
pub use jobs::*;
pub use lan::*;
pub use material::*;
pub use passage::*;
pub use passage_import::*;
pub use plan_passage::*;
pub use practice::*;
pub use prompt_profile::*;
pub use pronunciation::*;
pub use setup::*;
pub use statistics::*;
pub use study_plan::*;
pub use system::*;
pub use tts::*;
pub use tutor::*;
pub use updater::*;
pub use video::*;
pub use word::*;
pub use word_analysis::*;
pub use word_explanation::*;
pub use wordbook::*;
