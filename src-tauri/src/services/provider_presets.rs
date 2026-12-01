//! 设置向导推荐的国内 AI 服务商（唯一 owner）：DeepSeek、Kimi（月之暗面）、智谱 GLM、MiniMax，都用国内平台。
//!
//! - 每家对应一个 pi 内置提供商（沿用 pi 的兼容参数与思考档）；智谱 pi 只有 Coding Plan 的地址，
//!   按量付费要把地址换成开放平台的 `/api/paas/v4`（`base_url_override`，见 setup-guide evidence Spike A）。
//! - `name` 是 `ai_providers.name`：DeepSeek / Kimi / MiniMax 复用初始化时就有的那一行（036），智谱新建。
//! - 推荐模型不写死，按规则从 pi 目录（与提供商 `/models` 的交集）里挑：`pick_model`。

use crate::agent::catalog::CatalogModel;
use crate::types::ai_model::AIProvider;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    /// 向导里用的标识（前端 providerGuides 的 key）
    pub key: &'static str,
    /// `ai_providers.name`
    pub name: &'static str,
    pub display_name: &'static str,
    pub pi_provider: &'static str,
    /// 存进 `ai_providers.base_url`：读模型列表用；有 `base_url_override` 时也是调用地址
    pub base_url: &'static str,
    /// 调用时替换 pi 内置提供商的地址（None = 用 pi 的）
    pub base_url_override: Option<&'static str>,
    pub api: &'static str,
}

const ZHIPU_PAAS: &str = "https://open.bigmodel.cn/api/paas/v4";

pub const DOMESTIC_PRESETS: [ProviderPreset; 4] = [
    ProviderPreset {
        key: "deepseek",
        name: "deepseek",
        display_name: "DeepSeek",
        pi_provider: "deepseek",
        base_url: "https://api.deepseek.com",
        base_url_override: None,
        api: "openai-completions",
    },
    ProviderPreset {
        key: "kimi",
        name: "moonshot",
        display_name: "Kimi",
        pi_provider: "moonshotai-cn",
        base_url: "https://api.moonshot.cn/v1",
        base_url_override: None,
        api: "openai-completions",
    },
    ProviderPreset {
        key: "zhipu",
        name: "zhipu",
        display_name: "智谱 GLM",
        pi_provider: "zai-coding-cn",
        base_url: ZHIPU_PAAS,
        base_url_override: Some(ZHIPU_PAAS),
        api: "openai-completions",
    },
    ProviderPreset {
        key: "minimax",
        name: "minimax",
        display_name: "MiniMax",
        pi_provider: "minimax-cn",
        base_url: "https://api.minimaxi.com/v1",
        base_url_override: None,
        api: "anthropic-messages",
    },
];

pub fn find(key: &str) -> Option<&'static ProviderPreset> {
    DOMESTIC_PRESETS.iter().find(|p| p.key == key)
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim().trim_end_matches('/') == b.trim_end_matches('/')
}

/// 这个提供商调用时要不要换掉 pi 内置的地址：只认预设里写明的（映射的 pi 提供商与存的地址都对得上），
/// 不按「地址与目录不同」来猜——初始化的 MiniMax 行存的是 `/v1`，与 pi 的 `/anthropic` 本来就不同。
pub fn base_url_override(provider: &AIProvider) -> Option<&'static str> {
    let pi = provider.pi_provider.as_deref()?.trim();
    DOMESTIC_PRESETS.iter().find_map(|p| {
        let url = p.base_url_override?;
        (p.pi_provider == pi && same_url(&provider.base_url, url)).then_some(url)
    })
}

/// 编程专用、加速版：价格高或只给订阅用，不推荐给学习用
fn is_special_variant(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    ["code", "coding", "highspeed", "ultraspeed"]
        .iter()
        .any(|w| id.contains(w))
}

/// 推荐的默认模型：在目录里挑（目录有看图与价格信息），远端列表拿得到时只挑远端也有的；
/// 先排除编程专用 / 加速版（排除完没有了就不排除）→ 能看图的优先 → 有价格的优先 → 便宜的优先 → 按 id。
pub fn pick_model<'a>(
    catalog: &'a [CatalogModel],
    remote: Option<&HashSet<String>>,
) -> Option<&'a CatalogModel> {
    let available: Vec<&CatalogModel> = match remote {
        Some(remote) => {
            let both: Vec<_> = catalog.iter().filter(|m| remote.contains(&m.id)).collect();
            if both.is_empty() {
                catalog.iter().collect()
            } else {
                both
            }
        }
        None => catalog.iter().collect(),
    };
    let plain: Vec<&CatalogModel> = available
        .iter()
        .copied()
        .filter(|m| !is_special_variant(&m.id))
        .collect();
    let candidates = if plain.is_empty() { available } else { plain };
    let sees_images = |m: &CatalogModel| m.input.iter().any(|i| i == "image");
    let price = |m: &CatalogModel| m.cost_input + m.cost_output;
    candidates.into_iter().min_by(|a, b| {
        sees_images(b)
            .cmp(&sees_images(a))
            .then((price(a) <= 0.0).cmp(&(price(b) <= 0.0)))
            .then(price(a).total_cmp(&price(b)))
            .then(a.id.cmp(&b.id))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::common::Timestamp;

    fn model(id: &str, image: bool, cost: (f64, f64)) -> CatalogModel {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "api": "openai-completions", "reasoning": true,
            "contextWindow": 128000, "maxTokens": 8192,
            "input": if image { vec!["text", "image"] } else { vec!["text"] },
            "costInput": cost.0, "costOutput": cost.1, "thinkingLevels": []
        }))
        .unwrap()
    }

    fn provider(pi: Option<&str>, base_url: &str) -> AIProvider {
        AIProvider {
            id: 1,
            name: "x".into(),
            display_name: "x".into(),
            base_url: base_url.into(),
            api_key: "k".into(),
            description: None,
            pi_provider: pi.map(str::to_string),
            api: "openai-completions".into(),
            is_active: true,
            created_at: Timestamp::default(),
            updated_at: Timestamp::default(),
        }
    }

    #[test]
    fn presets_are_domestic_and_unique() {
        let keys: HashSet<_> = DOMESTIC_PRESETS.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), 4);
        for p in DOMESTIC_PRESETS {
            assert!(
                [
                    "api.deepseek.com",
                    "api.moonshot.cn",
                    "open.bigmodel.cn",
                    "api.minimaxi.com"
                ]
                .iter()
                .any(|host| p.base_url.contains(host)),
                "{} 不是国内平台地址",
                p.key
            );
            assert!(!p.pi_provider.is_empty());
        }
        assert_eq!(find("kimi").unwrap().pi_provider, "moonshotai-cn");
        assert!(find("openrouter").is_none());
    }

    #[test]
    fn only_the_zhipu_preset_overrides_the_address() {
        assert_eq!(
            base_url_override(&provider(Some("zai-coding-cn"), ZHIPU_PAAS)),
            Some(ZHIPU_PAAS)
        );
        assert_eq!(
            base_url_override(&provider(
                Some("zai-coding-cn"),
                "https://open.bigmodel.cn/api/paas/v4/"
            )),
            Some(ZHIPU_PAAS)
        );
        // Coding Plan 用户自己配的（地址是 pi 的 coding 地址）不覆盖
        assert_eq!(
            base_url_override(&provider(
                Some("zai-coding-cn"),
                "https://open.bigmodel.cn/api/coding/paas/v4"
            )),
            None
        );
        // MiniMax 存的 /v1 与 pi 的 /anthropic 不同，也不覆盖
        assert_eq!(
            base_url_override(&provider(Some("minimax-cn"), "https://api.minimaxi.com/v1")),
            None
        );
        assert_eq!(base_url_override(&provider(None, ZHIPU_PAAS)), None);
    }

    #[test]
    fn picks_a_cheap_model_that_sees_images_and_skips_coding_variants() {
        // 2026-11 目录里的 Kimi
        let kimi = [
            model("kimi-k2.6", true, (0.97, 4.03)),
            model("kimi-k2.7-code", true, (0.97, 4.03)),
            model("kimi-k2.7-code-highspeed", true, (1.94, 8.07)),
            model("kimi-k3", true, (3.0, 15.0)),
        ];
        assert_eq!(pick_model(&kimi, None).unwrap().id, "kimi-k2.6");

        let deepseek = [
            model("deepseek-flash", true, (0.3, 1.2)),
            model("deepseek-v4-pro", false, (1.32, 3.96)),
        ];
        assert_eq!(pick_model(&deepseek, None).unwrap().id, "deepseek-flash");

        // 价格为 0（目录不知道价格）的排在有价格的后面
        let zhipu = [
            model("glm-4.6v", true, (0.3, 0.9)),
            model("glm-5.3", false, (1.4, 4.4)),
            model("glm-5.3-flash", true, (0.15, 0.5)),
            model("glm-5.4", true, (0.0, 0.0)),
        ];
        assert_eq!(pick_model(&zhipu, None).unwrap().id, "glm-5.3-flash");

        // 能看图的比便宜的优先
        let minimax = [
            model("MiniMax-M2.7", false, (0.3, 1.2)),
            model("MiniMax-M3", true, (0.5, 2.0)),
        ];
        assert_eq!(pick_model(&minimax, None).unwrap().id, "MiniMax-M3");
    }

    #[test]
    fn prefers_models_the_account_actually_lists() {
        let catalog = [
            model("glm-5.3-flash", true, (0.15, 0.5)),
            model("glm-5.3", false, (1.4, 4.4)),
        ];
        let remote: HashSet<String> = ["glm-5.3".to_string(), "glm-4.7-flash".to_string()].into();
        assert_eq!(pick_model(&catalog, Some(&remote)).unwrap().id, "glm-5.3");
        // 交集为空时退回目录
        let unrelated: HashSet<String> = ["something-else".to_string()].into();
        assert_eq!(
            pick_model(&catalog, Some(&unrelated)).unwrap().id,
            "glm-5.3-flash"
        );
        // 只有专用版时也给一个
        let only_code = [model("kimi-k2.7-code", true, (1.0, 4.0))];
        assert_eq!(pick_model(&only_code, None).unwrap().id, "kimi-k2.7-code");
        assert!(pick_model(&[], None).is_none());
    }
}
