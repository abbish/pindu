//! 网络错误的说明（写进日志与 `AppError`）：原因分类 + 完整错误链。
//!
//! reqwest 的错误只显示最外一层（如 `error sending request for url (…)`），真正的原因（超时、连不上、
//! 域名解析失败、安全连接失败、被对方断开）在 `source()` 链里，直接 `format!("{e}")` 会丢掉，日志里就查不清。
//! 网络请求出错时一律经 [`describe`] 转成文字。

use std::error::Error;
use std::io::ErrorKind;

/// 原因分类（中文，给看日志的人一眼判断；前端 `api/errors.ts` 也按这些词转成用户能看懂的说法）
fn classify(err: &(dyn Error + 'static)) -> Option<String> {
    let mut current: Option<&(dyn Error + 'static)> = Some(err);
    let mut text = String::new();
    let mut found: Option<String> = None;
    while let Some(e) = current {
        if found.is_none() {
            if let Some(r) = e.downcast_ref::<reqwest::Error>() {
                if let Some(status) = r.status() {
                    found = Some(format!("HTTP {}", status.as_u16()));
                } else if r.is_timeout() {
                    found = Some(
                        if r.is_connect() {
                            "连接超时"
                        } else {
                            "超时"
                        }
                        .to_string(),
                    );
                } else if r.is_decode() || r.is_body() {
                    found = Some("读取内容中断".to_string());
                }
            } else if let Some(io) = e.downcast_ref::<std::io::Error>() {
                found = match io.kind() {
                    ErrorKind::TimedOut => Some("超时".to_string()),
                    ErrorKind::ConnectionRefused => Some("连接被拒绝".to_string()),
                    ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted => {
                        Some("连接被断开".to_string())
                    }
                    ErrorKind::UnexpectedEof => Some("连接被断开".to_string()),
                    _ => None,
                };
            }
        }
        text.push_str(&e.to_string().to_lowercase());
        text.push(' ');
        current = e.source();
    }
    if found.is_some() {
        return found;
    }
    // 底层错误没有类型可判断时按文字（hyper / 系统的英文描述）
    let rules: [(&[&str], &str); 5] = [
        (
            &[
                "dns error",
                "failed to lookup address",
                "nodename nor servname",
                "no such host",
            ],
            "域名解析失败",
        ),
        (
            &["certificate", "tls", "ssl", "handshake"],
            "安全连接（TLS）失败",
        ),
        (&["timed out", "timeout"], "超时"),
        (
            &[
                "connection reset",
                "connection closed",
                "broken pipe",
                "unexpected eof",
            ],
            "连接被断开",
        ),
        (
            &[
                "connection refused",
                "network is unreachable",
                "no route to host",
                "error trying to connect",
                "tcp connect error",
            ],
            "连不上服务器",
        ),
    ];
    for (keys, label) in rules {
        if keys.iter().any(|k| text.contains(k)) {
            return Some(label.to_string());
        }
    }
    if err
        .downcast_ref::<reqwest::Error>()
        .is_some_and(|r| r.is_connect() || r.is_request())
    {
        return Some("连不上服务器".to_string());
    }
    None
}

/// 「分类：最外层 ← 下一层 ← …」；相邻重复的层只写一次
pub fn describe(err: &(dyn Error + 'static)) -> String {
    let mut layers: Vec<String> = Vec::new();
    let mut current: Option<&(dyn Error + 'static)> = Some(err);
    while let Some(e) = current {
        let text = e.to_string();
        if !text.is_empty() && layers.last().is_none_or(|last| !last.contains(&text)) {
            layers.push(text);
        }
        current = e.source();
    }
    let chain = layers.join(" ← ");
    match classify(err) {
        Some(kind) => format!("{kind}：{chain}"),
        None => chain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[derive(Debug)]
    struct Layer(&'static str, Option<Box<dyn Error + 'static>>);
    impl fmt::Display for Layer {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }
    impl Error for Layer {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.1.as_deref()
        }
    }

    #[test]
    fn chain_shows_root_cause_and_kind() {
        let io = std::io::Error::new(
            ErrorKind::ConnectionRefused,
            "Connection refused (os error 61)",
        );
        let err = Layer(
            "error sending request for url (https://example.com/latest.json)",
            Some(Box::new(Layer(
                "client error (Connect)",
                Some(Box::new(io)),
            ))),
        );
        assert_eq!(
            describe(&err),
            "连接被拒绝：error sending request for url (https://example.com/latest.json) ← client error (Connect) ← Connection refused (os error 61)"
        );
    }

    #[test]
    fn text_rules_cover_dns_and_tls() {
        let dns = Layer(
            "error sending request",
            Some(Box::new(Layer(
                "dns error: failed to lookup address information",
                None,
            ))),
        );
        assert!(describe(&dns).starts_with("域名解析失败："));
        let tls = Layer(
            "error sending request",
            Some(Box::new(Layer(
                "invalid peer certificate: UnknownIssuer",
                None,
            ))),
        );
        assert!(describe(&tls).starts_with("安全连接（TLS）失败："));
    }

    #[test]
    fn repeated_layers_written_once() {
        let err = Layer(
            "operation timed out",
            Some(Box::new(Layer("operation timed out", None))),
        );
        assert_eq!(describe(&err), "超时：operation timed out");
    }

    #[tokio::test]
    async fn real_reqwest_errors_are_classified() {
        // 本机没人监听的端口：连接被拒绝
        let refused = reqwest::Client::new()
            .get("http://127.0.0.1:9/")
            .send()
            .await
            .unwrap_err();
        let text = describe(&refused);
        assert!(text.contains("127.0.0.1:9"), "{text}");
        assert!(
            text.starts_with("连接被拒绝") || text.starts_with("连不上服务器"),
            "{text}"
        );

        // 接受连接但不回：超时
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let _keep = tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        });
        let timeout = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(300))
            .build()
            .unwrap()
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err();
        assert!(
            describe(&timeout).starts_with("超时"),
            "{}",
            describe(&timeout)
        );
    }
}
