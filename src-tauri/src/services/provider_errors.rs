//! 连接 AI 服务失败时按原因归类，给出用户能照着做的下一步（设置向导用）。
//!
//! 输入是服务商的原始错误：读模型列表的 `HTTP <状态> … 服务端返回：<正文>`，或模型调用时 pi 交回的
//! `AI 服务返回错误：<原文>`。四家国内平台的写法见 setup-guide evidence Spike A：
//! 鉴权失败一律 HTTP 401；余额不足 DeepSeek 402「Insufficient Balance」、Kimi「exceeded_current_quota」、
//! 智谱「余额不足 / 欠费」、MiniMax「insufficient balance」。

pub use crate::types::setup::FailureKind;

/// `text` 里是否有独立的三位数状态码（前后不是数字）
fn has_status(text: &str, code: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices(code).any(|(i, _)| {
        let before = i.checked_sub(1).map(|j| bytes[j]);
        let after = bytes.get(i + code.len()).copied();
        !before.is_some_and(|b| b.is_ascii_digit()) && !after.is_some_and(|b| b.is_ascii_digit())
    })
}

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

pub fn classify(raw: &str) -> FailureKind {
    let text = raw.to_lowercase();
    if has_status(&text, "402")
        || contains_any(
            &text,
            &[
                "insufficient balance",
                "insufficient_balance",
                "insufficient_quota",
                "exceeded_current_quota",
                "余额不足",
                "欠费",
                "账户余额",
                "arrearage",
            ],
        )
    {
        return FailureKind::Balance;
    }
    if has_status(&text, "401")
        || has_status(&text, "403")
        || contains_any(
            &text,
            &[
                "authentication",
                "unauthorized",
                "invalid api key",
                "invalid_api_key",
                "incorrect api key",
                "authorized_error",
                "login fail",
                "令牌已过期或验证不正确",
                "密钥无效",
            ],
        )
    {
        return FailureKind::Auth;
    }
    if has_status(&text, "429")
        || contains_any(
            &text,
            &[
                "rate limit",
                "rate_limit",
                "too many requests",
                "overloaded",
                "并发",
                "频率",
                "请求过多",
            ],
        )
    {
        return FailureKind::RateLimit;
    }
    if contains_any(
        &text,
        &[
            "连不上",
            "连接超时",
            "timed out",
            "timeout",
            "error sending request",
            "dns",
            "connection refused",
            "connection reset",
            "econnrefused",
            "enotfound",
            "fetch failed",
            "network",
        ],
    ) {
        return FailureKind::Network;
    }
    FailureKind::Unknown
}

/// 给用户看的话：发生了什么 + 下一步
pub fn user_message(kind: FailureKind, provider: &str) -> String {
    match kind {
        FailureKind::Auth => {
            format!("{provider} 说这串密钥不对。回到官网重新复制一次密钥，再粘贴进来")
        }
        FailureKind::Balance => {
            format!("{provider} 账户里还没有余额。先到官网充值一点，再连接一次")
        }
        FailureKind::RateLimit => format!("{provider} 现在太忙了，稍等一会儿再连接一次"),
        FailureKind::Network => format!("连不上 {provider}，检查网络后再连接一次"),
        FailureKind::Unknown => format!(
            "没能连上 {provider}。可以稍后再试；一直这样的话，到「设置 → 通用 → 诊断」看看日志"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_failures_from_the_four_platforms() {
        // setup-guide evidence Spike A 里实测的 401 响应
        for body in [
            r#"读取模型列表失败（HTTP 401）。API Key 无效或无权限。服务端返回：{"error":{"message":"Authentication Fails, Your api key: ****-key is invalid","type":"authentication_error"}}"#,
            r#"HTTP 401 {"error":{"message":"Invalid Authentication","type":"invalid_authentication_error"}}"#,
            r#"HTTP 401 {"error":{"code":"401","message":"令牌已过期或验证不正确"}}"#,
            r#"HTTP 401 {"type":"error","error":{"type":"authorized_error","message":"login fail: Please carry the API secret key in the 'Authorization' field of the request header (1004)"}}"#,
            "AI 服务返回错误：401 Incorrect API key provided",
        ] {
            assert_eq!(classify(body), FailureKind::Auth, "{body}");
        }
    }

    #[test]
    fn balance_comes_before_rate_limit_and_auth() {
        for body in [
            "AI 服务返回错误：402 Insufficient Balance",
            r#"AI 服务返回错误：429 {"error":{"message":"Your account is suspended","type":"exceeded_current_quota_error"}}"#,
            r#"AI 服务返回错误：429 {"error":{"code":"1113","message":"余额不足或无可用资源包,请充值。"}}"#,
            "AI 服务返回错误：insufficient balance (1008)",
            "您的账户已欠费",
        ] {
            assert_eq!(classify(body), FailureKind::Balance, "{body}");
        }
    }

    #[test]
    fn rate_limit_network_and_unknown() {
        assert_eq!(
            classify("AI 服务返回错误：429 Too Many Requests"),
            FailureKind::RateLimit
        );
        assert_eq!(
            classify(r#"{"error":{"type":"engine_overloaded_error"}}"#),
            FailureKind::RateLimit
        );
        assert_eq!(
            classify("读取模型列表失败：连接超时，请检查网络后重试。"),
            FailureKind::Network
        );
        assert_eq!(
            classify("AI 服务返回错误：fetch failed"),
            FailureKind::Network
        );
        assert_eq!(
            classify("AI 服务返回错误：model not found"),
            FailureKind::Unknown
        );
    }

    #[test]
    fn status_codes_must_stand_alone() {
        // 请求编号、模型 id 里碰巧有 401 / 402 不算
        assert_eq!(
            classify("request_id 75e40213 model glm-4012"),
            FailureKind::Unknown
        );
        assert!(has_status("HTTP 401)", "401"));
        assert!(!has_status("14011", "401"));
    }

    #[test]
    fn every_kind_has_a_next_step() {
        for kind in [
            FailureKind::Auth,
            FailureKind::Balance,
            FailureKind::RateLimit,
            FailureKind::Network,
            FailureKind::Unknown,
        ] {
            let msg = user_message(kind, "DeepSeek");
            assert!(msg.contains("DeepSeek"));
            assert!(!msg.contains("API") && !msg.contains("HTTP"), "{msg}");
        }
    }
}
