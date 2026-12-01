//! 设置向导的「连接 AI 服务」：选一家推荐的国内服务商 + 贴密钥，一步完成
//! 存密钥 → 读这个账户能用的模型 → 按规则挑一个（`provider_presets::pick_model`）→ 真实问一句 → 设为默认模型。
//!
//! 先用内存里的配置读模型列表、真实测试，都通过了才保存密钥与模型并设为默认；失败时按原因返回下一步（`provider_errors`），不抛错、什么都不写。

use crate::agent::catalog::{provider_models, CatalogProvider};
use crate::agent::AgentPaths;
use crate::error::{AppError, AppResult};
use crate::logger::Logger;
use crate::repositories::ai_model_repository::AIModelRepository;
use crate::services::ai_model::AIModelService;
use crate::services::provider_errors::{classify, user_message};
use crate::services::provider_presets::{self, ProviderPreset};
use crate::types::ai_model::{
    mask_api_key, AIModelConfig, AIModelQuery, AIModelUpdate, AIProvider, AIProviderUpdate,
    ModelGenerationSettings, NewAIModel, NewAIProvider,
};
use crate::types::common::Id;
use crate::types::setup::{ConnectAiResult, ConnectFailure, ConnectedModel, FailureKind};
use sqlx::SqlitePool;
use std::collections::HashSet;
use std::sync::Arc;

pub struct SetupAiService {
    models: AIModelService,
    repository: AIModelRepository,
    logger: Arc<Logger>,
}

fn failed(
    preset: &ProviderPreset,
    provider_id: Option<Id>,
    kind: FailureKind,
    detail: String,
) -> ConnectAiResult {
    ConnectAiResult {
        ok: false,
        provider_id,
        model: None,
        greeting: None,
        failure: Some(ConnectFailure {
            kind,
            message: user_message(kind, preset.display_name),
            detail,
        }),
    }
}

impl SetupAiService {
    pub fn new(pool: Arc<SqlitePool>, logger: Arc<Logger>) -> Self {
        Self {
            models: AIModelService::new(pool.clone(), logger.clone()),
            repository: AIModelRepository::new(pool, logger.clone()),
            logger,
        }
    }

    pub async fn connect(
        &self,
        preset_key: &str,
        api_key: &str,
        paths: &AgentPaths,
        catalog: &[CatalogProvider],
    ) -> AppResult<ConnectAiResult> {
        let preset = provider_presets::find(preset_key)
            .ok_or_else(|| AppError::ValidationError("请选择一家服务商".to_string()))?;
        let api_key = api_key.trim();
        if api_key.is_empty() || api_key.chars().any(char::is_whitespace) {
            return Err(AppError::ValidationError(
                "请粘贴服务商官网上复制的那一串密钥".to_string(),
            ));
        }
        let catalog_models = provider_models(catalog, preset.pi_provider);
        if catalog_models.is_empty() {
            return Err(AppError::InternalError(format!(
                "AI 助手的模型目录里没有 {}（{}）",
                preset.display_name, preset.pi_provider
            )));
        }
        // 同时只连一个：两次连接交错时不会互相覆盖
        let _connecting = CONNECTING.lock().await;

        let existing = self
            .repository
            .find_providers(true)
            .await?
            .into_iter()
            .find(|p| p.name == preset.name);
        let existing_id = existing.as_ref().map(|p| p.id);
        // 先用内存里的配置验证，通过了才保存：等待测试时和中途退出时，原来能用的配置都不受影响
        let provider = candidate_provider(preset, api_key, existing);
        let hide = |detail: String| detail.replace(api_key, &mask_api_key(api_key));

        // 读这个账户能用的模型：密钥不对在这里就能知道（不花钱）；读不到列表但不是密钥问题时只用目录
        let remote: Option<HashSet<String>> = match self
            .models
            .fetch_remote_models(&provider, &HashSet::new())
            .await
        {
            Ok(list) => Some(list.into_iter().map(|m| m.id).collect()),
            Err(e) => {
                let detail = hide(e.to_string());
                match classify(&detail) {
                    kind @ (FailureKind::Auth | FailureKind::Network) => {
                        self.log_result(preset, &format!("读模型列表失败：{:?}", kind), &detail);
                        return Ok(failed(preset, existing_id, kind, detail));
                    }
                    _ => {
                        self.logger.warn(
                            "SETUP",
                            &format!("{} 的模型列表读不到，只按目录挑", preset.display_name),
                            Some(&detail),
                        );
                        None
                    }
                }
            }
        };

        let picked = provider_presets::pick_model(catalog_models, remote.as_ref())
            .ok_or_else(|| AppError::InternalError("没有可推荐的模型".to_string()))?;
        let config = self.candidate_model(provider, picked).await?;
        let reply =
            match crate::agent::tasks::test_model(paths, &config, "Hello", &self.logger).await {
                Ok((reply, _)) => reply,
                Err(e) => {
                    let detail = hide(e.to_string());
                    let kind = classify(&detail);
                    self.log_result(preset, &format!("测试失败：{:?}", kind), &detail);
                    return Ok(failed(preset, existing_id, kind, detail));
                }
            };

        // 连上了：保存密钥、加上模型、设为默认
        let provider_id = self.save_provider(preset, api_key, existing_id).await?;
        let model_id = self.ensure_model(provider_id, picked).await?;
        self.models.set_default_model(model_id).await?;
        self.log_result(preset, &format!("已连接，默认模型 {}", picked.id), "");

        Ok(ConnectAiResult {
            ok: true,
            provider_id: Some(provider_id),
            model: Some(ConnectedModel {
                id: model_id,
                display_name: picked.name.clone(),
                model_id: picked.id.clone(),
                supports_images: picked.input.iter().any(|i| i == "image"),
            }),
            greeting: Some(reply),
            failure: None,
        })
    }

    /// 测试用的模型配置：这一家已经加过挑中的模型就沿用它的生成参数，没有就用目录默认；服务商换成新密钥
    async fn candidate_model(
        &self,
        provider: AIProvider,
        picked: &crate::agent::catalog::CatalogModel,
    ) -> AppResult<AIModelConfig> {
        let existing = if provider.id > 0 {
            match self.find_model(provider.id, &picked.id).await? {
                Some(id) => self.repository.find_model_config_by_id(id).await?,
                None => None,
            }
        } else {
            None
        };
        Ok(match existing {
            Some(config) => AIModelConfig {
                is_active: true,
                provider,
                ..config
            },
            None => {
                let now = crate::time::now_utc();
                AIModelConfig {
                    id: 0,
                    name: picked.id.clone(),
                    display_name: picked.name.clone(),
                    model_id: picked.id.clone(),
                    description: None,
                    max_tokens: None,
                    temperature: None,
                    thinking_level: None,
                    extra_params: None,
                    context_window: None,
                    reasoning: None,
                    supports_images: None,
                    is_active: true,
                    is_default: false,
                    created_at: now.clone(),
                    updated_at: now,
                    provider,
                }
            }
        })
    }

    fn log_result(&self, preset: &ProviderPreset, what: &str, detail: &str) {
        let message = format!("连接 {}：{}", preset.display_name, what);
        if detail.is_empty() {
            self.logger.info("SETUP", &message);
        } else {
            self.logger.warn("SETUP", &message, Some(detail));
        }
    }

    /// 存密钥（连上以后才调用）：同名的行（初始化就有的 DeepSeek / 月之暗面 / MiniMax，或上次连过的）更新，没有就新建
    async fn save_provider(
        &self,
        preset: &ProviderPreset,
        api_key: &str,
        existing: Option<Id>,
    ) -> AppResult<Id> {
        match existing {
            Some(id) => {
                self.models
                    .update_provider(
                        id,
                        AIProviderUpdate {
                            api_key: Some(api_key.to_string()),
                            base_url: Some(preset.base_url.to_string()),
                            pi_provider: Some(preset.pi_provider.to_string()),
                            api: Some(preset.api.to_string()),
                            is_active: Some(true),
                            ..Default::default()
                        },
                    )
                    .await?;
                Ok(id)
            }
            None => {
                self.models
                    .create_provider(NewAIProvider {
                        name: preset.name.to_string(),
                        display_name: preset.display_name.to_string(),
                        base_url: preset.base_url.to_string(),
                        api_key: api_key.to_string(),
                        description: None,
                        pi_provider: Some(preset.pi_provider.to_string()),
                        api: preset.api.to_string(),
                    })
                    .await
            }
        }
    }

    /// 这一家已经加过的、模型 id 相同的那一行（含停用的）
    async fn find_model(&self, provider_id: Id, model_id: &str) -> AppResult<Option<Id>> {
        Ok(self
            .repository
            .find_models(
                Some(&AIModelQuery {
                    provider_id: Some(provider_id),
                    is_active: None,
                    is_default: None,
                    with_catalog: None,
                }),
                true,
            )
            .await?
            .into_iter()
            .find(|m| m.model_id == model_id)
            .map(|m| m.id))
    }

    /// 挑中的模型：已经加过就用那一个（停用的重新启用），没有就加上（生成参数全用目录默认）
    async fn ensure_model(
        &self,
        provider_id: Id,
        picked: &crate::agent::catalog::CatalogModel,
    ) -> AppResult<Id> {
        match self.find_model(provider_id, &picked.id).await? {
            Some(id) => {
                self.models
                    .update_model(
                        id,
                        AIModelUpdate {
                            display_name: None,
                            model_id: None,
                            description: None,
                            is_active: Some(true),
                            is_default: None,
                            generation: None,
                        },
                    )
                    .await?;
                Ok(id)
            }
            None => {
                self.models
                    .create_model(NewAIModel {
                        provider_id,
                        name: picked.id.clone(),
                        display_name: picked.name.clone(),
                        model_id: picked.id.clone(),
                        description: None,
                        generation: ModelGenerationSettings::default(),
                    })
                    .await
            }
        }
    }
}

/// 换上新密钥的服务商（只在内存里，测试通过前不写库）：已有的行沿用它的编号与名字
fn candidate_provider(
    preset: &ProviderPreset,
    api_key: &str,
    existing: Option<AIProvider>,
) -> AIProvider {
    let now = crate::time::now_utc();
    let base = existing.unwrap_or_else(|| AIProvider {
        id: 0,
        name: preset.name.to_string(),
        display_name: preset.display_name.to_string(),
        base_url: String::new(),
        api_key: String::new(),
        description: None,
        pi_provider: None,
        api: String::new(),
        is_active: true,
        created_at: now.clone(),
        updated_at: now,
    });
    AIProvider {
        api_key: api_key.to_string(),
        base_url: preset.base_url.to_string(),
        pi_provider: Some(preset.pi_provider.to_string()),
        api: preset.api.to_string(),
        is_active: true,
        ..base
    }
}

/// 同时只进行一次连接
static CONNECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{memory_pool, test_logger};

    fn catalog_model(id: &str) -> crate::agent::catalog::CatalogModel {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id.to_uppercase(), "api": "openai-completions", "reasoning": true,
            "contextWindow": 128000, "maxTokens": 8192, "input": ["text", "image"],
            "costInput": 0.3, "costOutput": 1.2, "thinkingLevels": []
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn reuses_the_seeded_row_and_the_same_model() {
        let pool = memory_pool().await;
        let service = SetupAiService::new(pool.clone(), test_logger());
        let deepseek = provider_presets::find("deepseek").unwrap();
        let seeded = service
            .repository
            .find_providers(true)
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.name == "deepseek")
            .expect("种子里有 DeepSeek");
        let id = service
            .save_provider(deepseek, "sk-test-1", Some(seeded.id))
            .await
            .unwrap();
        assert_eq!(id, seeded.id);
        let p = service
            .repository
            .find_provider_by_id(id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(p.api_key, "sk-test-1");

        // 智谱不在种子里：新建一行
        let zhipu = provider_presets::find("zhipu").unwrap();
        let zid = service.save_provider(zhipu, "zk-test", None).await.unwrap();
        assert_ne!(zid, id);

        let m = catalog_model("deepseek-chat");
        let first = service.ensure_model(id, &m).await.unwrap();
        assert_eq!(service.ensure_model(id, &m).await.unwrap(), first);
    }

    #[tokio::test]
    async fn testing_a_new_key_does_not_touch_the_saved_one() {
        let pool = memory_pool().await;
        let service = SetupAiService::new(pool.clone(), test_logger());
        let deepseek = provider_presets::find("deepseek").unwrap();
        let seeded = service
            .repository
            .find_providers(true)
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.name == "deepseek")
            .unwrap();
        // 原来连好了、能用的密钥与模型
        let id = service
            .save_provider(deepseek, "sk-good", Some(seeded.id))
            .await
            .unwrap();
        let m = catalog_model("deepseek-chat");
        let model_id = service.ensure_model(id, &m).await.unwrap();

        // 重新打开引导贴了一个新的：测试用的配置沿用原来的模型行，密钥换成新的，库里不变
        let saved = service
            .repository
            .find_provider_by_id(id)
            .await
            .unwrap()
            .unwrap();
        let config = service
            .candidate_model(candidate_provider(deepseek, "sk-new", Some(saved)), &m)
            .await
            .unwrap();
        assert_eq!(config.id, model_id);
        assert_eq!(config.provider.api_key, "sk-new");
        let p = service
            .repository
            .find_provider_by_id(id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(p.api_key, "sk-good");

        // 没连过的一家（智谱）：只在内存里，不建行
        let zhipu = provider_presets::find("zhipu").unwrap();
        let before = service.repository.find_providers(true).await.unwrap().len();
        let config = service
            .candidate_model(
                candidate_provider(zhipu, "zk-new", None),
                &catalog_model("glm-4.6"),
            )
            .await
            .unwrap();
        assert_eq!(config.id, 0);
        assert_eq!(config.provider.base_url, zhipu.base_url);
        assert_eq!(
            service.repository.find_providers(true).await.unwrap().len(),
            before
        );
    }

    #[tokio::test]
    async fn rejects_unknown_presets_and_blank_keys() {
        let service = SetupAiService::new(memory_pool().await, test_logger());
        let paths = AgentPaths::resolve(std::path::Path::new("/nonexistent")).ok();
        let Some(paths) = paths else { return };
        assert!(service
            .connect("openrouter", "k", &paths, &[])
            .await
            .is_err());
        assert!(service
            .connect("deepseek", "  ", &paths, &[])
            .await
            .is_err());
        assert!(service
            .connect("deepseek", "sk a b", &paths, &[])
            .await
            .is_err());
    }

    /// 真实调用：先用错密钥（应得到「密钥不对」），再用真密钥连上并设为默认。
    /// `PINDU_E2E_SETUP_PRESET=minimax PINDU_E2E_SETUP_KEY=<key> cargo test services::setup_ai::tests::real_ -- --ignored --nocapture`
    /// （REDLARK_AGENT_BIN 指向已编译的 sidecar，默认 binaries/redlark-agent-<triple>）
    #[tokio::test]
    #[ignore]
    async fn real_connect_with_wrong_then_right_key() {
        let preset = std::env::var("PINDU_E2E_SETUP_PRESET").expect("需要 PINDU_E2E_SETUP_PRESET");
        let key = std::env::var("PINDU_E2E_SETUP_KEY").expect("需要 PINDU_E2E_SETUP_KEY");
        let program = std::env::var_os("REDLARK_AGENT_BIN")
            .map(std::path::PathBuf::from)
            .expect("需要 REDLARK_AGENT_BIN");
        let root = std::env::temp_dir().join(format!("pindu-setup-e2e-{}", uuid::Uuid::new_v4()));
        let paths = AgentPaths {
            program,
            root: root.clone(),
        };
        let pool = memory_pool().await;
        let service = SetupAiService::new(pool.clone(), test_logger());
        let catalog = crate::agent::catalog::load_catalog(&paths).await.unwrap();

        let started = std::time::Instant::now();
        let wrong = service
            .connect(&preset, "sk-invalid-test-key", &paths, &catalog)
            .await
            .unwrap();
        println!("错密钥 {:?}：{:?}", started.elapsed(), wrong.failure);
        assert!(!wrong.ok);
        assert_eq!(wrong.failure.as_ref().unwrap().kind, FailureKind::Auth);

        let started = std::time::Instant::now();
        let right = service
            .connect(&preset, &key, &paths, &catalog)
            .await
            .unwrap();
        println!(
            "真密钥 {:?}：ok={} model={:?} greeting={:?} failure={:?}",
            started.elapsed(),
            right.ok,
            right.model,
            right.greeting,
            right.failure
        );
        assert!(right.ok, "{:?}", right.failure);
        let default = service
            .repository
            .find_default_model_config()
            .await
            .unwrap()
            .expect("应设好默认模型");
        assert_eq!(default.id, right.model.as_ref().unwrap().id);
        let _ = std::fs::remove_dir_all(root);
    }
}
