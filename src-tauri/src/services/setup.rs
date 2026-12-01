//! 首次使用设置向导：汇总「能不能正常用」的现状，读写向导记录（`app_settings` 的 `setup.guide`）。
//! 一键连接 AI 服务在 `setup_ai.rs`。

use crate::app_paths::AppDirs;
use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::ai_model_repository::AIModelRepository;
use crate::repositories::settings_repository::SettingsRepository;
use crate::services::tts::TTSService;
use crate::types::setup::{
    AiSetupState, LocalModelsState, SetupRecord, SetupStatus, UpdateSetupRecordRequest,
};
use sqlx::SqlitePool;
use std::sync::Arc;

const RECORD_KEY: &str = "setup.guide";
/// 学习者档案的键（services/prompt_profile.rs）：有这一行 = 设过
const PROFILE_KEY: &str = "prompt.profile";

pub struct SetupService {
    pool: Arc<SqlitePool>,
    logger: Arc<Logger>,
}

impl SetupService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self { pool, logger }
    }

    pub async fn status(&self, dirs: &AppDirs) -> AppResult<SetupStatus> {
        let ai = self.ai_state().await?;
        let tts = TTSService::new(
            self.pool.clone(),
            self.logger.clone(),
            dirs.cache.join("tts"),
        );
        let cloud = tts.get_config().await?.configured;
        let local = crate::local_tts::ready(&dirs.data);
        // 按实际会用的声音来源判断：指定了一种就看那一种，自动时有一种就能朗读
        let speech_ready = match tts.preferences().await.engine.as_str() {
            "local" => local,
            "volcengine" => cloud,
            _ => cloud || local,
        };
        let local_models = LocalModelsState {
            supported: crate::onnx_runtime::available(),
            dictation: crate::dictation::ready(&dirs.data),
            pronunciation: crate::pronunciation::model::ready(&dirs.data),
        };
        let learner_set = SettingsRepository::get(&self.pool, PROFILE_KEY)
            .await?
            .is_some();
        Ok(SetupStatus {
            ai,
            speech_ready,
            local_models,
            learner_set,
            record: self.record().await?,
        })
    }

    async fn ai_state(&self) -> AppResult<AiSetupState> {
        let model = AIModelRepository::new(self.pool.clone(), self.logger.clone())
            .find_default_model_config()
            .await?;
        Ok(match model {
            Some(m) if m.provider.has_api_key() => AiSetupState {
                ready: true,
                provider_name: Some(m.provider.display_name),
                model_name: Some(m.display_name),
            },
            _ => AiSetupState {
                ready: false,
                provider_name: None,
                model_name: None,
            },
        })
    }

    pub async fn record(&self) -> AppResult<SetupRecord> {
        Ok(
            match SettingsRepository::get(&self.pool, RECORD_KEY).await? {
                Some(raw) => serde_json::from_str(&raw).unwrap_or_else(|e| {
                    self.logger.warn(
                        "SETUP",
                        "设置向导的记录读不出来，按没有记录处理",
                        Some(&e.to_string()),
                    );
                    SetupRecord::default()
                }),
                None => SetupRecord::default(),
            },
        )
    }

    pub async fn update_record(&self, request: UpdateSetupRecordRequest) -> AppResult<SetupRecord> {
        let record = apply_update(self.record().await?, request, &crate::time::now_utc());
        let raw =
            serde_json::to_string(&record).map_err(|e| AppError::InternalError(e.to_string()))?;
        let mut conn = self.pool.acquire().await?;
        SettingsRepository::set(&mut conn, RECORD_KEY, Some(&raw)).await?;
        Ok(record)
    }
}

/// 跳过的步骤只留看得懂的键：字母、数字、短横线，去重保序，最多 20 个
fn clean_steps(steps: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in steps {
        let s = s.trim().to_string();
        let valid = !s.is_empty()
            && s.len() <= 32
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if valid && !out.contains(&s) && out.len() < 20 {
            out.push(s);
        }
    }
    out
}

fn apply_update(
    mut record: SetupRecord,
    request: UpdateSetupRecordRequest,
    now: &str,
) -> SetupRecord {
    let stamp = |on: bool| on.then(|| now.to_string());
    if let Some(on) = request.completed {
        record.completed_at = stamp(on);
    }
    if let Some(on) = request.dismissed {
        record.dismissed_at = stamp(on);
    }
    if let Some(steps) = request.skipped {
        record.skipped = clean_steps(steps);
    }
    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{memory_pool, test_logger};

    #[test]
    fn update_sets_and_clears_only_what_was_sent() {
        let now = "2026-11-30T12:00:00.000Z";
        let r = apply_update(
            SetupRecord::default(),
            UpdateSetupRecordRequest {
                completed: Some(true),
                skipped: Some(vec![
                    "speech".into(),
                    "speech".into(),
                    " ai ".into(),
                    "坏键".into(),
                ]),
                ..Default::default()
            },
            now,
        );
        assert_eq!(r.completed_at.as_deref(), Some(now));
        assert_eq!(r.dismissed_at, None);
        assert_eq!(r.skipped, vec!["speech", "ai"]);

        let r = apply_update(
            r,
            UpdateSetupRecordRequest {
                completed: Some(false),
                dismissed: Some(true),
                ..Default::default()
            },
            now,
        );
        assert_eq!(r.completed_at, None);
        assert_eq!(r.dismissed_at.as_deref(), Some(now));
        assert_eq!(r.skipped, vec!["speech", "ai"]);
    }

    #[tokio::test]
    async fn fresh_install_has_no_record_and_ai_is_not_ready() {
        let service = SetupService::new(memory_pool().await, test_logger());
        assert_eq!(service.record().await.unwrap(), SetupRecord::default());
        // 种子提供商只有占位密钥：不算就绪
        assert!(!service.ai_state().await.unwrap().ready);

        let saved = service
            .update_record(UpdateSetupRecordRequest {
                completed: Some(true),
                ..Default::default()
            })
            .await
            .unwrap();
        assert!(saved.completed_at.is_some());
        assert_eq!(service.record().await.unwrap(), saved);
    }
}
