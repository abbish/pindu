//! 首次使用设置向导的类型（与 src/types/setup.ts 一致，camelCase）

use crate::types::common::Id;
use serde::{Deserialize, Serialize};

/// 向导与「完成设置」清单要知道的现状
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub ai: AiSetupState,
    /// 朗读服务能用（现在 = 豆包语音配好了凭证）
    pub speech_ready: bool,
    pub local_models: LocalModelsState,
    /// 设过学习者档案（没设过 = 按默认的小学生）
    pub learner_set: bool,
    pub record: SetupRecord,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AiSetupState {
    /// 有默认模型、启用着、密钥不是占位值
    pub ready: bool,
    pub provider_name: Option<String>,
    pub model_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelsState {
    /// 这台电脑能运行本机模型（ONNX Runtime 加载得了）
    pub supported: bool,
    /// 语音输入模型已下载
    pub dictation: bool,
    /// 发音评估模型已下载
    pub pronunciation: bool,
}

/// 向导记录（`app_settings` 的 `setup.guide`）
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetupRecord {
    /// 向导结束的时刻（走完或点了「稍后设置」，UTC）；有了就不再自动打开
    #[serde(default)]
    pub completed_at: Option<String>,
    /// 点了「不再提示」的时刻（UTC）
    #[serde(default)]
    pub dismissed_at: Option<String>,
    /// 跳过的步骤（向导里的步骤键）
    #[serde(default)]
    pub skipped: Vec<String>,
}

/// 只改传了的：true 记下现在、false 清除；skipped 整体替换
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSetupRecordRequest {
    #[serde(default)]
    pub completed: Option<bool>,
    #[serde(default)]
    pub dismissed: Option<bool>,
    #[serde(default)]
    pub skipped: Option<Vec<String>>,
}

/// 连接豆包语音（设置向导）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectSpeechRequest {
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectAiRequest {
    /// 推荐的服务商：deepseek / kimi / zhipu / minimax（services/provider_presets.rs）
    pub preset: String,
    pub api_key: String,
}

/// 连接失败的原因
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    /// 密钥不对 / 没有权限
    Auth,
    /// 账户没有余额
    Balance,
    /// 请求太频繁、服务太忙
    RateLimit,
    /// 连不上
    Network,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectFailure {
    pub kind: FailureKind,
    /// 给用户看的：发生了什么 + 下一步
    pub message: String,
    /// 服务商的原话（诊断用）
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectedModel {
    pub id: Id,
    pub display_name: String,
    pub model_id: String,
    pub supports_images: bool,
}

/// 一键连接的结果：失败也正常返回（`ok = false` + `failure`），这时什么都没保存
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectAiResult {
    pub ok: bool,
    pub provider_id: Option<Id>,
    pub model: Option<ConnectedModel>,
    /// 测试时 AI 回的那句话
    pub greeting: Option<String>,
    pub failure: Option<ConnectFailure>,
}
